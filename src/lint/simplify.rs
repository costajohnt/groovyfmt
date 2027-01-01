//! The rules on conditions and concatenations that Groovy has a shorter or
//! clearer way to write.
//!
//! A fix moves or repeats code, so none is offered for a long statement, or where a comment
//! would be lost. What was run on Groovy 2.4, 3, 4 and 5 is in the tests.

use super::ast::{first_named, is_path, on_its_own, operator, unparen};
use super::options::RuleOptions;
use super::shorter::{MOST_CODE, in_place, number_type};
use super::themes::{Cx, arguments, block_statements, called};
use super::unnecessary::{IMPLICIT_ELSE, is_answer, next_statement};
use super::{Edit, Rule, Violation, at, has_interpolation};
use crate::text;
use tree_sitter::Node;

pub(super) const RULES: &[Rule] = &[
    // Simpler code (src/lint/simplify.rs)
    Rule {
        name: "AddEmptyString",
        default: false,
        description: "`'' + x`",
        why: "It makes a string of `x` by way of another. `x.toString()` or `String.valueOf(x)` says what is meant.",
        bad: "def text = '' + total",
        good: "def text = total.toString()",
        fixable: false,
    },
    Rule {
        name: "ConfusingTernary",
        default: false,
        description: "`x != y ? a : b` or `!x ? a : b`; not a comparison with null, `true` or `false`",
        why: "The answer for no comes first. `x == y ? b : a` is easier to read.",
        bad: "def fee = !order.paid ? 10 : 0",
        good: "def fee = order.paid ? 0 : 10",
        fixable: true,
    },
    Rule {
        name: "ConsecutiveLiteralAppends",
        default: false,
        description: "`append('a').append('b')`, two constants one after the other on a line; not on an object of a class that isn't known to build a text",
        why: "One call with one constant does the same.",
        bad: "def out = new StringBuilder()\nout.append('total').append(': ').append(total)",
        good: "def out = new StringBuilder()\nout.append('total: ').append(total)",
        fixable: true,
    },
    Rule {
        name: "ConsecutiveStringConcatenation",
        default: false,
        description: "`'a' + 'b'`, two constants on a line, at least one of them a string",
        why: "They can be one constant.",
        bad: "def text = 'total' + ': ' + total",
        good: "def text = 'total: ' + total",
        fixable: true,
    },
    Rule {
        name: "CouldBeElvis",
        default: false,
        description: "`if (!x) { x = y }` without an `else`",
        why: "`x = x ?: y` says it in one line.",
        bad: "def greet(name) {\n    if (!name) {\n        name = 'you'\n    }\n    println \"Hello $name\"\n}",
        good: "def greet(name) {\n    name = name ?: 'you'\n    println \"Hello $name\"\n}",
        fixable: true,
    },
    Rule {
        name: "IfStatementCouldBeTernary",
        default: false,
        description: "an `if` and its `else` that only return a constant each, a string, list or map included",
        why: "`return x ? a : b` says it in one line.",
        bad: "def label(order) {\n    if (order.paid) {\n        return 'paid'\n    } else {\n        return 'open'\n    }\n}",
        good: "def label(order) {\n    return order.paid ? 'paid' : 'open'\n}",
        fixable: true,
    },
    Rule {
        name: "InvertedCondition",
        default: false,
        description: "`==` with a constant on the left",
        why: "`x == null` reads the way one says it. In Java the other order guards against `=` for `==` and a null `x`, which Groovy does itself.",
        bad: "if (null == order) {\n    return\n}",
        good: "if (order == null) {\n    return\n}",
        fixable: true,
    },
    Rule {
        name: "InvertedIfElse",
        default: false,
        description: "`if (!x) { } else { }`; not an `if` after an `else`, nor one before an `else if`",
        why: "The `else` is then the case that `x` holds, a double negation. `if (x)` with the blocks swapped is easier to read.",
        bad: "if (!order.paid) {\n    remind(order)\n} else {\n    ship(order)\n}",
        good: "if (order.paid) {\n    ship(order)\n} else {\n    remind(order)\n}",
        fixable: true,
    },
    Rule {
        name: "TernaryCouldBeElvis",
        default: false,
        description: "`x ? x : y`, or `f() ? f() : y`",
        why: "`x ?: y` says it once, and calls a method once.",
        bad: "def name = find()\ndef label = name ? name : 'none'",
        good: "def name = find()\ndef label = name ?: 'none'",
        fixable: true,
    },
];

pub(super) const OPTIONS: &[RuleOptions] = &[RuleOptions {
    rule: "IfStatementCouldBeTernary",
    options: &[IMPLICIT_ELSE],
}];

/// Every rule here, on one node.
pub(super) fn node<'t>(cx: &Cx<'t, '_>, kind: &str, n: Node<'t>, v: &mut Vec<Violation>) {
    match kind {
        "binary_expression" => match operator(n) {
            "+" => concatenation(cx, n, v),
            "==" => inverted_condition(cx, n, v),
            _ => {}
        },
        "ternary_expression" => ternary(cx, n, v),
        "if_statement" => {
            could_be_ternary(cx, n, v);
            inverted_if(cx, n, v);
            could_be_elvis(cx, n, v);
        }
        "method_invocation" => {
            if matches!(called(cx.src, n), Some((Some(_), "append"))) {
                appends(cx, n, v);
            }
        }
        _ => {}
    }
}

