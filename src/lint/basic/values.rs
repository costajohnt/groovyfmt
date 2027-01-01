//! Rules on strings, lists, sets and maps.

use super::super::ast::{
    Lazy, call, call_args, called_method, first_named, is_comment, is_path, named, only_named,
    operator, plain_quoted, unparen, variables,
};
use super::super::{Violation, at, has_interpolation, is_literal, quoted};
use super::conditions::plain_subject;
use crate::text;
use std::collections::HashSet;
use tree_sitter::Node;

/// StringLeftShiftDiscarded: `s << x` as a statement on a local String. Groovy's
/// `String.leftShift` returns a new StringBuffer and leaves the String alone (checked with
/// Groovy 4.0.24), so the statement does nothing. Only a local declared as `String` or with
/// a plain string literal, never assigned anything but one, and only where the
/// statement's value goes nowhere: not the last statement of a closure, method or script
/// (#212). The message offers fixes without naming one: in geoclimate, `+=` alone would have
/// built broken SQL from a string later joined to others (#229).
pub(super) fn string_left_shift<'a>(
    src: &str,
    tree: &Lazy<'a>,
    n: Node<'a>,
    v: &mut Vec<Violation>,
) {
    let Some(stmt) = tree.up(n).filter(|p| p.kind() == "expression_statement") else {
        return;
    };
    let mut left = n;
    while left.kind() == "binary_expression"
        && left
            .child_by_field_name("operator")
            .is_some_and(|o| o.kind() == "<<")
    {
        let Some(l) = left.child_by_field_name("left") else {
            return;
        };
        left = l;
    }
    if left.kind() != "identifier" || value_used(src, tree, stmt) {
        return;
    }
    let name = text(left, src);
    let Some(scope) = string_local(src, tree, stmt, name) else {
        return;
    };
    let reassigned = tree.names(scope, "reassigned", || {
        let mut all = Vec::new();
        crate::preorder(scope, |x| {
            if x.kind() == "assignment_expression"
                && let Some(l) = x.child_by_field_name("left")
                && l.kind() == "identifier"
                && !(x
                    .child_by_field_name("operator")
                    .is_some_and(|o| o.kind() == "=")
                    && x.child_by_field_name("right")
                        .is_some_and(|r| r.kind() == "string_literal" && !has_interpolation(r)))
            {
                all.push((text(l, src).to_string(), l));
            }
            true
        });
        all
    });
    if !reassigned.contains_key(name) {
        v.push(at(
            stmt,
            "StringLeftShiftDiscarded",
            format!("`{name}` is a String: `<<` returns a new StringBuffer and leaves `{name}` unchanged, so the statement has no effect. To collect into `{name}`, make it a StringBuilder or write `{name} += ...`, and check what the code reading `{name}` expects", name = quoted(name)),
        ));
    }
}

/// Whether a statement's value can be used: it is, or ends, what a closure (but one passed to
/// `.each { }` and the like), a non-void method or a script returns, or the statement isn't in
/// a plain block or branch.
pub(super) fn value_used(src: &str, tree: &Lazy, stmt: Node) -> bool {
    let mut n = stmt;
    for p in tree.above(stmt) {
        match p.kind() {
            "block" | "closure" | "source_file" => {
                // a script's methods and classes aren't statements: the last statement before
                // them is the script's result (#230)
                let mut next = tree.after(n);
                while next.is_some_and(|x| {
                    is_comment(x)
                        || p.kind() == "source_file"
                            && x.kind().ends_with("_declaration")
                            && !matches!(
                                x.kind(),
                                "local_variable_declaration" | "multi_assignment_declaration"
                            )
                }) {
                    next = next.and_then(|x| tree.after(x));
                }
                if next.is_some() {
                    return false;
                }
                match p.kind() {
                    "closure" => return !super::super::spock::discarded(tree, p, src),
                    "source_file" => return true,
                    _ => {}
                }
            }
            "if_statement" | "try_statement" | "catch_clause" | "labeled_statement" => {}
            "for_statement" | "for_in_statement" | "while_statement" | "do_while_statement" => {
                return false;
            }
            "method_declaration" => {
                return p
                    .child_by_field_name("return_type")
                    .is_none_or(|t| text(t, src) != "void");
            }
            _ => return true,
        }
        n = p;
    }
    true
}

