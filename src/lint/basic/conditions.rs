//! Rules on comparisons and conditions: constant, contradictory, repeated or misread ones.

use super::super::ast::{
    Lazy, call_args, called_method, first_named, is_comment, is_path, named, only_named, operator,
    parent_past_parens, plain_quoted, unparen,
};
use super::super::{Violation, at, has_interpolation, is_literal, quoted};
use crate::text;
use std::collections::HashSet;
use tree_sitter::Node;

/// A condition whose truth is fixed: a literal, `Boolean.TRUE` / `Boolean.FALSE`, or a list
/// or map literal (true unless empty) without a spread.
pub(super) fn constant_truth(src: &str, n: Node) -> bool {
    let n = unparen(n);
    match n.kind() {
        "list_literal" | "map_literal" => {
            let mut c = n.walk();
            n.named_children(&mut c)
                .all(|e| !matches!(e.kind(), "spread_arguments" | "spread_map_entry"))
        }
        "field_access" => matches!(text(n, src), "Boolean.TRUE" | "Boolean.FALSE"),
        _ => is_literal(n),
    }
}

/// AssertMessageAsCondition: `assert 'a', x.name`, left of an `assertEquals('a', x.name)`. A
/// message that is a text itself marks a placeholder, `assert 1, 'todo'`.
pub(super) fn assert_message_as_condition(n: Node, v: &mut Vec<Violation>) {
    let mut c = n.walk();
    let mut parts = n.named_children(&mut c).filter(|x| !is_comment(*x));
    let (Some(condition), Some(message)) = (parts.next(), parts.next()) else {
        return;
    };
    let constant =
        |x: Node| matches!(x.kind(), "number_literal" | "string_literal") && !has_interpolation(x);
    if constant(unparen(condition))
        && !matches!(
            unparen(message).kind(),
            "string_literal" | "binary_expression"
        )
        && !is_literal(unparen(message))
    {
        v.push(at(
            n,
            "AssertMessageAsCondition",
            "The condition of this assert is a constant, and what follows the comma is only its message; compare the two with ==".into(),
        ));
    }
}

/// ConstantTernaryExpression: `true ? a : b`, `'x' ?: y`.
pub(super) fn constant_ternary(src: &str, n: Node, v: &mut Vec<Violation>) {
    let field = if n.kind() == "ternary_expression" {
        "condition"
    } else {
        "value"
    };
    if n.child_by_field_name(field)
        .is_some_and(|c| constant_truth(src, c))
    {
        v.push(at(
            n,
            "ConstantTernaryExpression",
            "The condition of this ternary is a constant, so it always picks the same branch; use that branch directly".into(),
        ));
    }
}

/// A value made only of constants: literals, `Boolean.TRUE`, and list and map literals of them.
pub(super) fn constant_value(src: &str, n: Node) -> bool {
    let mut ok = true;
    // the key of the entry the walk is in: `Node::parent` starts from the root of the file, so
    // asking each name for it takes long in deeply nested code
    let mut key = None;
    crate::preorder(unparen(n), |x| {
        ok &= match x.kind() {
            "map_entry" => {
                key = x.child_by_field_name("key");
                true
            }
            "list_literal" | "map_literal" | "parenthesized_expression" => true,
            "number_literal" | "boolean_literal" | "null_literal" => true,
            "string_literal" => !has_interpolation(x),
            // a map key `a:` is a string
            "identifier" => key == Some(x),
            "field_access" => matches!(text(x, src), "Boolean.TRUE" | "Boolean.FALSE"),
            _ => !x.is_named() || x.kind() == "string_fragment" || is_comment(x),
        };
        ok && x.kind() != "field_access" && x.kind() != "string_literal"
    });
    ok
}