/// A fix that puts `with` in the place of `range`, unless that is long or has a comment.
pub(super) fn moved(
    cx: &Cx,
    range: std::ops::Range<usize>,
    with: impl FnOnce() -> String,
) -> Option<Edit> {
    (range.len() <= MOST_CODE && !cx.has_comment(range.clone())).then(|| Edit {
        with: with(),
        range,
    })
}

/// Whether `n` is a constant as CodeNarc means it: a number, a string or `true`.
fn is_constant(n: Node) -> bool {
    matches!(
        n.kind(),
        "string_literal" | "number_literal" | "boolean_literal"
    )
}

/// What is between the quotes of a string that can be joined with another of the same
/// quotes by taking the quotes between them away.
fn joinable<'s>(src: &'s str, n: Node) -> Option<(char, &'s str)> {
    if n.kind() != "string_literal" || has_interpolation(n) {
        return None;
    }
    let t = text(n, src);
    let quote = t.chars().next().filter(|q| matches!(q, '\'' | '"'))?;
    let inner = t.strip_prefix(quote)?.strip_suffix(quote)?;
    // three quotes, and `$` that would begin to interpolate what comes after it
    let plain = !inner.contains(['\\', quote]) && !(quote == '"' && inner.contains('$'));
    plain.then_some((quote, inner))
}

/// The literal that joins `all`, when it is sure to be the same string.
fn joined(src: &str, all: &[Node]) -> Option<String> {
    let parts: Vec<(char, &str)> = all
        .iter()
        .map(|n| joinable(src, *n))
        .collect::<Option<_>>()?;
    let quote = parts.first()?.0;
    if parts.iter().any(|(q, _)| *q != quote) {
        return None;
    }
    let mut out = String::from(quote);
    out.extend(parts.iter().map(|(_, inner)| *inner));
    out.push(quote);
    Some(out)
}

/// How many of the constants at the start of `all` follow one another on a line, and are not
/// all numbers.
fn run(all: &[Node]) -> usize {
    let mut n = usize::from(all.first().is_some_and(|x| is_constant(*x)));
    while n > 0
        && let Some(next) = all.get(n)
        && is_constant(*next)
        && all[n - 1].end_position().row == next.start_position().row
        && !(next.kind() == "number_literal" && all[n - 1].kind() == "number_literal")
    {
        n += 1;
    }
    n
}

/// AddEmptyString and ConsecutiveStringConcatenation, once for a whole chain of `+`.
fn concatenation<'t>(cx: &Cx<'t, '_>, n: Node<'t>, v: &mut Vec<Violation>) {
    if cx.shorter().chained(n) {
        return;
    }
    let is_sum = |x: Node| x.kind() == "binary_expression" && operator(x) == "+";
    let mut all = Vec::new();
    let mut sum = n;
    loop {
        all.extend(sum.child_by_field_name("right"));
        let Some(left) = sum.child_by_field_name("left") else {
            return;
        };
        if !is_sum(left) {
            all.push(left);
            break;
        }
        cx.shorter().chain(left);
        sum = left;
    }
    all.reverse();
    let first = all[0];
    if first.kind() == "string_literal"
        && !has_interpolation(first)
        && matches!(
            text(first, cx.src),
            "''" | "\"\"" | "''''''" | "\"\"\"\"\"\""
        )
    {
        v.push(at(
            sum,
            "AddEmptyString",
            "toString() makes a string of the value without adding it to an empty one".into(),
        ));
    }
    // only at the start: in `xs + 'a' + 'b'` each may be added to a list
    let count = run(&all);
    // a chain of `+` is looked at once, from its outermost one
    if count >= 2 {
        let range = first.start_byte()..all[count - 1].end_byte();
        let with = joined(cx.src, &all[..count]);
        v.push(Violation {
            fix: with
                .and_then(|with| (!cx.has_comment(range.clone())).then_some(Edit { range, with })),
            ..at(
                sum,
                "ConsecutiveStringConcatenation",
                "These constants can be one".into(),
            )
        });
    }
}

/// Whether `append` of the type `t` adds to one text, as far as its name tells.
fn appends_text(t: &str) -> bool {
    let name = t.rsplit('.').next().unwrap_or(t);
    matches!(name, "def" | "var" | "Object" | "Appendable")
        || ["StringBuilder", "StringBuffer", "Writer", "PrintStream"]
            .iter()
            .any(|end| name.ends_with(end))
}

/// ConsecutiveLiteralAppends, once for a whole chain of calls.
fn appends<'t>(cx: &Cx<'t, '_>, n: Node<'t>, v: &mut Vec<Violation>) {
    if cx.shorter().chained(n) {
        return;
    }
    // the only argument of each call, the last first
    let mut calls: Vec<(Node, Option<Node>)> = Vec::new();
    let mut link = n;
    let root = loop {
        let args = arguments(link);
        calls.push((link, if args.len() == 1 { Some(args[0]) } else { None }));
        let Some((Some(on), _)) = called(cx.src, link) else {
            return;
        };
        match called(cx.src, on) {
            Some((Some(_), "append")) if on.kind() == "method_invocation" => {
                cx.shorter().chain(on);
                link = on;
            }
            _ => break on,
        }
    };
    calls.reverse();
    let is_builder = |t: &str| {
        ["StringBuilder", "StringBuffer"]
            .iter()
            .any(|b| cx.is_jdk(t, "java.lang", b))
    };
    let root_type = match root.kind() {
        "object_creation_expression" => {
            root.child_by_field_name("type").map(|t| text(t, cx.src))
        }
        "identifier" => {
            let name = text(root, cx.src);
            cx.shorter()
                .declared_as(cx, name)
                .filter(|_| cx.sees_declaration(name))
                .map(|t| t.trim_start_matches("new "))
        }
        _ => None,
    };
    // a class of the project can keep each thing appended by itself
    if root_type.is_some_and(|t| !appends_text(t)) {
        return;
    }
    let sure = root_type.is_some_and(is_builder);
    let mut from = 0;
    while from < calls.len() {
        let args: Vec<Node> = calls[from..].iter().map_while(|c| c.1).collect();
        let count = run(&args);
        if count >= 2 {
            let range = args[0].start_byte()..args[count - 1].end_byte();
            let with = joined(cx.src, &args[..count]).filter(|_| sure);
            let last = calls[from + count - 1].0;
            v.push(Violation {
                fix: with
                    .filter(|_| !cx.has_comment(range.clone()))
                    .and_then(|with| in_place(cx, last, Edit { range, with })),
                ..at(
                    last,
                    "ConsecutiveLiteralAppends",
                    "One append with one constant does the same".into(),
                )
            });
        }
        from += count.max(1);
    }
}