/// The block declaring `name` as a String local, seen from `at`.
pub(super) fn string_local<'a>(
    src: &str,
    tree: &Lazy<'a>,
    at: Node,
    name: &str,
) -> Option<Node<'a>> {
    let (scope, d) = local(src, tree, at, name)?;
    let ty = d.child_by_field_name("type").map(|t| text(t, src));
    let literal = || {
        let list = || {
            let is_literal = |v: Node| v.kind() == "string_literal" && !has_interpolation(v);
            let all = variables(d).into_iter();
            all.filter(|(_, value)| value.is_some_and(is_literal))
                .map(|(name, _)| (text(name, src).to_string(), name))
                .collect()
        };
        tree.names(d, "literals", list).contains_key(name)
    };
    (ty == Some("String") || ty.is_none() && literal()).then_some(scope)
}

/// The declaration of the local `name` seen from `at`, and the block it is in: the nearest one
/// before it, walking out through blocks and closures (whose parameters shadow it). `None` too
/// when it is further out than any real code nests, so that each name in deep code doesn't go
/// through all around it.
fn local<'a>(src: &str, tree: &Lazy<'a>, at: Node, name: &str) -> Option<(Node<'a>, Node<'a>)> {
    const MOST: usize = 200;
    let named = |x: Option<Node>| x.is_some_and(|x| text(x, src) == name);
    let mut before = at.start_byte();
    for p in tree.above(at).take(MOST) {
        match p.kind() {
            "method_declaration"
            | "constructor_declaration"
            | "lambda_expression"
            | "class_body" => return None,
            "closure" => {
                let parameters = tree.names(p, "parameters", || {
                    let mut all = Vec::new();
                    if let Some(ps) = first_named(p).filter(|c| c.kind() == "closure_parameters") {
                        crate::preorder(ps, |x| {
                            if x.kind() == "identifier" {
                                all.push((text(x, src).to_string(), x));
                            }
                            true
                        });
                    }
                    all
                });
                if parameters.contains_key(name) {
                    return None;
                }
            }
            "catch_clause" => {
                if named(
                    p.child_by_field_name("parameter")
                        .and_then(|c| c.child_by_field_name("name")),
                ) {
                    return None;
                }
            }
            "for_in_statement" if named(p.child_by_field_name("variable")) => return None,
            _ => {}
        }
        let locals = tree.names(p, "locals", || locals(src, p));
        let earlier = locals.get(name).and_then(|all| {
            let is_before = |x: &usize| tree.node(*x).is_some_and(|x| x.start_byte() < before);
            let i = all.partition_point(is_before);
            tree.node(*all[..i].last()?)
        });
        if let Some(x) = earlier {
            let d = tree.parent(x)?;
            let d = match d.kind() {
                "variable_declarator" => tree.parent(d)?,
                _ => d,
            };
            return (d.kind() == "local_variable_declaration").then_some((p, d));
        }
        before = p.start_byte();
    }
    None
}