/// ComparisonOfTwoConstants: `1 == 2`, `[a: 1] == [a: 2]`.
pub(super) fn two_constants(src: &str, n: Node, v: &mut Vec<Violation>) {
    let op = n.child_by_field_name("operator").map_or("", |o| o.kind());
    if n.kind() == "binary_expression" && !matches!(op, "==" | "!=" | "<" | "<=" | ">" | ">=") {
        return;
    }
    if let (Some(l), Some(r)) = (
        n.child_by_field_name("left"),
        n.child_by_field_name("right"),
    ) && constant_value(src, l)
        && constant_value(src, r)
    {
        v.push(at(
            n,
            "ComparisonOfTwoConstants",
            format!(
                "Comparing two constants always gives the same answer: {}; compare the value that varies",
                quoted(text(n, src))),
        ));
    }
}

/// ComparisonOfTwoConstants in its method forms: `[1, 2].equals([3])`, `'a'.compareTo('b')`.
pub(super) fn constant_equals(src: &str, n: Node, v: &mut Vec<Violation>) {
    let Some(f) = n
        .child_by_field_name("function")
        .filter(|f| f.kind() == "field_access")
    else {
        return;
    };
    if !f
        .child_by_field_name("field")
        .is_some_and(|x| matches!(text(x, src), "equals" | "compareTo"))
    {
        return;
    }
    let args = n
        .child_by_field_name("arguments")
        .filter(|a| a.kind() == "argument_list");
    if let (Some(o), Some(a)) = (f.child_by_field_name("object"), args)
        && constant_value(src, o)
        && only_named(a).is_some_and(|x| constant_value(src, x))
    {
        v.push(at(
            n,
            "ComparisonOfTwoConstants",
            format!(
                "Comparing two constants always gives the same answer: {}; compare the value that varies",
                quoted(text(n, src))),
        ));
    }
}

/// The name `x` in `x == null` / `null != x`, for `==` or `!=` as `op`.
pub(super) fn null_tested<'a>(src: &'a str, n: Node, op: &str) -> Option<&'a str> {
    let n = unparen(n);
    if n.kind() != "binary_expression"
        || n.child_by_field_name("operator").map(|o| o.kind()) != Some(op)
    {
        return None;
    }
    let (l, r) = (
        n.child_by_field_name("left")?,
        n.child_by_field_name("right")?,
    );
    let x = match (l.kind(), r.kind()) {
        (_, "null_literal") => l,
        ("null_literal", _) => r,
        _ => return None,
    };
    is_path(x).then(|| text(x, src))
}

/// The object a dereference reads, after any `!` and down the left of comparisons and
/// boolean operators: `x` in `x.size() > 0`, `!x.empty`, `x.a && y`.
pub(super) fn dereferenced(n: Node) -> Option<Node> {
    let mut n = unparen(n);
    loop {
        n = match n.kind() {
            "unary_expression" => n.child_by_field_name("operand")?,
            "binary_expression" => n.child_by_field_name("left")?,
            "parenthesized_expression" => first_named(n)?,
            "method_invocation" => {
                let f = n.child_by_field_name("function")?;
                if f.kind() != "field_access" {
                    return None;
                }
                return f.child_by_field_name("object");
            }
            "field_access" | "subscript_expression" => return n.child_by_field_name("object"),
            _ => return None,
        };
    }
}

/// BrokenNullCheck: `x != null || x.a`, `x == null && x.a`, where the right side
/// dereferences exactly when `x` is null.
pub(super) fn broken_null_check(src: &str, n: Node, v: &mut Vec<Violation>) {
    let op = n.child_by_field_name("operator").map_or("", |o| o.kind());
    let test = match op {
        "||" => "!=",
        "&&" => "==",
        _ => return,
    };
    let (Some(l), Some(r)) = (
        n.child_by_field_name("left"),
        n.child_by_field_name("right"),
    ) else {
        return;
    };
    if let Some(x) = null_tested(src, l, test)
        && dereferenced(r).is_some_and(|o| text(o, src) == x)
    {
        v.push(at(
            n,
            "BrokenNullCheck",
            format!(
                "`{x}` is dereferenced exactly when it is null, which throws a NullPointerException; did you mean {}?",
                if op == "||" { "&&" } else { "||" }, x = quoted(x)),
        ));
    }
}