/// `n` without the `!` it starts with, or with `==` for its `!=`, parentheses kept.
fn opposite(src: &str, n: Node) -> Option<String> {
    let x = unparen(n);
    let (from, to, with) = match x.kind() {
        "unary_expression" if operator(x) == "!" => {
            let operand = x.child_by_field_name("operand")?;
            (x.start_byte(), operand.start_byte(), "")
        }
        "binary_expression" if operator(x) == "!=" => {
            let o = x.child_by_field_name("operator")?;
            (o.start_byte(), o.end_byte(), "==")
        }
        _ => return None,
    };
    Some(format!(
        "{}{with}{}",
        &src[n.start_byte()..from],
        &src[to..n.end_byte()]
    ))
}

/// Whether `n` is `!x`, but not `!!x`.
fn is_negated(n: Node) -> bool {
    let n = unparen(n);
    n.kind() == "unary_expression"
        && operator(n) == "!"
        && n.child_by_field_name("operand")
            .is_some_and(|x| !(x.kind() == "unary_expression" && operator(x) == "!"))
}

/// `n` with its condition the other way round and the two parts after it swapped.
fn swapped(cx: &Cx, n: Node, condition: Node, a: Node, b: Node) -> Option<Edit> {
    let src = cx.src;
    let gaps = [
        condition.end_byte()..a.start_byte(),
        a.end_byte()..b.start_byte(),
    ];
    if gaps.iter().any(|g| cx.has_comment(g.clone())) || cx.has_comment(condition.byte_range()) {
        return None;
    }
    let [first, second] = gaps.map(|g| &src[g]);
    // `!(a in b)` leaves parentheses that `(...)` around the condition makes one pair too many
    let inner = unparen(condition)
        .child_by_field_name("operand")
        .filter(|o| o.kind() == "parenthesized_expression");
    let turned = match inner {
        Some(o) if condition.kind() == "parenthesized_expression" => text(o, src).to_string(),
        // Groovy 2.4 reads no `if (x = f())`, only `if ((x = f()))`
        Some(o)
            if n.kind() == "if_statement"
                && !matches!(
                    unparen(o).kind(),
                    "assignment_expression" | "multi_assignment_expression"
                ) =>
        {
            text(unparen(o), src).to_string()
        }
        _ => opposite(src, condition)?,
    };
    // Groovy 4 reads `?[` as an index that takes null
    let space = if first.ends_with('?') && text(b, src).starts_with('[') {
        " "
    } else {
        ""
    };
    // comments in the two parts move with them
    if n.byte_range().len() > MOST_CODE {
        return None;
    }
    Some(Edit {
        range: n.byte_range(),
        with: format!(
            "{}{}{first}{space}{}{second}{}{}",
            &src[n.start_byte()..condition.start_byte()],
            turned,
            text(b, src),
            text(a, src),
            &src[b.end_byte()..n.end_byte()],
        ),
    })
}

/// ConfusingTernary and TernaryCouldBeElvis.
fn ternary(cx: &Cx, n: Node, v: &mut Vec<Violation>) {
    let part = |f| n.child_by_field_name(f);
    let (Some(c), Some(a), Some(b)) = (part("condition"), part("consequence"), part("alternative"))
    else {
        return;
    };
    let x = unparen(c);
    let nested = |k: Node| matches!(k.kind(), "ternary_expression" | "elvis_expression");
    let differs = x.kind() == "binary_expression" && operator(x) == "!=" && {
        let part = |f| x.child_by_field_name(f);
        let plain = |s: Option<Node>| {
            s.is_some_and(|s| !matches!(unparen(s).kind(), "null_literal" | "boolean_literal"))
        };
        plain(part("left")) && plain(part("right"))
    };
    if differs || is_negated(x) {
        v.push(Violation {
            // `a != b ? c += 1 : c` is valid, and `a == b ? c : c += 1` is not
            fix: (![a, b]
                .iter()
                .any(|&k| nested(k) || k.kind() == "assignment_expression"))
            .then(|| swapped(cx, n, c, a, b))
            .flatten(),
            ..at(
                n,
                "ConfusingTernary",
                "Test for the opposite and swap the two values".into(),
            )
        });
    }
    let same = x.kind() == a.kind()
        && matches!(x.kind(), "identifier" | "method_invocation")
        && text(x, cx.src) == text(a, cx.src);
    if same {
        // a call may do something each time, as may a property, and `x ?: a ? b : c` is another
        // expression
        let sure = x.kind() == "identifier"
            && cx.is_local(x, text(x, cx.src))
            && b.kind() != "ternary_expression";
        v.push(Violation {
            fix: sure
                .then(|| {
                    moved(cx, n.byte_range(), || {
                        format!("{} ?: {}", text(c, cx.src), text(b, cx.src))
                    })
                })
                .flatten(),
            ..at(
                n,
                "TernaryCouldBeElvis",
                "?: says the same without the repetition".into(),
            )
        });
    }
}