/// LocalVariableCalled: `keyAlias keyAlias` or `keyAlias(x)` after `def keyAlias = ...`. Groovy
/// takes a call whose name is a local variable for `keyAlias.call(x)`, even where a method of
/// that name is there or the closure's delegate has one (checked with Groovy 3.0.24 and 4.0.24),
/// and only a closure or an object with a `call` method has that. Reported when the variable
/// holds something else for certain, or is the call's only argument: a setting of a build
/// script given a variable of its own name. `declared` holds the names of the file's locals.
pub(super) fn local_called<'a>(
    src: &str,
    tree: &Lazy<'a>,
    n: Node<'a>,
    declared: &HashSet<&str>,
    v: &mut Vec<Violation>,
) {
    let callee = match n.kind() {
        "method_invocation" => n.child_by_field_name("function"),
        "command_chain" => n.child_by_field_name("receiver"),
        _ => n.named_child(0),
    };
    let Some(callee) = callee.filter(|f| f.kind() == "identifier") else {
        return;
    };
    let name = text(callee, src);
    if !declared.contains(name) {
        return;
    }
    let args = if n.kind() == "method_invocation" {
        call_args(n).map(named).unwrap_or_default()
    } else {
        // a bare `name` is a statement without arguments
        call(n, tree).map(|c| c.args).unwrap_or_default()
    };
    // `x equalTo(42)` is a condition of Spock's with a matcher, `pets { age > 5 }` one of a where
    // query of Grails', and `"${i; j}"` two statements
    let Some(&first) = args.first().filter(|_| !src.contains("amcrest")) else {
        return;
    };
    if first.kind() == "closure" || src[callee.end_byte()..first.start_byte()].contains(';') {
        return;
    }
    let Some((scope, d)) = local(src, tree, n, name) else {
        return;
    };
    let value = variables(d)
        .into_iter()
        .rfind(|(x, _)| text(*x, src) == name)
        .and_then(|(_, value)| value);
    let ty = d.child_by_field_name("type").map(|t| text(t, src));
    let itself = matches!(args[..], [a] if text(a, src).trim_start_matches('*') == name);
    let is_closure = value.is_some_and(|x| {
        matches!(
            unparen(x).kind(),
            "closure"
                | "lambda_expression"
                | "method_pointer_expression"
                | "method_reference_expression"
        )
    });
    let plain = match ty {
        Some(t) => matches!(
            t,
            "String" | "int" | "Integer" | "long" | "Long" | "boolean" | "Boolean" | "File"
        ),
        None => {
            value.is_some_and(|x| never_callable(src, x))
                && !tree
                    .names(scope, "assigned", || assigned(src, scope))
                    .contains_key(name)
        }
    };
    if plain || (itself && ty.is_none() && !is_closure) {
        let name = quoted(name);
        v.push(at(
            callee,
            "LocalVariableCalled",
            format!("`{name}` is a local variable here, so this is `{name}.call(...)` and not a call of a method `{name}`; rename the variable"),
        ));
    }
}

/// Whether a value is a string, number, boolean, list or map, as far as its syntax shows. For
/// `a ?: b` one of the two is enough: they are meant to be alike.
fn never_callable(src: &str, n: Node) -> bool {
    let n = unparen(n);
    let any = |fields: [&str; 2]| {
        fields
            .iter()
            .filter_map(|f| n.child_by_field_name(f))
            .any(|x| never_callable(src, x))
    };
    match n.kind() {
        "string_literal" | "number_literal" | "boolean_literal" | "list_literal"
        | "map_literal" => true,
        "elvis_expression" => any(["value", "default"]),
        "ternary_expression" => any(["consequence", "alternative"]),
        "method_invocation" => {
            n.child_by_field_name("function")
                .is_some_and(|f| matches!(text(f, src), "System.getenv" | "System.getProperty"))
                && call_args(n).is_some_and(|a| !named(a).is_empty())
                || matches!(
                    called_method(src, n),
                    Some("toString" | "toInteger" | "toBoolean" | "trim")
                )
        }
        _ => false,
    }
}

/// The names that `block` assigns to.
fn assigned<'a>(src: &str, block: Node<'a>) -> Vec<(String, Node<'a>)> {
    let mut all = Vec::new();
    crate::preorder(block, |x| {
        if x.kind() == "assignment_expression"
            && let Some(l) = x.child_by_field_name("left")
            && l.kind() == "identifier"
        {
            all.push((text(l, src).to_string(), l));
        }
        true
    });
    all
}

/// The locals the statements of `block` declare, with their names.
fn locals<'a>(src: &str, block: Node<'a>) -> Vec<(String, Node<'a>)> {
    let mut out = Vec::new();
    let mut c = block.walk();
    for d in block.named_children(&mut c) {
        if matches!(
            d.kind(),
            "local_variable_declaration" | "multi_assignment_declaration"
        ) {
            let names = variables(d).into_iter().map(|(name, _)| name);
            out.extend(names.map(|name| (text(name, src).to_string(), name)));
        }
    }
    out
}