/// Whether `n` is a size: `a.size()`, `a.length()` or `a.length`.
pub(super) fn is_size(src: &str, n: Node) -> bool {
    let n = unparen(n);
    let (member, call) = if n.kind() == "method_invocation" {
        let no_arguments = n
            .child_by_field_name("arguments")
            .is_some_and(|a| a.named_child_count() == 0);
        match n.child_by_field_name("function") {
            Some(f) if no_arguments => (f, true),
            _ => return false,
        }
    } else {
        (n, false)
    };
    member.kind() == "field_access"
        && member
            .child_by_field_name("field")
            .is_some_and(|f| match text(f, src) {
                "length" => true,
                "size" => call,
                _ => false,
            })
}

/// BrokenOddnessCheck: `x % 2 == 1`, false for negative odd numbers. A size is never negative.
pub(super) fn broken_oddness(src: &str, n: Node, v: &mut Vec<Violation>) {
    if n.child_by_field_name("operator").map(|o| o.kind()) != Some("==") {
        return;
    }
    let is_mod2 = |m: Node| {
        let m = unparen(m);
        m.kind() == "binary_expression"
            && m.child_by_field_name("operator").map(|o| o.kind()) == Some("%")
            && m.child_by_field_name("right")
                .is_some_and(|r| text(r, src) == "2")
            && !m
                .child_by_field_name("left")
                .is_some_and(|l| is_size(src, l))
    };
    let is_one = |m: Node| text(unparen(m), src) == "1";
    if let (Some(l), Some(r)) = (
        n.child_by_field_name("left"),
        n.child_by_field_name("right"),
    ) && ((is_mod2(l) && is_one(r)) || (is_one(l) && is_mod2(r)))
    {
        v.push(at(
            n,
            "BrokenOddnessCheck",
            format!(
                "`{}` is false for negative odd numbers (-3 % 2 is -1); use `% 2 != 0`",
                quoted(text(n, src))
            ),
        ));
    }
}

/// BitwiseOperatorInConditional: `|` or `&` in the condition of an `if`, `while`, ternary
/// or elvis, where `||` or `&&` may have been meant: the whole condition or a side of its `&&`
/// and `||`. Unlike CodeNarc, not in a comparison, `(flags & MASK) != 0`, nor with a number,
/// `flags & 0x01`, which test bits.
pub(super) fn bitwise_condition(c: Option<Node>, v: &mut Vec<Violation>) {
    let mut stack: Vec<Node> = c.into_iter().collect();
    while let Some(n) = stack.pop() {
        let n = unparen(n);
        if n.kind() != "binary_expression" {
            continue;
        }
        let sides = ["right", "left"].map(|f| n.child_by_field_name(f));
        let number = |x: Node| unparen(x).kind() == "number_literal";
        match n.child_by_field_name("operator").map_or("", |o| o.kind()) {
            "|" | "&" if sides.iter().flatten().any(|x| number(*x)) => {}
            "|" => v.push(at(
                n,
                "BitwiseOperatorInConditional",
                "Use of a bitwise or (|) operator in a conditional".into(),
            )),
            "&" => v.push(at(
                n,
                "BitwiseOperatorInConditional",
                "Use of a bitwise and (&) operator in a conditional".into(),
            )),
            "||" | "&&" => stack.extend(sides.into_iter().flatten()),
            _ => {}
        }
    }
}

pub(super) fn is_not(n: Node) -> bool {
    n.kind() == "unary_expression"
        && n.child_by_field_name("operator")
            .is_some_and(|o| o.kind() == "!")
}