/// InvertedCondition.
fn inverted_condition(cx: &Cx, n: Node, v: &mut Vec<Violation>) {
    let part = |f| n.child_by_field_name(f);
    let (Some(l), Some(r)) = (part("left"), part("right")) else {
        return;
    };
    let constant = l.kind() == "null_literal" || (is_constant(l) && !has_interpolation(l));
    if !constant {
        return;
    }
    // `==` asks the left side's class, so the other order is only sure for these
    let is_string = || {
        let name = text(r, cx.src);
        l.kind() == "string_literal"
            && r.kind() == "identifier"
            && cx.sees_declaration(name)
            && cx
                .shorter()
                .type_of(cx, name)
                .is_some_and(|t| cx.is_jdk(t, "java.lang", "String"))
    };
    let sure = (l.kind() == "null_literal"
        && matches!(
            r.kind(),
            "identifier"
                | "field_access"
                | "method_invocation"
                | "safe_navigation_expression"
                | "subscript_expression"
        ))
        || is_string();
    let between = l.end_byte()..r.start_byte();
    v.push(Violation {
        fix: sure
            .then(|| {
                moved(cx, n.byte_range(), || {
                    format!("{}{}{}", text(r, cx.src), &cx.src[between], text(l, cx.src))
                })
            })
            .flatten(),
        ..at(
            n,
            "InvertedCondition",
            "Put the constant on the right side of ==".into(),
        )
    });
}

/// The constant that a statement returns, or a block of only that statement. `answer`: the
/// statement's value is returned without the word too.
fn returned(s: Node, answer: bool) -> Option<Node> {
    let s = match s.kind() {
        "block" => match block_statements(s)[..] {
            [s] => s,
            _ => return None,
        },
        _ => s,
    };
    first_named(s).filter(|x| {
        (s.kind() == "return_statement" || (answer && s.kind() == "expression_statement"))
            && matches!(
                x.kind(),
                "string_literal"
                    | "number_literal"
                    | "boolean_literal"
                    | "null_literal"
                    | "list_literal"
                    | "map_literal"
            )
    })
}

/// IfStatementCouldBeTernary.
fn could_be_ternary(cx: &Cx, n: Node, v: &mut Vec<Violation>) {
    let part = |f| n.child_by_field_name(f);
    let (Some(condition), Some(a)) = (
        part("condition"),
        part("consequence").and_then(|s| returned(s, false)),
    ) else {
        return;
    };
    let (end, b) = match part("alternative") {
        Some(other) => (n, returned(other, false)),
        None => {
            let next = next_statement(cx, n).filter(|s| {
                let last = next_statement(cx, *s).is_none();
                last && cx.options.bool(
                    "IfStatementCouldBeTernary",
                    "checkLastStatementImplicitElse",
                )
            });
            let Some(next) = next else { return };
            (next, returned(next, is_answer(cx, next)))
        }
    };
    let Some(b) = b else { return };
    // `c ? 1 : 2L` is a Long either way
    let alike = a.kind() == b.kind()
        && match a.kind() {
            "number_literal" => {
                let types = [a, b].map(|x| number_type(text(x, cx.src)));
                types[0].is_some() && types[0] == types[1]
            }
            "string_literal" => has_interpolation(a) == has_interpolation(b),
            // UnnecessaryIfStatement has a shorter form
            "boolean_literal" => false,
            _ => true,
        };
    // what follows an `if` that returns either way is dead code, but no rule sees that yet
    let last = next_statement(cx, end).is_none();
    // compiled statically, the `?:` has a type of its own: `c ? [] : ['a']` isn't always a
    // List<String>
    let sure = last
        && (alike || [a, b].iter().any(|x| x.kind() == "null_literal"))
        && !cx.shorter().is_static(cx);
    let bare = matches!(
        condition.kind(),
        "identifier"
            | "field_access"
            | "method_invocation"
            | "safe_navigation_expression"
            | "binary_expression"
            | "unary_expression"
            | "parenthesized_expression"
            | "regex_match_expression"
            | "instanceof_expression"
    );
    v.push(Violation {
        fix: sure
            .then(|| {
                moved(cx, n.start_byte()..end.end_byte(), || {
                    let c = if bare {
                        on_its_own(cx.src, condition)
                    } else {
                        format!("({})", text(condition, cx.src))
                    };
                    format!("return {c} ? {} : {}", text(a, cx.src), text(b, cx.src))
                })
            })
            .flatten(),
        ..at(
            n,
            "IfStatementCouldBeTernary",
            "This can be one return with a ?:".into(),
        )
    });
}

/// InvertedIfElse.
fn inverted_if<'t>(cx: &Cx<'t, '_>, n: Node<'t>, v: &mut Vec<Violation>) {
    let part = |f| n.child_by_field_name(f);
    let after_else = cx.is_marked(n);
    let Some(other) = part("alternative") else {
        return;
    };
    if other.kind() == "if_statement" {
        cx.mark(other);
        return;
    }
    let (Some(condition), Some(body)) = (part("condition"), part("consequence")) else {
        return;
    };
    if after_else || other.kind() != "block" || !is_negated(condition) {
        return;
    }
    v.push(Violation {
        fix: (body.kind() == "block")
            .then(|| swapped(cx, n, condition, body, other))
            .flatten(),
        ..at(
            condition,
            "InvertedIfElse",
            "Test for the opposite and swap the two blocks".into(),
        )
    });
}