/// The value of a constant element, for comparing set elements: `'a'` and `"a"` are equal,
/// `1` and `'1'` are not.
pub(super) fn element(src: &str, n: Node) -> Option<(bool, String)> {
    if !is_literal(n) {
        return None;
    }
    super::super::constant_value(n, src).map(|s| (n.kind() == "string_literal", s))
}

/// DuplicateSetValue: `[1, 2, 1] as Set` (any type ending in `Set`).
pub(super) fn duplicate_set_value(src: &str, n: Node, v: &mut Vec<Violation>) {
    let ty = n.child_by_field_name("type").map_or("", |t| text(t, src));
    let base = ty
        .split('<')
        .next()
        .unwrap_or("")
        .rsplit('.')
        .next()
        .unwrap_or("");
    let Some(list) = n
        .child_by_field_name("value")
        .filter(|l| l.kind() == "list_literal" && base.ends_with("Set"))
    else {
        return;
    };
    let mut seen = HashSet::new();
    let mut c = list.walk();
    for e in list.named_children(&mut c) {
        if let Some(k) = element(src, e)
            && !seen.insert(k)
        {
            v.push(at(
                e,
                "DuplicateSetValue",
                format!(
                    "The value {} appears more than once in this {base}, which keeps only one; remove the copy or fix the value",
                    quoted(text(e, src)), base = quoted(base)),
            ));
        }
    }
}

/// RemoveAllOnSelf: `list.removeAll(list)`.
pub(super) fn remove_all_on_self(src: &str, n: Node, v: &mut Vec<Violation>) {
    let Some(f) = n
        .child_by_field_name("function")
        .filter(|f| f.kind() == "field_access")
    else {
        return;
    };
    if f.child_by_field_name("field").map(|x| text(x, src)) != Some("removeAll") {
        return;
    }
    let Some(o) = f.child_by_field_name("object").filter(|o| is_path(*o)) else {
        return;
    };
    let args = n.child_by_field_name("arguments");
    if let Some(a) = args
        && only_named(a).is_some_and(|x| text(x, src) == text(o, src))
    {
        v.push(at(
            n,
            "RemoveAllOnSelf",
            format!(
                "`{}` empties the collection less clearly than `{}.clear()`, and can throw ConcurrentModificationException; use clear()",
                quoted(text(n, src)),
                quoted(text(o, src))),
        ));
    }
}

/// Groovy24EmptyElement: `foo(a,,b)`, `[a, , b]`, `[a: 1,, b: 2]`, reported at each comma
/// that follows another one. Groovy 2.4 drops one empty element, but rejects a second one,
/// or one with a trailing comma (`[1,,2,]`), as Groovy 3 and later reject them all. So when
/// it is the only one, without a trailing comma, the fix removes that comma, with the
/// whitespace before it back to the other comma (only the comma when a comment is between):
/// the call, list or map Groovy 2.4 compiled. Code that compiled nowhere isn't fixed.
pub(super) fn empty_element(src: &str, n: Node, v: &mut Vec<Violation>) {
    let what = match n.kind() {
        "argument_list" => "argument",
        "list_literal" => "list element",
        _ => "map entry",
    };
    let kids: Vec<Node> = n
        .children(&mut n.walk())
        .filter(|k| !k.kind().contains("comment"))
        .collect();
    let extra: Vec<(Node, Node)> = kids
        .windows(2)
        .filter(|w| w[0].kind() == "," && w[1].kind() == ",")
        .map(|w| (w[0], w[1]))
        .collect();
    let trailing = kids.len() >= 2 && kids[kids.len() - 2].kind() == ",";
    let fixable = extra.len() == 1 && !trailing;
    for &(c, k) in &extra {
        let start = if src[c.end_byte()..k.start_byte()].trim().is_empty() {
            c.end_byte()
        } else {
            k.start_byte()
        };
        v.push(Violation {
            fix: fixable.then(|| super::super::Edit {
                range: start..k.end_byte(),
                with: String::new(),
            }),
            ..at(
                k,
                "Groovy24EmptyElement",
                format!("An empty {what}: Groovy 2.4 drops it and Groovy 3 and later reject it; remove the extra comma"),
            )
        });
    }
}