/// DoubleNegative: `!!x` or `!(!x)`.
pub(super) fn double_negative(src: &str, n: Node, v: &mut Vec<Violation>) {
    if is_not(n)
        && n.child_by_field_name("operand")
            .is_some_and(|o| is_not(unparen(o)))
    {
        v.push(at(
            n,
            "DoubleNegative",
            format!(
                "The expression {} is a confusing double negative",
                quoted(text(n, src))
            ),
        ));
    }
}

/// UnnecessaryInstanceOfCheck: `!x instanceof T`, which tests the boolean `!x`.
pub(super) fn instanceof_not(src: &str, n: Node, v: &mut Vec<Violation>) {
    let Some(x) = n
        .child_by_field_name("value")
        .map(unparen)
        .filter(|x| is_not(*x))
    else {
        return;
    };
    let ty = n.child_by_field_name("type").map_or("", |t| text(t, src));
    let what = if ty == "Boolean" {
        "will always be a Boolean".to_string()
    } else {
        format!("will never be a {ty}", ty = quoted(ty))
    };
    v.push(at(
        n,
        "UnnecessaryInstanceOfCheck",
        format!("The result of '{}' {what}", quoted(text(x, src))),
    ));
}

/// NegatedInCheck: `!x in xs`, which asks whether the boolean `!x` is in `xs` (Groovy 2.4, 3
/// and 4 all read it so, #230).
pub(super) fn in_not(src: &str, n: Node, v: &mut Vec<Violation>) {
    let Some(e) = n.child_by_field_name("element").filter(|x| is_not(*x)) else {
        return;
    };
    let Some(x) = e.child_by_field_name("operand") else {
        return;
    };
    // the `!in` token takes the character after it, so it is read from the text
    let op = if src[e.end_byte()..].trim_start().starts_with("!in") {
        "!in"
    } else {
        "in"
    };
    let x = text(x, src);
    v.push(at(
        n,
        "NegatedInCheck",
        format!("`!` applies to `{x}` alone, so this asks whether the boolean `!{x}` is a member; write `!({x} {op} ...)`", x = quoted(x)),
    ));
}

/// A constant for ContradictoryComparison: a plain quoted string, an integer, a boolean or
/// null, tagged by kind. Decimals are left out: Groovy compares `1 == 1.0` by value.
pub(super) fn comparison_constant(src: &str, n: Node) -> Option<String> {
    let n = unparen(n);
    match n.kind() {
        "null_literal" => Some("null".into()),
        "boolean_literal" => Some(format!("b{}", text(n, src))),
        "string_literal" => plain_quoted(src, n).map(|s| format!("s{s}")),
        "number_literal" => {
            let t = text(n, src).replace('_', "");
            let t = t.trim_end_matches(['l', 'L', 'i', 'I', 'g', 'G']);
            let (digits, radix) = match t.get(..2) {
                Some("0x" | "0X") => (&t[2..], 16),
                Some("0b" | "0B") => (&t[2..], 2),
                _ if t.len() > 1 && t.starts_with('0') => (&t[1..], 8),
                _ => (t, 10),
            };
            u128::from_str_radix(digits, radix)
                .ok()
                .map(|x| format!("n{x}"))
        }
        _ => None,
    }
}

/// A subject that reads the same value each time: a name or a chain of property reads.
pub(super) fn plain_subject(mut n: Node) -> bool {
    while n.kind() == "field_access"
        && let Some(o) = n.child_by_field_name("object")
    {
        n = o;
    }
    matches!(n.kind(), "identifier" | "this")
}