/// CouldBeElvis.
fn could_be_elvis(cx: &Cx, n: Node, v: &mut Vec<Violation>) {
    let part = |f| n.child_by_field_name(f);
    let (Some(condition), Some(body), None) =
        (part("condition"), part("consequence"), part("alternative"))
    else {
        return;
    };
    if !is_negated(condition) {
        return;
    }
    let s = match body.kind() {
        "block" => match block_statements(body)[..] {
            [s] => s,
            _ => return,
        },
        _ => body,
    };
    let assignment = s
        .named_child(0)
        .filter(|a| a.kind() == "assignment_expression" && operator(*a) == "=");
    let (Some(x), Some(a)) = (
        unparen(condition).child_by_field_name("operand"),
        assignment,
    ) else {
        return;
    };
    let (Some(l), Some(r)) = (
        a.child_by_field_name("left"),
        a.child_by_field_name("right"),
    ) else {
        return;
    };
    let x = unparen(x);
    if x.byte_range().len() > 200 || !is_path(x) || text(x, cx.src) != text(l, cx.src) {
        return;
    }
    // the `if` ends with its `;`, so what follows on the line would join
    let rest = cx.src[n.end_byte()..].lines().next().unwrap_or("").trim();
    // the last statement may be the value of the method, and a property has a setter
    let sure = x.kind() == "identifier"
        && cx.is_local(n, text(x, cx.src))
        && cx.is_dropped(n)
        && !cx.in_conditions(n)
        && (rest.is_empty() || rest.starts_with("//"))
        && !cx.shorter().is_static(cx)
        && !matches!(
            r.kind(),
            "command_chain" | "assignment_expression" | "closure" | "lambda_expression"
        );
    let wrap = r.kind() == "ternary_expression";
    v.push(Violation {
        fix: sure
            .then(|| {
                moved(cx, n.byte_range(), || {
                    let (x, r) = (text(x, cx.src), text(r, cx.src));
                    if wrap {
                        format!("{x} = {x} ?: ({r})")
                    } else {
                        format!("{x} = {x} ?: {r}")
                    }
                })
            })
            .flatten(),
        ..at(
            n,
            "CouldBeElvis",
            "This can be one assignment with ?:".into(),
        )
    });
}

#[cfg(test)]
mod tests {
    use crate::config::Config;
    use crate::lint::themes::tests::{lines, walk};
    use crate::lint::unnecessary::tests::{fixed, fixes, reports_only, silent};
    use std::path::Path;

    #[test]
    fn concatenation() {
        let rule = "ConsecutiveStringConcatenation";
        fixes(
            rule,
            &[
                ("x = 'a' + 'b' + 'c' + d\n", "x = 'abc' + d\n"),
                ("x = \"a\" + \"b\"\n", "x = \"ab\"\n"),
                ("f('a' + 'b', 'c' + '$d')\n", "f('ab', 'c$d')\n"),
                ("assert x == 'a' + 'b'\n", "assert x == 'ab'\n"),
            ],
        );
        reports_only(
            rule,
            &[
                // joined, `$b` would be a variable
                "x = \"a$b\" + \"c\"\n",
                "x = \"a\\$\" + \"b\"\n",
                "x = 'a' + \"b\"\n",
                "x = 'a\\n' + 'b'\n",
                "x = 'a' + 1\n",
                "x = '''a''' + '''b'''\n",
                "x = 'a' + /* why */ 'b'\n",
            ],
        );
        silent(
            rule,
            &[
                // `x` may be a list
                "y = x + 'a' + 'b'\n",
                "x = 'a' +\n    'b'\n",
                "x = 1 + 2\n",
                "x = 'a' + b + 'c'\n",
                "x = 'a' - 'b'\n",
                "x = 'a' + ('b' + c)\n",
            ],
        );
        let rule = "AddEmptyString";
        reports_only(rule, &["x = '' + a\n", "x = \"\" + a + b\n"]);
        silent(
            rule,
            &[
                "x = a + ''\n",
                "x = ' ' + a\n",
                "x = '' - a\n",
                "x = \"$a\" + b\n",
            ],
        );
    }

    #[test]
    fn appends() {
        let rule = "ConsecutiveLiteralAppends";
        fixes(
            rule,
            &[
                (
                    "def f(StringBuilder b) { b.append('a').append('b').append('c').append(d) }\n",
                    "def f(StringBuilder b) { b.append('abc').append(d) }\n",
                ),
                (
                    "x = new StringBuilder().append(a).append('b').append('c')\n",
                    "x = new StringBuilder().append(a).append('bc')\n",
                ),
            ],
        );
        reports_only(
            rule,
            &[
                // any class can have an append
                "x.append('a').append('b')\n",
                "def f(StringBuilder b) { b.append('a').append(1) }\n",
                "def x = new StringWriter()\nx.append('a').append('b')\n",
                "def f(java.io.Writer x) { x.append('a').append('b') }\n",
                "def f(x) { x.append('a').append('b') }\n",
                "def f(StringBuilder b) { b.append(\"$a\").append('b') }\n",
            ],
        );
        assert_eq!(
            lines(
                "x.append('a').append('b').append(c).append('d').append('e')\n",
                rule
            ),
            [1, 1]
        );
        silent(
            rule,
            &[
                "x.append('a')\nx.append('b')\n",
                "x.append('a').append(b)\n",
                "x.append(1).append(2)\n",
                "x.append('a')\n    .append('b')\n",
                "x.append('a', 1).append('b')\n",
                "x.append('a').add('b')\n",
                // a list of clauses
                "x = new Clauses().append('a').append('b')\n",
                "def x = new Clauses()\nx.append('a').append('b')\n",
                "def f(Clauses x) { x.append('a').append('b') }\n",
            ],
        );
    }