/// UnintendedRegexPattern: `s.split('.')`, `s.replaceAll('|', r)`: a quoted `.` or `|`
/// given where Java reads a regular expression (SpotBugs' RE_POSSIBLE_UNINTENDED_PATTERN).
/// `replaceAll('.', c)` with one character `c` that isn't a separator builds a run as long as
/// the text, on purpose (an underline of `=` under a header, in GradleUtils, or a mask of `X`);
/// one of `_ - / : , ; |` is a dot meant to become a separator (bigtop, kordamp). A `split` on
/// `Pattern.compile(...)` or Guava's `Splitter.on(...)` takes the text, not a pattern.
pub(super) fn regex_pattern(src: &str, n: Node, v: &mut Vec<Violation>) {
    let (Some(method), Some(args)) = (called_method(src, n), call_args(n)) else {
        return;
    };
    let receiver = n
        .child_by_field_name("function")
        .and_then(|f| f.child_by_field_name("object"))
        .map(unparen);
    if receiver.is_some_and(|r| {
        r.kind() == "method_invocation"
            && matches!(
                called_method(src, r),
                Some("compile" | "on" | "onPattern" | "fixedLength")
            )
    }) {
        return;
    }
    let args = named(args);
    if args.len() != 2 && !(method == "split" && args.len() == 1) {
        return;
    }
    let Some(p) = args.first().and_then(|a| plain_quoted(src, *a)) else {
        return;
    };
    let what = match p.as_str() {
        "." => "`.` matches any character",
        "|" => "`|` matches the empty string",
        _ => return,
    };
    if method != "split" {
        match args.get(1).and_then(|r| plain_quoted(src, *r)) {
            Some(r)
                if !(p == "."
                    && r.chars().count() == 1
                    && !matches!(r.as_str(), "_" | "-" | "/" | ":" | "," | ";" | "|" | ".")) => {}
            _ => return,
        }
    }
    let plain = if method == "split" {
        "tokenize"
    } else {
        "replace"
    };
    v.push(at(
        n,
        "UnintendedRegexPattern",
        format!("{method} reads '{p}' as a regular expression, where {what}; escape it ('\\\\{p}') or use {plain}, which takes plain text", p = quoted(&p)),
    ));
}

/// The conversions in a `String.format` pattern, not counting `%%` and `%n`; `None` when one
/// names its argument (`%1$s`, `%<s`), which this count can't follow.
pub(super) fn format_conversions(p: &str) -> Option<usize> {
    let b = p.as_bytes();
    let (mut i, mut count) = (0, 0);
    while i < b.len() {
        if b[i] != b'%' {
            i += 1;
            continue;
        }
        i += 1;
        let start = i;
        while i < b.len() && (b[i].is_ascii_digit() || b"-#+ 0,(.<$".contains(&b[i])) {
            i += 1;
        }
        let spec = &p[start..i];
        if spec.contains('$') || spec.contains('<') {
            return None;
        }
        let &c = b.get(i)?;
        i += 1;
        if c == b't' || c == b'T' {
            i += 1; // date conversions take a second letter
        }
        if c != b'%' && c != b'n' {
            count += 1;
        }
    }
    Some(count)
}