/// ContradictoryComparison: in a chain of `||`, two `x != a` with different constants (always
/// true); in a chain of `&&`, two `x == a` (never true). Reported once, on the whole chain.
pub(super) fn contradictory<'a>(src: &str, tree: &Lazy<'a>, n: Node<'a>, v: &mut Vec<Violation>) {
    let op = operator(n);
    let same_op = |b: Node| b.kind() == "binary_expression" && operator(b) == op;
    if parent_past_parens(tree, n).is_some_and(same_op) {
        return;
    }
    // `x == 1 && (x = 2) && x == 2` can be true
    let mut writes = false;
    crate::preorder(n, |d| {
        writes |= matches!(
            d.kind(),
            "assignment_expression" | "update_expression" | "unary_update_expression"
        );
        !writes
    });
    if writes {
        return;
    }
    let test = if op == "||" { "!=" } else { "==" };
    let mut stack = vec![n];
    let mut seen: Vec<(&str, String)> = Vec::new();
    while let Some(e) = stack.pop() {
        let e = unparen(e);
        if same_op(e) {
            stack.extend(e.child_by_field_name("right"));
            stack.extend(e.child_by_field_name("left"));
            continue;
        }
        if e.kind() != "binary_expression" || operator(e) != test {
            continue;
        }
        let (Some(l), Some(r)) = (
            e.child_by_field_name("left"),
            e.child_by_field_name("right"),
        ) else {
            continue;
        };
        let (subject, value) = match (comparison_constant(src, l), comparison_constant(src, r)) {
            (None, Some(c)) => (unparen(l), c),
            (Some(c), None) => (unparen(r), c),
            _ => continue,
        };
        if !plain_subject(subject) {
            continue;
        }
        let x = text(subject, src);
        // constants of different kinds may both differ from a value of a third kind, so
        // only null mixes with the others
        let kind = |c: &str| c.chars().next();
        if seen.iter().any(|(s, c)| {
            *s == x && *c != value && (kind(c) == kind(&value) || c == "null" || value == "null")
        }) {
            let (what, fix) = if op == "||" {
                ("is true for every value", "&&")
            } else {
                ("is never true", "||")
            };
            v.push(at(
                n,
                "ContradictoryComparison",
                format!("`{x}` can't equal two different constants, so this condition {what}; did you mean {fix}?", x = quoted(x)),
            ));
            return;
        }
        seen.push((x, value));
    }
}

/// ImpossibleSizeCheck: `x.size() >= 0` or `x.size() < 0` (or `length()`, or 0 on the left)
/// in a condition. An always true one inside `&&`, or a never true one inside `||`, changes
/// nothing (`res.size() >= 0 && res.size() <= 2`, in doris) and is left alone. So are
/// assertions and Spock conditions: of 46 on the corpus, 45 were tests checking on purpose
/// only that a call returns (`result.size() >= 0 // may be 0`); the one `if` was a bug.
pub(super) fn size_check(src: &str, tree: &Lazy, n: Node, v: &mut Vec<Violation>) {
    let (Some(l), Some(r)) = (
        n.child_by_field_name("left"),
        n.child_by_field_name("right"),
    ) else {
        return;
    };
    let is_size = |m: Node| {
        let m = unparen(m);
        m.kind() == "method_invocation"
            && call_args(m).is_some_and(|a| first_named(a).is_none())
            && matches!(called_method(src, m), Some("size" | "length"))
    };
    let zero = |z: Node| comparison_constant(src, z).is_some_and(|c| c == "n0");
    // the comparison read with the size on the left
    let op = match (is_size(l) && zero(r), zero(l) && is_size(r), operator(n)) {
        (true, _, op) => op,
        (_, true, "<=") => ">=",
        (_, true, ">") => "<",
        _ => return,
    };
    let always = match op {
        ">=" => true,
        "<" => false,
        _ => return,
    };
    // up through `!`, `&&` and `||` to the statement or expression that branches on it. `!`
    // turns the constant over; an always true part of `&&`, or a never true one of `||`,
    // changes nothing, and is left alone
    let mut c = n;
    let mut value = always;
    let in_condition = loop {
        let Some(p) = tree.parent(c) else {
            break false;
        };
        match p.kind() {
            "parenthesized_expression" => {}
            "unary_expression" if operator(p) == "!" => value = !value,
            "binary_expression" if matches!(operator(p), "&&" | "||") => {
                if (operator(p) == "&&") == value {
                    return;
                }
            }
            "if_statement" | "while_statement" | "do_while_statement" | "for_statement" => {
                break p.child_by_field_name("condition") == Some(c);
            }
            "ternary_expression" => break p.child_by_field_name("condition") == Some(c),
            "elvis_expression" => break p.child_by_field_name("value") == Some(c),
            _ => break false,
        }
        c = p;
    };
    if !in_condition {
        return;
    }
    v.push(at(
        n,
        "ImpossibleSizeCheck",
        format!(
            "A size is never negative, so `{}` is {}; compare with what was meant (> 0?)",
            quoted(text(n, src)),
            if always { "always true" } else { "never true" }
        ),
    ));
}