    #[test]
    fn ternaries() {
        let rule = "ConfusingTernary";
        fixes(
            rule,
            &[
                ("x = a != b ? c : d\n", "x = a == b ? d : c\n"),
                ("x = !a ? 1 : f(2)\n", "x = a ? f(2) : 1\n"),
                ("x = (!a.b()) ? c + 1 : d\n", "x = (a.b()) ? d : c + 1\n"),
                ("x = a != b ? (c += 1) : c\n", "x = a == b ? c : (c += 1)\n"),
                (
                    "x = !(a && b)\n    ? c\n    : d\n",
                    "x = (a && b)\n    ? d\n    : c\n",
                ),
            ],
        );
        reports_only(
            rule,
            &[
                "x = !a ? b : c ? d : e\n",
                "x = !a /* why */ ? b : c\n",
                "x = (a != b) ? c += 1 : c\n",
            ],
        );
        silent(
            rule,
            &[
                "x = a != null ? b : c\n",
                "x = a != true ? b : c\n",
                "x = a == b ? c : d\n",
                "x = !!a ? b : c\n",
                "x = !a ?: b\n",
                "x = !a && b ? c : d\n",
            ],
        );
        let rule = "TernaryCouldBeElvis";
        fixes(
            rule,
            &[
                ("def a\nx = a ? a : b\n", "def a\nx = a ?: b\n"),
                ("def a\nx = (a) ? a : b + 1\n", "def a\nx = (a) ?: b + 1\n"),
            ],
        );
        reports_only(
            rule,
            &["x = a() ? a() : b\n", "def a\nx = a ? a : b ? c : d\n"],
        );
        silent(
            rule,
            &["x = a ? b : a\n", "x = a.b ? a.b : c\n", "x = !a ? a : b\n"],
        );
    }

    #[test]
    fn inverted() {
        let rule = "InvertedCondition";
        fixes(
            rule,
            &[
                (
                    "if (null == a.b()) { c() }\n",
                    "if (a.b() == null) { c() }\n",
                ),
                (
                    "def f(String a) { 'b' == a }\n",
                    "def f(String a) { a == 'b' }\n",
                ),
            ],
        );
        reports_only(
            rule,
            &[
                "x = 1 == a\n",
                "def f(a) { 'b' == a }\n",
                "x = null == a + b\n",
            ],
        );
        silent(
            rule,
            &[
                "x = a == null\n",
                "x = null != a\n",
                "x = \"$a\" == b\n",
                "x = 1 < a\n",
            ],
        );
        let rule = "InvertedIfElse";
        fixes(
            rule,
            &[
                (
                    "if (!a) {\n  b() // one\n} else {\n  c()\n}\n",
                    "if (a) {\n  c()\n} else {\n  b() // one\n}\n",
                ),
                (
                    "if (!(a in b)) { c() } else { d() }\n",
                    "if (a in b) { d() } else { c() }\n",
                ),
                (
                    "if (!((a) && (b))) { c() } else { d() }\n",
                    "if ((a) && (b)) { d() } else { c() }\n",
                ),
            ],
        );
        reports_only(
            rule,
            &[
                "if (!a) b()\nelse { c() }\n",
                "if (!a) { b() } /* c */ else { d() }\n",
            ],
        );
        silent(
            rule,
            &[
                "if (!a) { b() }\n",
                "if (!a) { b() } else if (c) { d() }\n",
                "if (a) { b() } else if (!c) { d() } else { e() }\n",
                "if (a) { b() } else { c() }\n",
                "if (!a && b) { c() } else { d() }\n",
                "if (!a) { b() } else c()\n",
            ],
        );
    }

    #[test]
    fn if_to_ternary() {
        let rule = "IfStatementCouldBeTernary";
        fixes(
            rule,
            &[
                (
                    "def f() {\n  if (a && b) { return 1 }\n  else { return 2 }\n}\n",
                    "def f() {\n  return a && b ? 1 : 2\n}\n",
                ),
                // without parentheses this would return `a`
                (
                    "def f() {\n  if (a\n      - b) { return 1 }\n  return 2\n}\n",
                    "def f() {\n  return (a\n      - b) ? 1 : 2\n}\n",
                ),
                (
                    "def f() {\n  if (a\n      .b()) { return 1 }\n  return 2\n}\n",
                    "def f() {\n  return a\n      .b() ? 1 : 2\n}\n",
                ),
                (
                    "def f() {\n  if (a) return 'b'\n  return null\n}\n",
                    "def f() {\n  return a ? 'b' : null\n}\n",
                ),
                (
                    "def f() {\n  if (a) return []\n  [1]\n}\n",
                    "def f() {\n  return a ? [] : [1]\n}\n",
                ),
            ],
        );
        reports_only(
            rule,
            &[
                // what follows would be reported as dead code
                "def f() {\n  if (a) { return 1 } else { return 2 }\n  g()\n}\n",
                // the 1 would become a BigDecimal
                "def f() { if (a) { return 1 } else { return 2.5 } }\n",
                "def f() { if (a) { return 1 } else { return 'b' } }\n",
                "def f() { if (a) { return true } else { return false } }\n",
                "def f() { if (a) { return 1 } else { /* why */ return 2 } }\n",
                "def f() { if (a) { return \"$b\" } else { return 'c' } }\n",
            ],
        );
        silent(
            rule,
            &[
                "def f() { if (a) { return b } else { return 1 } }\n",
                "def f() { if (a) { return 1 }\n  b()\n  return 2 }\n",
                "def f() { if (a) { b(); return 1 } else { return 2 } }\n",
                "def f() { if (a) { 1 } else { 2 } }\n",
                "def f() { if (b) { if (a) { return 1 }\n  2 }\n  c() }\n",
            ],
        );
        let cfg = Config::parse(&format!(
            "[lint]\n{rule} = {{ checkLastStatementImplicitElse = false }}\n"
        ))
        .unwrap();
        let cx = crate::lint::Context::new(|_| None).for_config(&cfg);
        let src = "def f() { if (a) { return 1 }\n return 2 }\n";
        let vs = crate::lint::lint_with(Path::new("A.groovy"), src, &cx).unwrap();
        assert!(vs.iter().all(|v| v.rule != rule));
    }