/// StringFormatArguments: `String.format('%s and %s', a)`, a pattern whose conversions and
/// arguments don't match. Too few throws MissingFormatArgumentException; too many are
/// ignored. Left alone: one argument for several conversions (it may be an array), a spread
/// argument, and patterns that number their arguments.
pub(super) fn string_format(src: &str, n: Node, v: &mut Vec<Violation>) {
    let on_string = n
        .child_by_field_name("function")
        .and_then(|f| f.child_by_field_name("object"))
        .is_some_and(|o| matches!(text(o, src), "String" | "java.lang.String"));
    let Some(args) = call_args(n).filter(|_| on_string) else {
        return;
    };
    let mut list = named(args);
    // `String.format(Locale.ROOT, pattern, ...)`
    if list.first().is_some_and(|a| {
        let t = text(*a, src);
        a.kind() != "string_literal" && (t.contains("Locale") || t.eq_ignore_ascii_case("locale"))
    }) {
        list.remove(0);
    }
    let Some((&pattern, rest)) = list.split_first() else {
        return;
    };
    if pattern.kind() != "string_literal" || has_interpolation(pattern) {
        return;
    }
    let t = text(pattern, src);
    let q = if t.starts_with("'''") || t.starts_with("\"\"\"") {
        3
    } else {
        1
    };
    if t.len() < 2 * q || t.starts_with('/') || t.starts_with('$') {
        return;
    }
    let Some(want) = format_conversions(&t[q..t.len() - q]) else {
        return;
    };
    if rest.iter().any(|a| a.kind().contains("spread")) {
        return;
    }
    let got = rest.len();
    if got == want || (got == 1 && want > 1 && !is_literal(rest[0])) {
        return;
    }
    v.push(at(
        n,
        "StringFormatArguments",
        format!(
            "The pattern has {want} conversion{} but {got} argument{} follow{}; {}",
            if want == 1 { "" } else { "s" },
            if got == 1 { "" } else { "s" },
            if got == 1 { "s" } else { "" },
            if got < want {
                "String.format throws MissingFormatArgumentException"
            } else {
                "the extra arguments are never printed"
            }
        ),
    ));
}

/// Methods that run their closure argument before they return, so a change made in it
/// happens during an enclosing walk; any other closure may run later, or never.
pub(super) const RUNS_CLOSURE_NOW: &[&str] = &[
    "each",
    "eachWithIndex",
    "forEach",
    "collect",
    "collectMany",
    "collectEntries",
    "find",
    "findAll",
    "findResult",
    "findResults",
    "findIndexOf",
    "any",
    "every",
    "with",
    "tap",
    "times",
    "upto",
    "downto",
    "step",
    "inject",
    "sum",
    "count",
    "groupBy",
    "countBy",
    "sort",
    "toSorted",
    "eachLine",
    "split",
    "withCloseable",
];

/// The names a line of the file declares with `Concurrent`, `CopyOnWrite` or `synchronized`:
/// collections that may change while iterated. `None`: any may, in a file about Jenkins' extension
/// lists, which a script often hands to a closure under another name (#473). Built once per file,
/// on the first change found.
pub(super) fn concurrent_names(src: &str) -> Option<HashSet<&str>> {
    let jenkins = [
        "ExtensionList",
        "DescribableList",
        "AgentProtocol",
        "AbstractFolder",
    ];
    if jenkins.iter().any(|name| src.contains(name)) {
        return None;
    }
    let names = src
        .lines()
        .filter(|l| {
            l.contains("Concurrent") || l.contains("CopyOnWrite") || l.contains("synchronized")
        })
        .flat_map(|l| l.split(|c: char| !c.is_alphanumeric() && c != '_'))
        .filter(|w| !w.is_empty())
        .collect();
    Some(names)
}

/// Properties of Jenkins' folders, jobs and nodes that are a `DescribableList`, which copies
/// itself on a change. The `properties` of any other object are a new Map at each call.
const JENKINS_LISTS: &[&str] = &[
    "properties",
    "healthMetrics",
    "buildersList",
    "publishersList",
    "buildWrappersList",
    "nodeProperties",
    "globalNodeProperties",
];

/// Whether the call `d` of `remove` has an argument.
fn removes_something(d: Node) -> bool {
    d.child_by_field_name("closure").is_some()
        || call_args(d).is_some_and(|a| first_named(a).is_some())
}