/// CaseConvertedComparison: `s.toLowerCase() == 'Text'` with an uppercase ASCII letter in the
/// string (or `toUpperCase` and a lowercase one), with `==`, `!=` or `equals`. Only ASCII
/// letters: no Unicode case mapping turns a letter into an ASCII one of the other case.
pub(super) fn case_converted(src: &str, n: Node, v: &mut Vec<Violation>) {
    let (a, b) = if n.kind() == "method_invocation" {
        let arg = call_args(n).and_then(only_named);
        let object = n
            .child_by_field_name("function")
            .and_then(|f| f.child_by_field_name("object"));
        let (Some(o), Some(arg)) = (object, arg) else {
            return;
        };
        (o, arg)
    } else {
        let (Some(l), Some(r)) = (
            n.child_by_field_name("left"),
            n.child_by_field_name("right"),
        ) else {
            return;
        };
        (l, r)
    };
    let convert = |m: Node| {
        let m = unparen(m);
        if m.kind() != "method_invocation" || !call_args(m).is_some_and(|a| named(a).len() <= 1) {
            return None;
        }
        called_method(src, m).filter(|f| matches!(*f, "toLowerCase" | "toUpperCase"))
    };
    let (method, s) = match (
        convert(a),
        plain_quoted(src, b),
        convert(b),
        plain_quoted(src, a),
    ) {
        (Some(m), Some(s), _, _) | (_, _, Some(m), Some(s)) => (m, s),
        _ => return,
    };
    let (clash, case) = if method == "toLowerCase" {
        (s.chars().any(|c| c.is_ascii_uppercase()), "uppercase")
    } else {
        (s.chars().any(|c| c.is_ascii_lowercase()), "lowercase")
    };
    if clash {
        v.push(at(
            n,
            "CaseConvertedComparison",
            format!("After {method}() the value has no {case} letters, so it never equals '{s}'; write the string in the same case or use equalsIgnoreCase", s = quoted(&s)),
        ));
    }
}

/// JenkinsEnvBooleanComparison: `env.NAME == true`, or `!=`, with either boolean on either
/// side: Jenkins keeps environment variables as strings. A file declaring its own `env`
/// (a variable, field, method, closure or catch parameter, loop variable, or a script
/// binding assigned `env = ...`) is left alone.
pub(super) fn env_boolean(src: &str, tree: &Lazy, n: Node, v: &mut Vec<Violation>) {
    let (Some(l), Some(r)) = (
        n.child_by_field_name("left"),
        n.child_by_field_name("right"),
    ) else {
        return;
    };
    let env_read = |e: Node| {
        let e = unparen(e);
        e.kind() == "field_access"
            && e.child_by_field_name("object")
                .is_some_and(|o| o.kind() == "identifier" && text(o, src) == "env")
    };
    let boolean = |b: Node| unparen(b).kind() == "boolean_literal";
    let (read, b) = if env_read(l) && boolean(r) {
        (l, r)
    } else if env_read(r) && boolean(l) {
        (r, l)
    } else {
        return;
    };
    // the names the file declares or binds; only `env` matters
    let own = tree.names(tree.root(), "env", || {
        let mut own = Vec::new();
        crate::preorder(tree.root(), |d| {
            let field = match d.kind() {
                "variable_declarator"
                | "local_variable_declaration"
                | "formal_parameter"
                | "closure_parameter"
                | "catch_formal_parameter" => "name",
                "for_in_statement" => "variable",
                // a script binding, `env = [ok: true]`
                "assignment_expression" => "left",
                _ => return true,
            };
            // `Map a = f(), env = g()` has both names itself
            let mut c = d.walk();
            let name = d
                .children_by_field_name(field, &mut c)
                .find(|x| text(*x, src) == "env");
            own.extend(name.map(|x| ("env".to_string(), x)));
            own.is_empty()
        });
        own
    });
    if own.contains_key("env") {
        return;
    }
    v.push(at(
        n,
        "JenkinsEnvBooleanComparison",
        format!(
            "Jenkins keeps `{}` as a string, so comparing it with {} is always {}; compare with '{}' or use .toBoolean()",
            quoted(text(unparen(read), src)),
            quoted(text(unparen(b), src)),
            if operator(n) == "==" { "false" } else { "true" },
            quoted(text(unparen(b), src))),
    ));
}