    #[test]
    fn elvis() {
        let rule = "CouldBeElvis";
        fixes(
            rule,
            &[
                (
                    "def f(a) {\n  if (!a) {\n    a = b()\n  }\n  a\n}\n",
                    "def f(a) {\n  a = a ?: b()\n  a\n}\n",
                ),
                (
                    "def a = b()\nif (!a) a = c ? d : e\nf(a)\n",
                    "def a = b()\na = a ?: (c ? d : e)\nf(a)\n",
                ),
            ],
        );
        reports_only(
            rule,
            &[
                // the value of the method would be another
                "def f(a) { if (!a) { a = 1 } }\n",
                // `b = b` may call a setter
                "class A { def b; def f() { if (!b) { b = 1 }\n  c() } }\n",
                "def f(a) { if (!a.b) { a.b = 1 }\n  c() }\n",
                "def f(a) { if (!a) { a = 1 /* why */ }\n  c() }\n",
                "@CompileStatic class A { def f(a) { if (!a) { a = 1 }\n  c() } }\n",
            ],
        );
        silent(
            rule,
            &[
                "def f(a) { if (!a) { b = 1 }\n  c() }\n",
                "def f(a) { if (!a) { a += 1 }\n  c() }\n",
                "def f(a) { if (!a) { a = 1 } else { d() }\n  c() }\n",
                "def f(a) { if (!a) { a = 1; d() }\n  c() }\n",
                "def f(a) { if (a) { a = 1 }\n  c() }\n",
                "def f(a) { if (a == null) { a = 1 }\n  c() }\n",
            ],
        );
    }

    #[test]
    fn long_code_is_only_reported() {
        let long = "b()\n".repeat(2000);
        let src = format!("if (!a) {{\n{long}}} else {{\nc()\n}}\n");
        assert_eq!(fixed(&src, "InvertedIfElse"), (src, vec![1]));
    }

    #[test]
    fn these_rules_are_linear() {
        for (what, open, close) in [
            ("if in if", "if (!a) { b = null == c\n", "} else { d() }\n"),
            ("else in else", "if (a) { return 1 } else {\n", "}\n"),
            (
                "closures",
                "a.collect { it.collect { !a ? b : (c +\n",
                ") } }.flatten()\n",
            ),
        ] {
            let run = |n: usize| {
                let src = format!("def f() {{\n{}d\n{}}}\n", open.repeat(n), close.repeat(n));
                std::hint::black_box(walk(&src));
            };
            crate::scaling::assert_scales_up_to(what, run, 25, 400, 4, 8);
        }
        for (what, start, one) in [
            ("a chain of +", "'a'", " + 'a'"),
            ("a chain of calls", "x", ".append('a').append(b)"),
            ("ternaries", "1", " == a ? a : a"),
        ] {
            let run = |n: usize| {
                std::hint::black_box(walk(&format!("x = {start}{}\n", one.repeat(n))));
            };
            crate::scaling::assert_scales_up_to(what, run, 50, 800, 4, 8);
        }
        let line = |n: usize| {
            let one = "if (!a) { a = 'b' + 'c' }; ";
            std::hint::black_box(walk(&format!("def f(a) {{ {} }}\n", one.repeat(n))));
        };
        crate::scaling::assert_scales_up_to("a line of ifs", line, 250, 8_000, 4, 8);
    }

    // each of these gave another value, or did not compile, on one of Groovy 2.4, 3, 4 and 5

    #[test]
    fn a_list_after_the_question_mark() {
        fixes(
            "ConfusingTernary",
            &[
                ("def r = !x?1:[2]\n", "def r = x? [2]:1\n"),
                ("def r = x != a ?b:[2]\n", "def r = x == a ? [2]:b\n"),
                ("def r = !x ? 1 : [2]\n", "def r = x ? [2] : 1\n"),
            ],
        );
    }

    #[test]
    fn an_assignment_keeps_its_parentheses() {
        fixes(
            "InvertedIfElse",
            &[
                (
                    "if (!(x = f())) { a() } else { b() }\n",
                    "if ((x = f())) { b() } else { a() }\n",
                ),
                (
                    "if (!(x += 1)) { a() } else { b() }\n",
                    "if ((x += 1)) { b() } else { a() }\n",
                ),
            ],
        );
    }

    #[test]
    fn a_ternary_has_a_type_of_its_own() {
        for word in ["CompileStatic", "TypeChecked"] {
            reports_only(
                "IfStatementCouldBeTernary",
                &[&format!(
                    "@groovy.transform.{word}\nclass A {{\n  List<String> f(boolean c) {{\n    if (c) {{ return [] }}\n    return ['a']\n  }}\n}}\n"
                )],
            );
        }
    }