/// The name of what the loop `n` is at, if that is the only argument of the call `h`.
fn removed_step<'a>(src: &'a str, n: Node, h: Node) -> Option<&'a str> {
    let arg = text(call_args(h).and_then(only_named)?, src);
    let step = if n.kind() == "for_in_statement" {
        text(n.child_by_field_name("variable")?, src)
    } else {
        let closure = n
            .child_by_field_name("closure")
            .or_else(|| call_args(n).and_then(first_named))?;
        let mut c = closure.walk();
        let params = closure
            .named_children(&mut c)
            .find(|k| k.kind() == "closure_parameters");
        match params {
            None => "it",
            Some(p) => text(only_named(p)?.child_by_field_name("name")?, src),
        }
    };
    (arg == step).then_some(arg)
}

/// ModifiedWhileIterating: `for (x in xs) { xs.remove(x) }` or `xs.each { xs.add(it) }`,
/// which changes a collection while an iterator walks it: the next step throws
/// ConcurrentModificationException. The walk goes into closures only of methods that run
/// them at once (`RUNS_CLOSURE_NOW`), and leaves a nested walk over the same collection to
/// report itself. Not when a later statement of a block holding the change ends the walk
/// first: `throw`, or in a for-in `return`, or a `break` of this loop.
// ponytail: each loop walks its own body, so loops nested d deep cost d times the body;
// real code nests a handful deep. Walk once with a stack of open loops if that ever matters.
pub(super) fn modified_while_iterating<'a>(
    src: &'a str,
    n: Node,
    concurrent: &mut Option<Option<HashSet<&'a str>>>,
    v: &mut Vec<Violation>,
) {
    let for_in = n.kind() == "for_in_statement";
    let (target, body) = if for_in {
        (
            n.child_by_field_name("value"),
            n.child_by_field_name("body"),
        )
    } else {
        if !matches!(
            called_method(src, n),
            Some("each" | "eachWithIndex" | "forEach")
        ) {
            return;
        }
        (
            n.child_by_field_name("function")
                .and_then(|f| f.child_by_field_name("object")),
            n.child_by_field_name("closure").or_else(|| {
                call_args(n)
                    .and_then(only_named)
                    .filter(|c| c.kind() == "closure")
            }),
        )
    };
    let (Some(target), Some(body)) = (target.map(unparen), body) else {
        return;
    };
    if !plain_subject(target) {
        return;
    }
    let name = text(target, src);
    let receiver = |d: Node| {
        d.child_by_field_name("function")
            .and_then(|f| f.child_by_field_name("object"))
            .map(|o| text(unparen(o), src))
    };
    struct Seen<'t> {
        node: Node<'t>,
        // the statement of a block or closure body holding the node, in `stmts`
        stmt: Option<usize>,
        closure_ok: bool,
        in_loop: bool,
        in_closure: bool,
    }
    // statements of the body's blocks, each with the one its block is in: `parent()` is slow
    // in deep code
    let mut stmts: Vec<(Node, Option<usize>)> = Vec::new();
    let mut stack = vec![Seen {
        node: body,
        stmt: None,
        closure_ok: true,
        in_loop: false,
        in_closure: false,
    }];
    let mut hit = None;
    while let Some(s) = stack.pop() {
        let d = s.node;
        let kind = d.kind();
        // `List xs = f()` has the name itself, without a declarator
        let declares = matches!(
            kind,
            "variable_declarator" | "closure_parameter" | "local_variable_declaration"
        ) && d
            .children_by_field_name("name", &mut d.walk())
            .any(|x| text(x, src) == name);
        if declares || (d != body && kind == "closure" && !s.closure_ok) {
            // a variable of the same name shadows the collection; a closure that may run
            // later changes nothing during this walk
            if kind != "closure" {
                return;
            }
            continue;
        }
        let nested_walk = d != body
            && ((kind == "for_in_statement"
                && d.child_by_field_name("value")
                    .is_some_and(|x| text(unparen(x), src) == name))
                || (kind == "method_invocation"
                    && matches!(
                        called_method(src, d),
                        Some("each" | "eachWithIndex" | "forEach")
                    )
                    && receiver(d) == Some(name)));
        if nested_walk {
            continue;
        }
        let change = match kind {
            "method_invocation" => called_method(src, d)
                .filter(|m| {
                    matches!(
                        *m,
                        "remove"
                            | "add"
                            | "addAll"
                            | "removeAll"
                            | "clear"
                            | "retainAll"
                            | "removeIf"
                    )
                })
                .filter(|_| receiver(d) == Some(name))
                // `it.remove()` is an Iterator's, which may be called during the walk
                .filter(|m| *m != "remove" || removes_something(d)),
            "binary_expression"
                if operator(d) == "<<"
                    && d.child_by_field_name("left")
                        .is_some_and(|l| text(unparen(l), src) == name) =>
            {
                Some("<<")
            }
            _ => None,
        };
        if let Some(m) = change {
            hit.get_or_insert((d, m, s.stmt, s.in_loop, s.in_closure));
            continue;
        }
        let runs_now = kind == "method_invocation"
            && called_method(src, d).is_some_and(|m| RUNS_CLOSURE_NOW.contains(&m));
        let in_loop = s.in_loop
            || (d != body
                && matches!(
                    kind,
                    "for_statement" | "for_in_statement" | "while_statement" | "do_while_statement"
                ));
        let in_closure = s.in_closure || (d != body && kind == "closure");
        let mut c = d.walk();
        let kids: Vec<Node> = d.named_children(&mut c).collect();
        for k in kids.into_iter().rev() {
            let stmt = if matches!(kind, "block" | "closure") {
                stmts.push((k, s.stmt));
                Some(stmts.len() - 1)
            } else {
                s.stmt
            };
            stack.push(Seen {
                node: k,
                stmt,
                closure_ok: (runs_now || (kind == "argument_list" && s.closure_ok))
                    && k.kind() != "block",
                in_loop,
                in_closure,
            });
        }
    }
    let Some((h, method, stmt, in_loop, in_closure)) = hit else {
        return;
    };
    let last = name.rsplit('.').next().unwrap_or(name);
    if (last != name && JENKINS_LISTS.contains(&last))
        || concurrent
            .get_or_insert_with(|| concurrent_names(src))
            .as_ref()
            .is_none_or(|names| names.contains(last))
    {
        return;
    }
    // does a block holding the change end the walk before its next step?
    let ends = |k: &str| match k {
        "throw_statement" => true,
        "return_statement" => for_in && !in_closure,
        "break_statement" => for_in && !in_closure && !in_loop,
        _ => false,
    };
    let mut holder = stmt.map(|i| stmts[i]);
    'blocks: while let Some((first, outer)) = holder {
        let mut next = Some(first);
        while let Some(st) = next {
            if ends(st.kind()) {
                return;
            }
            // skips what follows the block, as `continue` does
            if matches!(
                st.kind(),
                "return_statement" | "break_statement" | "continue_statement"
            ) {
                break 'blocks;
            }
            next = st.next_named_sibling();
        }
        holder = outer.map(|i| stmts[i]);
    }
    let removal = matches!(
        method,
        "remove" | "removeAll" | "removeIf" | "retainAll" | "clear"
    );
    // the loop over a Map gives its entries, and `remove` takes a key
    let entry = removed_step(src, n, h).filter(|_| method == "remove");
    let entry = entry.map_or_else(String::new, |x| {
        format!(
            " (if `{name}` is a Map, `{x}` is an entry and not a key, and nothing is removed)",
            name = quoted(name),
            x = quoted(x)
        )
    });
    v.push(at(
        h,
        "ModifiedWhileIterating",
        format!(
            "`{name}` is changed while it is being iterated, so the next step throws ConcurrentModificationException{entry}; {}",
            if removal {
                "use removeIf, or collect what to remove and remove it after the loop"
            } else {
                "collect the changes and apply them after the loop"
            }, name = quoted(name)),
    ));
}
