//! Rules on strings, lists, sets and maps.

use super::super::ast::{
    call_args, called_method, is_comment, is_path, operator, plain_quoted, unparen,
};
use super::super::{Violation, at, has_interpolation, is_literal};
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
pub(super) fn string_left_shift(src: &str, n: Node, v: &mut Vec<Violation>) {
    let Some(stmt) = n.parent().filter(|p| p.kind() == "expression_statement") else {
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
    if left.kind() != "identifier" || value_used(src, stmt) {
        return;
    }
    let name = text(left, src);
    let Some(scope) = string_local(src, stmt, name) else {
        return;
    };
    let mut reassigned = false;
    crate::preorder(scope, |x| {
        reassigned |= x.kind() == "assignment_expression"
            && x.child_by_field_name("left")
                .is_some_and(|l| l.kind() == "identifier" && text(l, src) == name)
            && !(x
                .child_by_field_name("operator")
                .is_some_and(|o| o.kind() == "=")
                && x.child_by_field_name("right")
                    .is_some_and(|r| r.kind() == "string_literal" && !has_interpolation(r)));
        !reassigned
    });
    if !reassigned {
        v.push(at(
            stmt,
            "StringLeftShiftDiscarded",
            format!("`{name}` is a String: `<<` returns a new StringBuffer and leaves `{name}` unchanged, so the statement has no effect. To collect into `{name}`, make it a StringBuilder or write `{name} += ...`, and check what the code reading `{name}` expects"),
        ));
    }
}

/// Whether a statement's value can be used: it is, or ends, what a closure (but one passed to
/// `.each { }` and the like), a non-void method or a script returns, or the statement isn't in
/// a plain block or branch.
pub(super) fn value_used(src: &str, stmt: Node) -> bool {
    let mut n = stmt;
    while let Some(p) = n.parent() {
        match p.kind() {
            "block" | "closure" | "source_file" => {
                // a script's methods and classes aren't statements: the last statement before
                // them is the script's result (#230)
                let mut next = n.next_named_sibling();
                while next.is_some_and(|x| {
                    is_comment(x)
                        || p.kind() == "source_file"
                            && x.kind().ends_with("_declaration")
                            && !matches!(
                                x.kind(),
                                "local_variable_declaration" | "multi_assignment_declaration"
                            )
                }) {
                    next = next.and_then(|x| x.next_named_sibling());
                }
                if next.is_some() {
                    return false;
                }
                match p.kind() {
                    "closure" => return !super::super::spock::discarded(p, src),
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

/// The block declaring `name` as a String local, seen from `at`: the nearest declaration
/// before it, walking out through blocks and closures (whose parameters shadow it).
pub(super) fn string_local<'a>(src: &str, at: Node<'a>, name: &str) -> Option<Node<'a>> {
    let named = |x: Option<Node>| x.is_some_and(|x| text(x, src) == name);
    let mut n = at;
    while let Some(p) = n.parent() {
        match p.kind() {
            "method_declaration"
            | "constructor_declaration"
            | "lambda_expression"
            | "class_body" => return None,
            "closure" => {
                let mut shadowed = false;
                if let Some(ps) = p
                    .named_child(0)
                    .filter(|c| c.kind() == "closure_parameters")
                {
                    crate::preorder(ps, |x| {
                        shadowed |= x.kind() == "identifier" && text(x, src) == name;
                        !shadowed
                    });
                }
                if shadowed {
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
        let mut s = n.prev_named_sibling();
        while let Some(d) = s {
            match d.kind() {
                "local_variable_declaration" => {
                    let ty = d.child_by_field_name("type").map(|t| text(t, src));
                    let mut c = d.walk();
                    let decls: Vec<Node> = if d.child_by_field_name("name").is_some() {
                        vec![d]
                    } else {
                        d.named_children(&mut c)
                            .filter(|x| x.kind() == "variable_declarator")
                            .collect()
                    };
                    if let Some(x) = decls.iter().find(|x| named(x.child_by_field_name("name"))) {
                        let literal = x
                            .child_by_field_name("value")
                            .is_some_and(|v| v.kind() == "string_literal" && !has_interpolation(v));
                        return (ty == Some("String") || ty.is_none() && literal).then_some(p);
                    }
                }
                "multi_assignment_declaration" => {
                    let mut c = d.walk();
                    if d.named_children(&mut c)
                        .any(|x| named(x.child_by_field_name("name")))
                    {
                        return None;
                    }
                }
                _ => {}
            }
            s = d.prev_named_sibling();
        }
        n = p;
    }
    None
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
                    text(e, src)
                ),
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
        && a.named_child_count() == 1
        && a.named_child(0)
            .is_some_and(|x| text(x, src) == text(o, src))
    {
        v.push(at(
            n,
            "RemoveAllOnSelf",
            format!(
                "`{}` empties the collection less clearly than `{}.clear()`, and can throw ConcurrentModificationException; use clear()",
                text(n, src),
                text(o, src)
            ),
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
    let count = args.named_child_count();
    if count != 2 && !(method == "split" && count == 1) {
        return;
    }
    let Some(p) = args.named_child(0).and_then(|a| plain_quoted(src, a)) else {
        return;
    };
    let what = match p.as_str() {
        "." => "`.` matches any character",
        "|" => "`|` matches the empty string",
        _ => return,
    };
    if method != "split" {
        match args.named_child(1).and_then(|r| plain_quoted(src, r)) {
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
        format!("{method} reads '{p}' as a regular expression, where {what}; escape it ('\\\\{p}') or use {plain}, which takes plain text"),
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
    let mut c = args.walk();
    let mut list: Vec<Node> = args.named_children(&mut c).collect();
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
/// collections that may change while iterated. Built once per file, on the first change found.
pub(super) fn concurrent_names(src: &str) -> HashSet<&str> {
    src.lines()
        .filter(|l| {
            l.contains("Concurrent") || l.contains("CopyOnWrite") || l.contains("synchronized")
        })
        .flat_map(|l| l.split(|c: char| !c.is_alphanumeric() && c != '_'))
        .filter(|w| !w.is_empty())
        .collect()
}

/// ModifiedWhileIterating: `for (x in xs) { xs.remove(x) }` or `xs.each { xs.add(it) }`,
/// which changes a collection while an iterator walks it: the next step throws
/// ConcurrentModificationException. The walk goes into closures only of methods that run
/// them at once (`RUNS_CLOSURE_NOW`), and leaves a nested walk over the same collection to
/// report itself. Not when a later statement of the block holding the change ends the walk
/// first: `throw`, or in a for-in `return`, or a `break` of this loop.
// ponytail: each loop walks its own body, so loops nested d deep cost d times the body;
// real code nests a handful deep. Walk once with a stack of open loops if that ever matters.
pub(super) fn modified_while_iterating<'a>(
    src: &'a str,
    n: Node,
    concurrent: &mut Option<HashSet<&'a str>>,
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
                    .filter(|a| a.named_child_count() == 1)
                    .and_then(|a| a.named_child(0))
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
        // the statement of a block or closure body holding the node
        stmt: Option<Node<'t>>,
        closure_ok: bool,
        in_loop: bool,
        in_closure: bool,
    }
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
        if (matches!(kind, "variable_declarator" | "closure_parameter")
            && d.child_by_field_name("name")
                .is_some_and(|x| text(x, src) == name))
            || (d != body && kind == "closure" && !s.closure_ok)
        {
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
                .filter(|_| receiver(d) == Some(name)),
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
            stack.push(Seen {
                node: k,
                stmt: if matches!(kind, "block" | "closure") {
                    Some(k)
                } else {
                    s.stmt
                },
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
    if concurrent
        .get_or_insert_with(|| concurrent_names(src))
        .contains(name.rsplit('.').next().unwrap_or(name))
    {
        return;
    }
    // does the block holding the change end the walk before its next step?
    let ends = |k: &str| match k {
        "throw_statement" => true,
        "return_statement" => for_in && !in_closure,
        "break_statement" => for_in && !in_closure && !in_loop,
        _ => false,
    };
    let mut next = stmt;
    while let Some(st) = next {
        if ends(st.kind()) {
            return;
        }
        next = st.next_named_sibling();
    }
    let removal = matches!(
        method,
        "remove" | "removeAll" | "removeIf" | "retainAll" | "clear"
    );
    v.push(at(
        h,
        "ModifiedWhileIterating",
        format!(
            "`{name}` is changed while it is being iterated, so the next step throws ConcurrentModificationException; {}",
            if removal {
                "use removeIf, or collect what to remove and remove it after the loop"
            } else {
                "collect the changes and apply them after the loop"
            }
        ),
    ));
}