/// The tokens of `n` with its tree shape, comments and layout aside: equal for the same code.
/// `None` when the code may give a different answer each time it runs (`it.next()`,
/// `queue.poll()`, `i++`), so a repeat of it isn't dead.
pub(super) fn code_tokens<'a>(src: &'a str, n: Node<'a>) -> Option<Vec<&'a str>> {
    let mut out = Vec::new();
    let mut pure = true;
    crate::preorder(n, |d| {
        let kind = d.kind();
        if kind.contains("comment") {
            return false;
        }
        if matches!(
            kind,
            "update_expression" | "unary_update_expression" | "assignment_expression"
        ) || (kind == "method_invocation"
            && d.child_by_field_name("function")
                .map(|f| f.child_by_field_name("field").unwrap_or(f))
                .is_some_and(|m| {
                    let m = text(m, src);
                    [
                        "next", "poll", "read", "pop", "take", "remove", "random", "nano",
                        "current",
                    ]
                    .iter()
                    .any(|p| m.starts_with(p))
                }))
        {
            pure = false;
        }
        if d.child_count() == 0 || kind == "string_literal" {
            out.push(text(d, src));
            return false;
        }
        out.push(kind);
        true
    });
    pure.then_some(out)
}

/// DuplicateCondition: an `else if` testing the same condition as an earlier branch of the
/// chain, which can never run. (`if (c) { X } else { X }` was measured too: of 85 on the
/// corpus nearly all were placeholders or deliberate defaults, so it isn't a rule.)
/// `chained` holds the ifs already walked as part of a chain, so each chain is walked once,
/// from its head, without climbing to parents (tree-sitter walks down from the root for each).
pub(super) fn if_chain(src: &str, n: Node, chained: &mut HashSet<usize>, v: &mut Vec<Violation>) {
    if chained.contains(&n.id()) {
        return;
    }
    let mut seen = HashSet::new();
    let mut cur = Some(n);
    while let Some(i) = cur.filter(|i| i.kind() == "if_statement") {
        if let Some(c) = i.child_by_field_name("condition").map(unparen) {
            match code_tokens(src, c) {
                Some(tokens) => {
                    if !seen.insert(tokens) {
                        v.push(at(
                            c,
                            "DuplicateCondition",
                            format!("An earlier branch of this if/else chain already tests `{}`, so this branch never runs", quoted(text(unparen(c), src))),
                        ));
                    }
                }
                // it may change what the conditions before it tested (`(x = y()) && q`, #309)
                None => seen.clear(),
            }
        }
        let alt = i.child_by_field_name("alternative");
        if let Some(a) = alt.filter(|a| a.kind() == "if_statement") {
            chained.insert(a.id());
        }
        cur = alt;
    }
}