    #[test]
    fn a_property_can_do_something_each_time() {
        reports_only(
            "TernaryCouldBeElvis",
            &[
                "class A {\n  def getX() { ++n }\n  def f() { x ? x : 0 }\n}\n",
                "def f() { x ? x : 0 }\n",
            ],
        );
        fixes(
            "TernaryCouldBeElvis",
            &[("def f(x) { x ? x : 0 }\n", "def f(x) { x ?: 0 }\n")],
        );
    }

    #[test]
    fn an_assignment_that_a_method_may_return() {
        reports_only(
            "CouldBeElvis",
            &[
                "def f(c, x) {\n  switch (c) {\n    case 1:\n      if (!x) { x = 5 }\n      break\n  }\n}\n",
                "def f(c, x) {\n  if (c) if (!x) { x = 5 }\n  g()\n}\n",
                "def x = 0\nif (!x) { x = 5 }\ndef f() { }\nclass B { }\n",
            ],
        );
        fixes(
            "CouldBeElvis",
            &[(
                "def f(c, x) {\n  switch (c) {\n    case 1:\n      if (!x) { x = 5 }\n      // c\n      g(x)\n  }\n}\n",
                "def f(c, x) {\n  switch (c) {\n    case 1:\n      x = x ?: 5\n      // c\n      g(x)\n  }\n}\n",
            )],
        );
    }

    #[test]
    fn elvis_where_more_follows_or_the_value_is_code() {
        reports_only(
            "CouldBeElvis",
            &[
                "def f(x) { if (!x) x = 3; x }\n",
                "def f(x) { if (!x) x = 3; return x }\n",
                "def f(x) { if (!x) { x = 3 }; x }\n",
                "def f(x) { if (!x) { x = 3 } /* c */\n x }\n",
                "def f(x) {\n  if (!x) { x = y -> y + 1 }\n  x\n}\n",
                "def f(x) {\n  if (!x) { x = { 1 } }\n  x\n}\n",
            ],
        );
        fixes(
            "CouldBeElvis",
            &[(
                "def f(x) {\n  if (!x) x = 3; // c\n  x\n}\n",
                "def f(x) {\n  x = x ?: 3 // c\n  x\n}\n",
            )],
        );
    }

    /// `x` where a property of that name could be read
    #[test]
    fn a_name_declared_elsewhere() {
        for f in [
            "xs.each { x -> g(x) }\n    x ? x : 0",
            "if (y) { def x = 1 }\n    x ? x : 0",
            "for (x in y) { }\n    x ? x : 0",
            "for (x in x ? x : []) { }",
            "try { g() } catch (x) { }\n    x ? x : 0",
            "g(x ? x : 0)\n    def x = 1",
            "def x = x ? x : 0",
        ] {
            let src =
                format!("class A {{\n  def getX() {{ ++n }}\n  def f(y) {{\n    {f}\n  }}\n}}\n");
            reports_only("TernaryCouldBeElvis", &[&src]);
        }
        reports_only(
            "TernaryCouldBeElvis",
            &[
                "g { def x = 1 }\nh { x ? x : 0 }\n",
                "def f(x) { }\nd.with { x ? x : 0 }\n",
                "def x = 1\ndef f() { x ? x : 0 }\n",
                "@Field def x = 1\nx ? x : 0\n",
                // sure, but the name has another meaning in the file
                "class A {\n  def x\n  def f(x) { x ? x : 0 }\n}\n",
            ],
        );
        for (a, b) in [
            ("def x = g()\nh { y(", ") }\n"),
            ("for (x in xs) { g(", ") }\n"),
            ("for (def x = 1; x < 3; x++) { g(", ") }\n"),
            ("try { g() } catch (x) { h(", ") }\n"),
            ("xs.each { x -> g(", ") }\n"),
            ("class A {\n  A(x) { g(", ") }\n}\n"),
            ("def (x, y) = g()\nh(", ")\n"),
            ("switch (y) {\n  case 1:\n    def x = g()\n    h(", ")\n}\n"),
        ] {
            let (src, want) = (format!("{a}x ? x : 0{b}"), format!("{a}x ?: 0{b}"));
            fixes("TernaryCouldBeElvis", &[(&src, &want)]);
        }
    }

    #[test]
    fn elvis_in_a_condition_of_spock() {
        let spec = |b: &str| {
            format!(
                "class A extends Specification {{\n  def f() {{\n    given:\n    def x = 0\n    {b}\n    x == 5\n  }}\n}}\n"
            )
        };
        for b in [
            "expect:\n    x == 0\n    if (!x) { x = 5 }",
            "then:\n    x == 0\n    and:\n    x < 1\n    if (!x) { x = 5 }",
        ] {
            reports_only("CouldBeElvis", &[&spec(b)]);
        }
        fixes(
            "CouldBeElvis",
            &[(
                &spec("expect:\n    x\n    when:\n    g()\n    if (!x) { x = 5 }"),
                &spec("expect:\n    x\n    when:\n    g()\n    x = x ?: 5"),
            )],
        );
    }

    #[test]
    fn a_multiple_assignment_keeps_its_parentheses() {
        fixes(
            "InvertedIfElse",
            &[(
                "if (!((a, b) = [1, 2])) { c() } else { d() }\n",
                "if (((a, b) = [1, 2])) { d() } else { c() }\n",
            )],
        );
    }
}
