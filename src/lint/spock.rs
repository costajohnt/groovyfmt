//! Spock feature methods: block order, empty `then:` / `expect:` blocks, data table rows,
//! conditions Spock never asserts.
//!
//! The legal block sequences are Spock's own (`BlockParseInfo.getSuccessors` in
//! spock-core's compiler, and https://spockframework.org/spock/docs/2.4/spock_primer.html#_blocks);
//! Spock rejects anything else when the spec compiles. Data table rows are split the way
//! `WhereBlockRewriter.splitRow` does it: on every `|` and `||`, through parentheses, since
//! Groovy's AST has none.

use super::ast::{Lazy, first_named, named, unparen};
use super::{Rule, Violation, at, has_interpolation, quoted};
use crate::text;
use std::borrow::Cow;
use tree_sitter::Node;

pub(super) const RULES: &[Rule] = &[
    // Spock specifications (src/lint/spock.rs)
    Rule {
        name: "SpockBlockOrder",
        default: true,
        description: "feature method blocks in an order Spock rejects, or a label Spock doesn't know",
        why: "Spock refuses to compile feature blocks out of order (`then:` without a `when:` before it), so the spec fails to build.",
        bad: "class MathSpec extends Specification {\n    def 'adds'() {\n        then:\n        1 + 1 == 2\n    }\n}",
        good: "class MathSpec extends Specification {\n    def 'adds'() {\n        expect:\n        1 + 1 == 2\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "SpockEmptyBlock",
        default: false,
        description: "an empty then: or expect: block (off by default: Spock allows it, and its own tests use empty blocks on purpose)",
        why: "A `then:` or `expect:` block with only a description checks nothing, so the feature passes whatever happens.",
        bad: "class MathSpec extends Specification {\n    def 'runs'() {\n        when:\n        run()\n        then: 'it does not throw'\n    }\n}",
        good: "class MathSpec extends Specification {\n    def 'runs'() {\n        when:\n        run()\n        then: 'it does not throw'\n        noExceptionThrown()\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "SpockNestedBlock",
        default: true,
        description: "a feature method whose only block labels are inside a loop, an if, a try or a closure, so Spock never runs it",
        why: "Spock takes a method for a feature only when a block label is at the top level of its body. With `expect:` inside a loop it isn't one, and Spock skips it without a word, so the test passes whatever the code does. Put the label before the loop, and check with `every { }` or `verifyEach`. Checked against Spock 2.4.",
        bad: "class CodeSpec extends Specification {\n    def 'has only digits'() {\n        for (c in code) {\n            expect:\n            c.isDigit()\n        }\n    }\n}",
        good: "class CodeSpec extends Specification {\n    def 'has only digits'() {\n        expect:\n        code.every { it.isDigit() }\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "SpockDataTableColumns",
        default: true,
        description: "a data table row with a different number of columns than the row above",
        why: "A data table row with a missing or extra cell is a compile error, or shifts the values into the wrong variables.",
        bad: "class MathSpec extends Specification {\n    def 'max'() {\n        expect:\n        Math.max(a, b) == c\n        where:\n        a | b | c\n        1 | 2\n    }\n}",
        good: "class MathSpec extends Specification {\n    def 'max'() {\n        expect:\n        Math.max(a, b) == c\n        where:\n        a | b | c\n        1 | 2 | 2\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "SpockUnassertedCondition",
        default: true,
        description: "a comparison, a predicate call (xs.contains(x), s.startsWith(p), c.isDigit(), ...) or a property read (x.done, xs[0].valid) in a then: or expect: block nested in an if, loop, switch, try or a .each { } (eachWithIndex, reverseEach, forEach, times) closure, which Spock never asserts",
        why: "Spock turns only the top-level expression statements of a then: or expect: block into conditions. A comparison, a predicate call such as `xs.contains(x)` or `!m.isEmpty()`, or a property read such as `xs[0].valid`, inside `if`/`else`, a loop, a `switch` case, `try` or a closure passed to `each` is evaluated and thrown away, so the check can never fail. Write `assert` in front of it, or check a collection with `verifyEach` or `verifyAll { }` (Spock asserts conditions nested in `with { }`, `verifyAll { }`, `verifyEach` and `@Verify` helpers, so those aren't reported). Checked against Spock 2.4.",
        bad: "class ResultSpec extends Specification {\n    def 'parses'() {\n        when:\n        def r = parse(input)\n\n        then:\n        if (valid) {\n            r.value == 42\n        }\n        r.items.each { it.size() > 0 }\n    }\n}",
        good: "class ResultSpec extends Specification {\n    def 'parses'() {\n        when:\n        def r = parse(input)\n\n        then:\n        if (valid) {\n            assert r.value == 42\n        }\n        r.items.every { it.size() > 0 }\n    }\n}",
        fixable: false,
    },
];

#[derive(Clone, Copy, PartialEq, Debug)]
enum B {
    Anonymous,
    Setup,
    Expect,
    When,
    Then,
    Cleanup,
    Where,
    Filter,
    And,
    Combined,
    End,
}

fn block(label: &str) -> Option<B> {
    Some(match label {
        "setup" | "given" => B::Setup,
        "expect" => B::Expect,
        "when" => B::When,
        "then" => B::Then,
        "cleanup" => B::Cleanup,
        "where" => B::Where,
        "filter" => B::Filter,
        "and" => B::And,
        "combined" => B::Combined,
        _ => return None,
    })
}

fn successors(b: B) -> &'static [B] {
    use B::*;
    match b {
        Anonymous => &[Setup, Expect, When, Cleanup, Where, End],
        Setup => &[And, Expect, When, Cleanup, Where, End],
        Expect => &[And, When, Cleanup, Where, End],
        When => &[And, Then],
        Then => &[And, Expect, When, Then, Cleanup, Where, End],
        Cleanup => &[And, Where, End],
        Where | Combined => &[And, Combined, Filter, End],
        Filter => &[And, End],
        And | End => &[],
    }
}

fn name(b: B) -> &'static str {
    use B::*;
    match b {
        Anonymous => "the start of the method",
        Setup => "given:",
        Expect => "expect:",
        When => "when:",
        Then => "then:",
        Cleanup => "cleanup:",
        Where => "where:",
        Filter => "filter:",
        And => "and:",
        Combined => "combined:",
        End => "the end of the method",
    }
}

/// The simple name of `class`'s superclass: `Base` for `extends com.x.Base<T>`.
pub(super) fn superclass<'a>(class: Node, src: &'a str) -> Option<&'a str> {
    let t = class
        .children(&mut class.walk())
        .find(|c| c.kind() == "superclass")
        .and_then(first_named)?;
    let name = text(t, src).split('<').next()?.rsplit('.').next()?.trim();
    (!name.is_empty()).then_some(name)
}

/// Classes by simple name, with each declaration's superclass (see `superclass`).
pub(super) type Classes = std::collections::HashMap<Box<str>, Vec<Option<Box<str>>>>;

/// Adds the classes declared under `root` to `classes`.
pub(super) fn classes(root: Node, src: &str, classes: &mut Classes) {
    crate::preorder(root, |n| {
        if n.kind() == "class_declaration"
            && let Some(name) = n.child_by_field_name("name")
        {
            let sup = superclass(n, src).map(Box::from);
            classes.entry(text(name, src).into()).or_default().push(sup);
        }
        true
    });
}

/// Each declaration's superclass of the classes of a name (as in `Classes`), if there are any.
pub(super) type Decls<'a> = &'a dyn Fn(&str) -> Option<Cow<'a, [Option<Box<str>>]>>;

/// Whether the class `name` is a spec: named like one, or every declaration of it in
/// `decls` extends one (`Some(true)`) or ends at a class extending nothing (`Some(false)`).
/// A name `decls` doesn't have is asked of `outside`; declarations that disagree, a
/// cycle, or a chain over 32 classes long, are `None`.
pub(super) fn spec(
    decls: Decls,
    name: &str,
    outside: &dyn Fn(&str) -> Option<bool>,
) -> Option<bool> {
    // each name's verdict, worked out once: many declarations of one name at each level
    // would otherwise be walked once per path to them, exponentially. `None` while it is
    // being worked out, so a cycle is unknown.
    type Memo = std::collections::HashMap<Box<str>, Option<Option<bool>>>;
    fn go(
        decls: Decls,
        name: &str,
        outside: &dyn Fn(&str) -> Option<bool>,
        memo: &mut Memo,
        depth: usize,
    ) -> Option<bool> {
        if spec_named(name) {
            return Some(true);
        }
        if let Some(known) = memo.get(name) {
            return known.flatten();
        }
        let Some(sups) = decls(name) else {
            return outside(name);
        };
        // ponytail: past this depth a chain is unknown, so the recursion can't overflow
        if depth > 32 {
            return None;
        }
        memo.insert(name.into(), None);
        let mut verdicts = sups.iter().map(|sup| match sup {
            None => Some(false),
            Some(s) => go(decls, s, outside, memo, depth + 1),
        });
        let verdict = verdicts
            .next()
            .flatten()
            .filter(|&first| verdicts.all(|v| v == Some(first)));
        memo.insert(name.into(), Some(verdict));
        verdict
    }
    go(decls, name, outside, &mut Memo::new(), 0)
}

/// A name Spock's own bases and a project's base specs end with.
pub(super) fn spec_named(name: &str) -> bool {
    name.ends_with("Spec") || name.ends_with("Specification")
}

/// Feature methods of a spec: every method with a block label, other than the fixture
/// methods, in a class that extends a spec. That is a superclass named like one (`Specification`,
/// `GebSpec`, a project's `BaseSpec`); else one whose chain, through this file's classes
/// (`local`) and then the project's (`base`), reaches a spec; else, when neither can tell
/// (no project, or a base from a library), a file importing from `spock.`. Labels in
/// other classes are plain Groovy: Gradle's JUnit integration tests use `when:` and `then:` as
/// comments.
pub(super) fn class(
    src: &str,
    tree: &Lazy,
    class: Node,
    local: &std::cell::OnceCell<Classes>,
    base: &dyn Fn(&str) -> Option<bool>,
    v: &mut Vec<Violation>,
) {
    let Some(sup) = superclass(class, src) else {
        return;
    };
    let Some(body) = class.child_by_field_name("body") else {
        return;
    };
    let labeled = |m: Node| {
        m.child_by_field_name("body").is_some_and(|b| {
            b.named_children(&mut b.walk())
                .any(|s| s.kind() == "labeled_statement")
        })
    };
    // asked only for a class with labels, so a project is read only when it may matter
    let spec = spec_named(sup)
        || body
            .named_children(&mut body.walk())
            .any(|m| m.kind() == "method_declaration" && labeled(m))
            && {
                let local = local.get_or_init(|| {
                    let mut c = Classes::new();
                    classes(tree.root(), src, &mut c);
                    c
                });
                // a JUnit `@Test` method makes it a JUnit class, whatever the file imports
                let local = |name: &str| local.get(name).map(|d| Cow::Borrowed(&d[..]));
                spec(&local, sup, base).unwrap_or_else(|| {
                    imports_spock(src)
                        && !body.named_children(&mut body.walk()).any(|m| {
                            m.kind() == "method_declaration"
                                && super::ast::annotations(src, m).contains(&"Test")
                        })
                })
            };
    if !spec {
        return;
    }
    for m in body
        .named_children(&mut body.walk())
        .filter(|m| m.kind() == "method_declaration")
    {
        let fixture = m.child_by_field_name("name").is_some_and(|n| {
            // `def "setup"()` is the fixture method too
            matches!(
                text(n, src).trim_matches(['"', '\'']),
                "setup" | "cleanup" | "setupSpec" | "cleanupSpec"
            )
        });
        if let Some(b) = m.child_by_field_name("body").filter(|_| !fixture) {
            feature(src, tree, m, b, v);
        }
    }
}

/// Whether the class `n` with the members `all` is a spec, for the rules on JUnit tests: its
/// superclass is named like one, or a method has a `then:` or `expect:` block and none is marked
/// `@Test`. A class extending a `...TestCase` is JUnit 3's, where such labels are comments.
pub(super) fn is_spec(src: &str, n: Node, all: &[Node]) -> bool {
    let methods = || all.iter().filter(|m| m.kind() == "method_declaration");
    superclass(n, src).is_some_and(|s| {
        spec_named(s)
            || !s.ends_with("TestCase")
                && methods().any(|m| {
                    m.child_by_field_name("body").is_some_and(|b| {
                        b.named_children(&mut b.walk())
                            .any(|s| matches!(label(src, s), Some(B::Then | B::Expect)))
                    })
                })
                && !methods().any(|m| super::ast::annotations(src, *m).contains(&"Test"))
    })
}

/// Whether a `then:` or `expect:` block of the feature method with the body `body` has more in
/// it than its description.
pub(super) fn has_condition(src: &str, body: Node) -> bool {
    let mut checks = false;
    body.named_children(&mut body.walk())
        .filter(|s| !s.kind().contains("comment"))
        .any(|s| {
            if s.kind() != "labeled_statement" {
                return checks;
            }
            match label(src, s) {
                Some(B::And) => {}
                b => checks = matches!(b, Some(B::Then | B::Expect)),
            }
            checks
                && s.child_by_field_name("statement")
                    .is_some_and(|x| !is_description(x))
        })
}

/// The block that the statement `s` starts by its label.
fn label(src: &str, s: Node) -> Option<B> {
    (s.kind() == "labeled_statement").then_some(())?;
    block(text(s.child_by_field_name("label")?, src))
}

/// Whether `src` imports from Spock (`import spock.lang.Unroll`): a test class extending a
/// base no file at hand declares is taken for a spec only then.
fn imports_spock(src: &str) -> bool {
    src.lines().any(|l| {
        let l = l.trim_start();
        let l = l.strip_prefix("import").unwrap_or("");
        let l = l.trim_start();
        let l = l.strip_prefix("static").map_or(l, str::trim_start);
        l.starts_with("spock.")
    })
}

fn feature(src: &str, tree: &Lazy, method: Node, body: Node, v: &mut Vec<Violation>) {
    let stmts: Vec<Node> = body
        .named_children(&mut body.walk())
        .filter(|s| !s.kind().contains("comment"))
        .collect();
    let labels: Vec<(Node, &str)> = stmts
        .iter()
        .filter(|s| s.kind() == "labeled_statement")
        .filter_map(|s| Some((*s, text(s.child_by_field_name("label")?, src))))
        .collect();
    if labels.is_empty() {
        // a helper, which has a plain name, may have such labels as comments
        let quoted = method
            .child_by_field_name("name")
            .is_some_and(|n| text(n, src).starts_with(['"', '\'']));
        if quoted && let Some(s) = nested_labels(src, body, |_| true).first() {
            v.push(at(
                *s,
                "SpockNestedBlock",
                format!("Spock reads block labels only at the top level of a method, so it never runs this one; put `{}:` there", text(s.child_by_field_name("label").unwrap(), src)),
            ));
        }
        return;
    }
    if labels.iter().any(|(s, _)| {
        // `a: b: x` is too unusual to model
        s.child_by_field_name("statement")
            .is_some_and(|x| x.kind() == "labeled_statement")
    }) {
        return;
    }
    if let Some((s, l)) = labels.iter().find(|(_, l)| block(l).is_none()) {
        v.push(at(
            *s,
            "SpockBlockOrder",
            format!("`{l}:` is not a Spock block label, and Spock rejects other labels in a feature method; use given, when, then, expect, cleanup, where, and", l = quoted(l)),
        ));
        return;
    }
    // walk the blocks: `last` is the current real block, `content` counts its statements
    let (mut last, mut last_label, mut content) = (B::Anonymous, None, 0usize);
    let mut table = Table::default();
    for &s in &stmts {
        let mut stmt = s;
        if s.kind() == "labeled_statement" {
            let l = text(s.child_by_field_name("label").unwrap(), src);
            let b = block(l).unwrap();
            if !successors(last).contains(&b) {
                v.push(at(s, "SpockBlockOrder", order_message(l, last)));
                return;
            }
            if b != B::And && b != B::Combined {
                empty_check(last, last_label, content, v);
                (last, last_label, content) = (b, Some(s), 0);
            }
            if b == B::Combined || b == B::Where {
                table = Table::default();
            }
            match s.child_by_field_name("statement") {
                // a plain string after a label is its description
                Some(x) if is_description(x) => continue,
                Some(x) => stmt = x,
                None => continue,
            }
        }
        content += 1;
        if matches!(last, B::Where) {
            table.row(src, stmt, v);
        }
        if matches!(last, B::Then | B::Expect) {
            unasserted(src, tree, stmt, None, v);
        } else {
            nested_checks(src, tree, stmt, v);
        }
    }
    if !successors(last).contains(&B::End) {
        v.push(at(
            last_label.unwrap_or(body),
            "SpockBlockOrder",
            order_message("", last),
        ));
        return;
    }
    empty_check(last, last_label, content, v);
}

/// The statements in `n`, at any depth, with the label of a Spock block. `closure` says which
/// closures to look in; classes never are.
fn nested_labels<'t>(src: &str, n: Node<'t>, closure: impl Fn(Node) -> bool) -> Vec<Node<'t>> {
    let mut found = Vec::new();
    // on a stack of its own: nested code can be deeper than the thread's
    let mut todo = vec![n];
    while let Some(n) = todo.pop() {
        if n.kind() == "class_body" || n.kind() == "closure" && !closure(n) {
            continue;
        }
        if label(src, n).is_some() {
            found.push(n);
        }
        let from = todo.len();
        todo.extend(n.named_children(&mut n.walk()));
        todo[from..].reverse();
    }
    found
}

/// SpockUnassertedCondition below a `then:` or `expect:` that is nested in the statement `stmt`
/// of another block, where Spock doesn't see the label.
fn nested_checks<'a>(src: &'a str, tree: &Lazy, stmt: Node<'a>, v: &mut Vec<Violation>) {
    for l in nested_labels(src, stmt, |c| discarded(tree, c, src)) {
        if !matches!(label(src, l), Some(B::Then | B::Expect)) {
            continue;
        }
        let mut next = Some(l);
        while let Some(s) = next {
            if s != l && !matches!(label(src, s), None | Some(B::And)) {
                break;
            }
            unasserted(src, tree, s, Some("nested code"), v);
            next = s.next_named_sibling();
        }
    }
}

fn order_message(label: &str, last: B) -> String {
    let allowed: Vec<&str> = successors(last).iter().map(|b| name(*b)).collect();
    if label.is_empty() {
        format!(
            "The method ends after {}; Spock expects {} next",
            name(last),
            allowed.join(", ")
        )
    } else {
        format!(
            "`{label}:` can't follow {}; Spock allows {} there",
            name(last),
            allowed.join(", ")
        )
    }
}

fn is_description(x: Node) -> bool {
    x.kind() == "expression_statement"
        && x.named_child_count() == 1
        && x.named_child(0)
            .is_some_and(|e| e.kind() == "string_literal" && !has_interpolation(e))
}

fn empty_check(b: B, label: Option<Node>, content: usize, v: &mut Vec<Violation>) {
    if content == 0
        && matches!(b, B::Then | B::Expect)
        && let Some(l) = label
    {
        v.push(at(
            l,
            "SpockEmptyBlock",
            format!(
                "This {} block is empty, so the feature checks nothing here; add a condition or remove the block",
                name(b)
            ),
        ));
    }
}

/// Closures whose result their method throws away, so a condition in them checks nothing.
/// Others are left alone: `every { }` and `find { }` return their closure's value, which
/// Spock asserts at the top level, and Spock reads `with { }`, `verifyAll { }`, `verifyEach`,
/// `interaction { }` and argument constraints as conditions of their own.
const DISCARDING: &[&str] = &["each", "eachWithIndex", "reverseEach", "forEach", "times"];

/// The name of the method a closure is passed to, and whether it is called on a receiver.
fn closure_call<'t, 'a>(
    tree: &Lazy<'t>,
    n: Node,
    src: &'a str,
) -> (Option<Node<'t>>, Option<&'a str>) {
    let around = tree.parent(n);
    let call = around
        .filter(|p| p.kind() == "argument_list")
        .map_or(around, |a| tree.parent(a))
        .filter(|c| c.kind() == "method_invocation");
    let f = call.and_then(|c| c.child_by_field_name("function"));
    let field = f.and_then(|f| f.child_by_field_name("field"));
    (field, field.or(f).map(|f| text(f, src)))
}

/// Whether the closure `n` goes to a method in DISCARDING, which drops its value.
pub(super) fn discarded(tree: &Lazy, n: Node, src: &str) -> bool {
    closure_call(tree, n, src)
        .1
        .is_some_and(|m| DISCARDING.contains(&m))
}

/// SpockUnassertedCondition: in a then: or expect: block Spock asserts only top-level
/// expression statements. A comparison nested in `if`, a loop, `switch`, `try` or a
/// `.each { }` closure is evaluated and dropped (checked with Spock 2.4).
/// `inside` is what is around `stmt` when that isn't at the top level.
fn unasserted<'a>(
    src: &'a str,
    tree: &Lazy,
    stmt: Node<'a>,
    inside: Option<&'a str>,
    v: &mut Vec<Violation>,
) {
    // on a stack of its own: nested code can be deeper than the thread's
    let mut todo = vec![(stmt, inside, false)];
    while let Some((n, inside, with)) = todo.pop() {
        let Some((inside, with)) = unasserted_at(src, tree, n, inside, with, v) else {
            continue;
        };
        let from = todo.len();
        let mut c = n.walk();
        todo.extend(n.named_children(&mut c).map(|k| (k, inside, with)));
        todo[from..].reverse();
    }
}

/// `unasserted` at `n` itself, and what `inside` and `with` are for the nodes in it, None if
/// they aren't looked at. `inside` names the construct around `n` once it is no longer at the top level (for a closure, its
/// method's name). `with` is set in a `with { }` or `verifyAll { }` closure Spock asserts:
/// there it asserts what an `if` or a loop holds too, but not what a `.each { }` closure
/// holds (`x.with { xs.each { it == 2 } }`). In a closure that drops its conditions, Groovy's
/// `it.with { }` drops them too, unlike Spock's own `with(it) { }` (all checked with Spock 2.4).
fn unasserted_at<'a>(
    src: &'a str,
    tree: &Lazy,
    n: Node<'a>,
    inside: Option<&'a str>,
    with: bool,
    v: &mut Vec<Violation>,
) -> Option<(Option<&'a str>, bool)> {
    let (inside, with) = match n.kind() {
        "if_statement" if !with => (Some("an if"), false),
        "for_statement" | "for_in_statement" | "while_statement" | "do_while_statement"
            if !with =>
        {
            (Some("a loop"), false)
        }
        "switch_case" | "switch_default" if !with => (Some("a switch"), false),
        "try_statement" if !with => (Some("a try"), false),
        "synchronized_statement" if !with => (Some("a synchronized block"), false),
        // anything a closure's method may run, or not, as it likes; and classes and lambdas
        "closure" => {
            let (field, m) = closure_call(tree, n, src);
            match m {
                Some(m) if DISCARDING.contains(&m) => (Some(m), false),
                // `x.with { }`, Groovy's, in a closure that drops its conditions
                Some("with") if inside.is_some() && field.is_some() => (inside, false),
                Some("with" | "verifyAll") if inside.is_none() => (None, true),
                _ => return None,
            }
        }
        "lambda_expression" | "class_body" | "switch_arrow_case" => return None,
        _ => (inside, with),
    };
    if let Some(ctx) = inside
        && (n.kind() == "expression_statement"
            && n.named_child(0)
                .is_some_and(|e| is_condition(e, src, || reads_check(tree, n, src)))
            || n.kind() == "command_chain" && is_predicate(n, src, named_predicate))
    {
        let ctx = if DISCARDING.contains(&ctx) {
            format!("a .{ctx} {{ }} closure")
        } else {
            ctx.to_string()
        };
        v.push(at(
            n,
            "SpockUnassertedCondition",
            format!("This condition is inside {ctx} in a Spock then: or expect: block, so Spock never asserts it; add `assert`, or check it with verifyAll {{ }} or verifyEach"),
        ));
        return None;
    }
    Some((inside, with))
}

/// A comparison, an instanceof or `in` test, a predicate call (`xs.contains(x)`, see
/// PREDICATES), or `!`, `&&` or `||` over them: an expression
/// statement made only of checks, with nothing it could be run for (`x != null && x.close()`
/// is not one).
fn is_condition(e: Node, src: &str, reads: impl Fn() -> bool) -> bool {
    // what has to be one too, on a stack of its own: a chain of `&&` can be deep
    let mut todo = vec![e];
    while let Some(e) = todo.pop() {
        let op = || e.child_by_field_name("operator").map(|o| text(o, src));
        let known = match e.kind() {
            "parenthesized_expression" => {
                let inner = first_named(e);
                todo.extend(inner);
                inner.is_some()
            }
            "instanceof_expression" | "identity_expression" | "membership_expression" => true,
            "unary_expression" => {
                todo.extend(e.child_by_field_name("operand"));
                op() == Some("!")
            }
            "binary_expression" => match op() {
                Some("==" | "!=" | "<" | "<=" | ">" | ">=") => true,
                Some("&&" | "||") => {
                    todo.extend(e.child_by_field_name("left"));
                    todo.extend(e.child_by_field_name("right"));
                    true
                }
                _ => false,
            },
            "method_invocation" => {
                is_predicate(e, src, named_predicate)
                    || is_predicate(e, src, is_getter) && no_arguments(e) && reads()
            }
            "field_access" | "safe_navigation_expression" => is_property_read(e) && reads(),
            _ => false,
        };
        if !known {
            return false;
        }
    }
    true
}

/// Whether a property read in the statement `n` is a check: not when a `try` around it may
/// be waiting for the read to throw (`try { bean.missing; assert false } catch (...)`, a Geb
/// `page.requiredDiv`), nor when more code follows on its line, which the grammar may have
/// split off a command call (`operation.child applyPlugin(p)`).
fn reads_check(tree: &Lazy, n: Node, src: &str) -> bool {
    let rest = src[n.end_byte()..].trim_start_matches([' ', '\t']);
    let line_ends = rest.is_empty() || rest.starts_with(['\n', '\r', ';', '}', '/']);
    line_ends && !tree.above(n).any(|p| p.kind() == "try_statement")
}

/// A property read on a plain path, `x.done`, `it?.ok`, `xs[0].terminal`, `this.valid`:
/// no call anywhere in it, so evaluating it does nothing but answer (#212).
fn is_property_read(mut e: Node) -> bool {
    loop {
        e = match e.kind() {
            "field_access" | "safe_navigation_expression" | "parenthesized_expression" => {
                match e.child_by_field_name("object").or_else(|| first_named(e)) {
                    Some(o) => o,
                    None => return false,
                }
            }
            "subscript_expression" => {
                let plain = e.child_by_field_name("index").is_some_and(|i| {
                    matches!(i.kind(), "number_literal" | "identifier")
                        || i.kind() == "string_literal" && !has_interpolation(i)
                });
                match e.child_by_field_name("object") {
                    Some(o) if plain => o,
                    _ => return false,
                }
            }
            "identifier" | "this" => return true,
            _ => return false,
        };
    }
}

/// Calls that only answer a question, so a nested one is as unasserted as a nested
/// comparison: well-known side-effect-free JDK, Groovy and Grails names only. Not a bare
/// `contains(x)`, which may be a spec helper that asserts, nor a call in an assertion chain,
/// `assertThat(s).contains(x)`, which checks by throwing.
const PREDICATES: &[&str] = &[
    "contains",
    "containsAll",
    "containsKey",
    "containsValue",
    "endsWith",
    "equals",
    "equalsIgnoreCase",
    "hasErrors",
    "hasNext",
    "isAssignableFrom",
    "isClosed",
    "isEmpty",
    "isPresent",
    "matches",
    "startsWith",
];

fn named_predicate(name: &str) -> bool {
    PREDICATES.contains(&name)
}

/// `isDigit`, `isActive`: `x.isActive()` is the property read `x.active`. Not the names by
/// which assertion libraries check (AssertJ's `isTrue()`, Spring's `isOk()`), nor `isValid`,
/// a likely name for a helper that asserts.
fn is_getter(name: &str) -> bool {
    name.strip_prefix("is")
        .is_some_and(|n| n.starts_with(|c: char| c.is_ascii_uppercase()))
        && !matches!(
            name,
            "isTrue"
                | "isFalse"
                | "isNull"
                | "isNotNull"
                | "isNotEmpty"
                | "isNotBlank"
                | "isNotPresent"
                | "isOk"
                | "isZero"
                | "isNotZero"
                | "isPositive"
                | "isNegative"
                | "isValid"
        )
}

fn no_arguments(call: Node) -> bool {
    call.child_by_field_name("arguments")
        .is_some_and(|a| a.named_child_count() == 0)
}

/// A call whose name `named_so` takes (see PREDICATES) on a receiver, with no closure, and no assertion call
/// (`assertThat`, `expect`, `verify`, `that`, ...) anywhere in the receiver chain. `e` may
/// be a command chain of one argument: `it.startsWith "a"`.
fn is_predicate<'a>(e: Node<'a>, src: &'a str, named_so: impl Fn(&str) -> bool) -> bool {
    // `x.m` or `x?.m`
    let member = |f: Node<'a>| {
        f.child_by_field_name("field")
            .or_else(|| f.child_by_field_name("property"))
    };
    let name = |call: Node<'a>| {
        call.child_by_field_name("function")
            .or_else(|| call.child_by_field_name("receiver"))
            .map(|f| (text(member(f).unwrap_or(f), src), f))
    };
    let Some((m, f)) =
        name(e).filter(|(_, f)| matches!(f.kind(), "field_access" | "safe_navigation_expression"))
    else {
        return false;
    };
    if !named_so(m)
        || e.child_by_field_name("closure").is_some()
        || e.kind() == "command_chain"
            && (named(e).len() != 2
                || e.child_by_field_name("argument")
                    .is_none_or(|a| a.kind() == "closure"))
    {
        return false;
    }
    let mut r = f.child_by_field_name("object");
    while let Some(n) = r {
        r = match n.kind() {
            "method_invocation" => {
                let Some((m, f)) = name(n) else { break };
                if m == "that"
                    || ["assert", "assume", "check", "expect", "verify"]
                        .iter()
                        .any(|p| m.starts_with(p))
                {
                    return false;
                }
                f.child_by_field_name("object")
            }
            "field_access" | "safe_navigation_expression" => n.child_by_field_name("object"),
            "parenthesized_expression" => first_named(n),
            _ => None,
        };
    }
    true
}

/// Rows of the current data table: the cell count of the last row, if the table is going.
#[derive(Default)]
struct Table {
    cells: Option<usize>,
}

impl Table {
    fn row(&mut self, src: &str, s: Node, v: &mut Vec<Violation>) {
        let row = s
            .named_child(0)
            .filter(|e| s.kind() == "expression_statement" && is_or(*e, src));
        // anything else ends the table; so does a row over several lines
        let Some(e) = row.filter(|_| s.start_position().row == s.end_position().row) else {
            self.cells = None;
            return;
        };
        let n = cells(e, src);
        if let Some(prev) = self.cells
            && prev != n
        {
            v.push(at(
                s,
                "SpockDataTableColumns",
                format!("This data table row has {n} columns but the row above has {prev}; Spock rejects the table"),
            ));
        }
        self.cells = Some(n);
    }
}

fn is_or(e: Node, src: &str) -> bool {
    e.kind() == "binary_expression"
        && e.child_by_field_name("operator")
            .is_some_and(|o| matches!(text(o, src), "|" | "||"))
}

/// Iterative: a row of n cells is a `|` tree n deep, too deep to recurse on.
fn cells(e: Node, src: &str) -> usize {
    let (mut n, mut todo) = (0, vec![e]);
    while let Some(mut e) = todo.pop() {
        e = unparen(e);
        match (
            e.child_by_field_name("left"),
            e.child_by_field_name("right"),
        ) {
            (Some(l), Some(r)) if is_or(e, src) => todo.extend([l, r]),
            _ => n += 1,
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use crate::lint::lint;
    use crate::lint::themes::tests::unthemed;

    fn rules(body: &str) -> Vec<(&'static str, usize)> {
        let src = format!("class S extends Specification {{\n  def \"f\"() {{\n{body}\n  }}\n}}\n");
        lint(&src)
            .expect("parses")
            .into_iter()
            .filter(|v| v.rule.starts_with("Spock"))
            .map(|v| (v.rule, v.line))
            .collect()
    }

    #[test]
    fn legal_block_sequences() {
        for body in [
            "given: 'x'\ndef a = 1\nwhen:\na++\nthen:\na == 2\nand: 'more'\na > 0\nwhen:\na++\nthen:\na == 3\nthen:\na > 2\nexpect:\na\ncleanup:\na = 0\nwhere:\nx << [1]\nfilter:\nx > 0",
            "def a = 1\nexpect:\na == 1",
            "setup:\ndef a = 1\nexpect: a\nwhen: a++\nthen: a == 2",
            "expect:\nx\nwhere:\nx << [1]\ncombined:\ny << [2]",
            "when:\nf()\nand:\ng()\nthen:\nthrown(E)",
        ] {
            assert_eq!(rules(body), vec![], "{body}");
        }
    }

    #[test]
    fn illegal_block_sequences() {
        assert_eq!(
            rules("given:\ndef a = 1\nthen:\na == 1"),
            vec![("SpockBlockOrder", 5)]
        );
        assert_eq!(
            rules("when:\nf()\nwhen:\ng()\nthen:\nx"),
            vec![("SpockBlockOrder", 5)]
        );
        assert_eq!(
            rules("when:\nf()\nexpect:\nx"),
            vec![("SpockBlockOrder", 5)]
        );
        assert_eq!(
            rules("f()\nand:\ng()\nexpect:\nx"),
            vec![("SpockBlockOrder", 4)]
        );
        assert_eq!(rules("expect:\nx\ngiven:\ny"), vec![("SpockBlockOrder", 5)]);
        assert_eq!(
            rules("where:\nx << [1]\nexpect:\nx"),
            vec![("SpockBlockOrder", 5)]
        );
        // a `when:` the method ends after
        assert_eq!(rules("given:\nx\nwhen:\nf()"), vec![("SpockBlockOrder", 5)]);
        // a label Spock doesn't know
        assert_eq!(
            rules("expect:\nx\nouter:\nfor (i in xs) { }"),
            vec![("SpockBlockOrder", 5)]
        );
    }

    #[test]
    fn only_specs_and_feature_methods() {
        // not a spec: Gradle's JUnit tests use labels as comments
        let src =
            "class T extends AbstractIntegrationTest {\n  void t() {\n    then:\n    x\n  }\n}\n";
        assert_eq!(unthemed(src), vec![]);
        // fixture methods ignore labels; a base spec counts as a spec
        let src = "class T extends BaseSpec {\n  def setup() {\n    then:\n    x\n  }\n  def \"cleanup\"() {\n    when:\n    x\n  }\n  def f() {\n    when:\n    x\n  }\n}\n";
        let v: Vec<_> = unthemed(src).into_iter().map(|v| v.line).collect();
        assert_eq!(v, vec![11]);
    }

    #[test]
    fn labels_only_in_nested_code() {
        for body in [
            "for (c in code) {\nexpect:\nc.isDigit()\n}",
            "if (x) {\nexpect:\nx == 1\n}",
            "xs.each {\nexpect:\nit == 1\n}",
            "try {\nexpect:\nx == 1\n} finally { }",
        ] {
            assert_eq!(rules(body), [("SpockNestedBlock", 4)], "{body}");
        }
        // no labels at all, or some in a class of its own
        assert_eq!(rules("for (c in code) {\nc == 1\n}"), vec![]);
        assert_eq!(
            rules("new Object() {\ndef f() {\nexpect:\nx == 1\n}\n}"),
            vec![]
        );
        // a helper, by its plain name
        let src = "class S extends Specification {\n  def check() {\n    for (c in xs) {\n      expect:\n      c == 1\n    }\n  }\n}\n";
        assert_eq!(unthemed(src), vec![]);
    }

    #[test]
    fn conditions_below_a_nested_label() {
        let body = "when:\nfor (c in xs) {\nf(c)\nc == 0\nthen:\nc == 1\nand:\nc == 2\nassert c == 3\ncleanup:\nc == 4\n}\nthen:\nx";
        assert_eq!(unasserted(body), [8, 10]);
        assert_eq!(
            unasserted("given:\nxs.each {\nexpect:\nit == 1\n}\nexpect:\nx"),
            [6]
        );
        // once, with the label in a block that is looked at anyway
        assert_eq!(unasserted("expect:\nxs.each {\nexpect:\nit == 1\n}"), [6]);
        // Spock's own, or a helper that may assert
        assert_eq!(
            unasserted("when:\nconditions.eventually {\nthen:\nx == 1\n}\nthen:\nx"),
            Vec::<usize>::new()
        );
    }

    #[test]
    fn getters_are_predicates() {
        assert_eq!(
            unasserted(
                "expect:\nfor (c in code) {\nc.isDigit()\nc?.isLetter() || !c.isUpperCase()\n}"
            ),
            [5, 6]
        );
        for call in [
            "c.isDigit(x)",
            "isDigit()",
            "c.issue()",
            "assertThat(c).isPositive()",
            "assertThat(c).isSorted()",
            "check.isTrue()",
            "check.isValid()",
            "c.close()",
            "try { c.isOpen() } catch (E e) { }",
        ] {
            let body = format!("expect:\nfor (c in code) {{\n{call}\n}}");
            assert_eq!(unasserted(&body), Vec::<usize>::new(), "{call}");
        }
    }

    #[test]
    fn specs_by_their_base_class() {
        let unasserted = |src: &str| -> Vec<usize> {
            lint(src)
                .unwrap()
                .into_iter()
                .filter(|v| v.rule == "SpockUnassertedCondition")
                .map(|v| v.line)
                .collect()
        };
        let feature = "  def \"f\"() {\n    expect:\n    if (c) { x == 1 }\n  }\n";
        // a base in the same file, directly or through a chain, generic or qualified
        for decls in [
            "abstract class Base extends Specification { }\n",
            "class Mid<T> extends spock.lang.Specification { }\nclass Base extends Mid<String> { }\n",
            "class A extends Specification { }\nclass B extends A { }\nclass C extends B { }\nclass Base extends C { }\n",
        ] {
            let src = format!("{decls}class T extends Base {{\n{feature}}}\n");
            assert_eq!(unasserted(&src).len(), 1, "{src}");
        }
        // a base this file declares that isn't a spec, also when the file imports Spock or
        // the class is named like a spec
        for src in [
            format!("class Base {{ }}\nclass T extends Base {{\n{feature}}}\n"),
            format!(
                "import spock.lang.Unroll\nclass Base {{ }}\nclass Base2 extends Base {{ }}\nclass FooSpec extends Base2 {{\n{feature}}}\n"
            ),
            // two declarations that disagree, and a cycle: unknown, and no Spock import
            format!(
                "class Base extends Specification {{ }}\nclass Base {{ }}\nclass T extends Base {{\n{feature}}}\n"
            ),
            format!(
                "class A extends B {{ }}\nclass B extends A {{ }}\nclass T extends A {{\n{feature}}}\n"
            ),
        ] {
            assert_eq!(unasserted(&src), Vec::<usize>::new(), "{src}");
        }
        // a base declared nowhere: a spec only in a file importing from Spock
        let src = format!("class T extends AbstractIntegrationTest {{\n{feature}}}\n");
        assert_eq!(unasserted(&src), Vec::<usize>::new());
        for import in [
            "import spock.lang.Unroll",
            "import static spock.util.matcher.HamcrestSupport.that",
        ] {
            let src = format!("{import}\n{src}");
            assert_eq!(unasserted(&src), vec![5], "{src}");
        }
        // #256: a JUnit class in a file that imports Spock (Gradle's integration tests)
        let src = "import spock.lang.Specification\nimport org.junit.Test\nclass FooTest extends SomeJUnitBase {\n  @Test\n  void works() {\n    when:\n    run()\n    when:\n    run()\n    then:\n    true\n  }\n}\n";
        let spock: Vec<_> = lint(src)
            .unwrap()
            .into_iter()
            .filter(|v| v.rule.starts_with("Spock"))
            .collect();
        assert_eq!(spock, vec![]);
        // a base in another file: as the project tells (`Projects::spec_base`)
        let src = format!("class T extends Base {{\n{feature}}}\n");
        for (verdict, want) in [(Some(true), vec![4]), (Some(false), vec![]), (None, vec![])] {
            let vs = crate::lint::lint_with(
                std::path::Path::new(""),
                &src,
                &crate::lint::Context::new(|n| {
                    assert_eq!(n, "Base");
                    verdict
                }),
            );
            let got: Vec<_> = vs
                .unwrap()
                .into_iter()
                .filter(|v| v.rule.starts_with("Spock"))
                .map(|v| v.line)
                .collect();
            assert_eq!(got, want, "{verdict:?}");
        }
    }

    #[test]
    fn base_class_resolution_is_linear() {
        use super::{Classes, spec};
        // `width` declarations of each of 30 names, each extending every one of the next
        // name's: walked per path, that is width^30 visits. Then a cycle beside it.
        let run = |width: usize| {
            let mut classes = Classes::new();
            for level in 0..30 {
                let sup: Box<str> = if level == 29 {
                    "Specification".into()
                } else {
                    format!("L{}", level + 1).into()
                };
                classes.insert(format!("L{level}").into(), vec![Some(sup); width]);
            }
            classes.insert("A".into(), vec![Some("B".into()); width]);
            classes.insert("B".into(), vec![Some("A".into()); width]);
            let decls = |name: &str| classes.get(name).map(|d| (&d[..]).into());
            assert_eq!(spec(&decls, "L0", &|_| None), Some(true));
            assert_eq!(spec(&decls, "A", &|_| None), None);
        };
        crate::scaling::assert_scales("base class resolution", run, 64, 4, 8);
    }

    #[test]
    fn empty_blocks() {
        assert_eq!(
            rules(
                "when:\nf()\nthen: 'nothing'\nwhen:\ng()\nthen:\nx\nexpect: 'nothing'\nand: 'still nothing'"
            ),
            vec![("SpockEmptyBlock", 5), ("SpockEmptyBlock", 10)]
        );
        assert_eq!(rules("when:\nf()\nthen: 'desc'\nand:\nx == 1"), vec![]);
        // a GString is a condition, not a description
        assert_eq!(rules("expect: \"${x}\""), vec![]);
    }

    fn unasserted(body: &str) -> Vec<usize> {
        rules(body)
            .into_iter()
            .filter(|(r, _)| *r == "SpockUnassertedCondition")
            .map(|(_, l)| l)
            .collect()
    }

    /// Each nesting Spock 2.4 was seen to drop: a feature whose only check sits there passes
    /// whatever the values.
    #[test]
    fn unasserted_conditions() {
        // (body, the reported line: the body starts on line 3)
        for (body, line) in [
            ("when:\nf()\nthen:\nif (a) {\nx == 2\n}", 7),
            ("when:\nf()\nthen:\nif (a) {\ntrue\n} else {\nx != 2\n}", 9),
            ("when:\nf()\nthen:\nif (a) {\n} else if (b) {\nx < 2\n}", 8),
            ("when:\nf()\nthen:\nif (a)\nx >= 2", 7),
            // a comment before what is in parentheses
            ("when:\nf()\nthen:\nif (a)\n(/* c */ x >= 2)", 7),
            ("when:\nf()\nthen:\nif (a)\n!(/* c */ x.ok)", 7),
            (
                "when:\nf()\nthen:\nfor (int i = 0; i < n; i++) {\nxs[i] == 2\n}",
                7,
            ),
            (
                "when:\nf()\nthen:\nfor (x in xs) {\nx instanceof String\n}",
                7,
            ),
            ("when:\nf()\nthen:\nwhile (n-- > 0) {\nn == 5\n}", 7),
            (
                "when:\nf()\nthen:\nswitch (x) {\ncase 1:\nx == 2\nbreak\n}",
                8,
            ),
            ("when:\nf()\nthen:\ntry {\nx == 2\n} finally {\n}", 7),
            ("when:\nf()\nthen:\nsynchronized (this) {\nx === y\n}", 7),
            ("when:\nf()\nthen:\nxs.each {\nit == 2\n}", 7),
            (
                "when:\nf()\nthen:\nxs.eachWithIndex { v, i ->\nv == 2\n}",
                7,
            ),
            ("when:\nf()\nthen:\nxs.forEach({\nit in ys\n})", 7),
            ("when:\nf()\nthen:\nn.times {\n!(it == 5)\n}", 7),
            ("when:\nf()\nthen:\nxs.each {\nif (it) {\nit == 2\n}\n}", 8),
            (
                "when:\nf()\nthen:\nif (a) {\nxs.each {\nit == 2 && it > 0\n}\n}",
                8,
            ),
            ("expect:\nif (a) {\n1 == 2\n}", 5),
            ("when:\nf()\nthen:\nx == 1\nand:\nif (a) {\n(x == 2)\n}", 9),
            // #207: an and: after a then: holding a command chain
            (
                "when:\nf()\nthen:\ndef t = x\nt M.dependsOn('a')\n\nand:\nxs.each { c ->\nc.a == 1\n}",
                11,
            ),
            // #207: predicate calls
            ("when:\nf()\nthen:\nif (a) {\nxs.contains(5)\n}", 7),
            ("when:\nf()\nthen:\nxs.each {\n!it.isEmpty()\n}", 7),
            (
                "when:\nf()\nthen:\nif (a) {\n} else {\nm?.containsKey('k')\n}",
                8,
            ),
            (
                "when:\nf()\nthen:\nfor (x in xs) {\nx.startsWith('a') && x.endsWith('z')\n}",
                7,
            ),
            (
                "when:\nf()\nthen:\nswitch (x) {\ncase 1:\nx.text.matches(/a+/)\n}",
                8,
            ),
            (
                "when:\nf()\nthen:\ntry {\nArrays.equals(a, b)\n} catch (e) {\n}",
                7,
            ),
            ("when:\nf()\nthen:\nif (a) {\n!errors.hasErrors(true)\n}", 7),
            (
                "when:\nf()\nthen:\nn.times {\n(x as String).equalsIgnoreCase(cells[1].text()[0])\n}",
                7,
            ),
            (
                "expect:\nif (a) {\n$('body').text().contains('x') || o.isPresent()\n}",
                5,
            ),
            // #218: a .each { } in a with { } or verifyAll { }, Groovy's `it.with { }` in a
            // .each { } or an if, and a predicate called without parentheses
            ("when:\nf()\nthen:\nx.with {\nxs.each {\nit == 5\n}\n}", 8),
            ("when:\nf()\nthen:\nwith(x) {\nxs.each {\nit == 5\n}\n}", 8),
            (
                "when:\nf()\nthen:\nverifyAll(x) {\nif (c) {\nxs.each { it == 5 }\n}\n}",
                8,
            ),
            ("when:\nf()\nthen:\nxs.each {\nit.with {\na == 2\n}\n}", 8),
            (
                "when:\nf()\nthen:\nxs.each {\nit.with {\nif (b) {\na == 2\n}\n}\n}",
                9,
            ),
            ("when:\nf()\nthen:\nif (c) {\nx.with {\na == 2\n}\n}", 8),
            ("when:\nf()\nthen:\nxs.each {\nit.startsWith \"y\"\n}", 7),
            (
                "expect:\n[a: [1]].with {\na.each { b -> b.with { c == 2 } }\n}",
                5,
            ),
            // #212: a property read on a plain path, alone, under `!` or `&&`; isClosed()
            ("when:\nf()\nthen:\n[1].each {\nsnapshots[0].terminal\n}", 7),
            ("when:\nf()\nthen:\n[1].each {\n!snapshots[1].initial\n}", 7),
            ("when:\nf()\nthen:\nif (a) {\nx.ok\n}", 7),
            ("when:\nf()\nthen:\nfor (e in xs) {\nit?.a && e.b.c\n}", 7),
            ("when:\nf()\nthen:\nxs.each {\nthis.valid\n}", 7),
            ("when:\nf()\nthen:\nxs.each {\nm['k'].done\n}", 7),
            ("when:\nf()\nthen:\nxs.each {\n!cursor.isClosed()\n}", 7),
        ] {
            assert_eq!(unasserted(body), vec![line], "{body}");
        }
    }

    /// What Spock 2.4 does assert, or what isn't a check: never reported.
    #[test]
    fn asserted_or_not_conditions() {
        for body in [
            // top level
            "when:\nf()\nthen:\nx == 2\n!(x < 1)\nx instanceof String",
            // with, verifyAll and verifyEach assert what's nested in them, even in an if
            "when:\nf()\nthen:\nwith(x) {\nif (c) {\na == 2\n}\n}",
            "when:\nf()\nthen:\nverifyAll {\nif (c) {\nx == 2\n}\n}",
            "when:\nf()\nthen:\nverifyAll(x) {\na == 2\n}",
            "when:\nf()\nthen:\nverifyEach(xs) {\nif (c) {\nit == 2\n}\n}",
            "when:\nf()\nthen:\nif (c) {\nwith(x) {\na == 2\n}\n}",
            "when:\nf()\nthen:\nxs.each {\nverifyAll {\nit == 2\n}\n}",
            // #218: Groovy's `x.with { }` at the top level too, even in an if, a loop or a
            // nested with; and Spock's own with and verifyAll in a .each { }
            "when:\nf()\nthen:\nx.with {\na == 2\nif (c) {\na == 2\n}\nfor (i in a) {\ni == 5\n}\ny.with {\nb == 1\n}\n}",
            "when:\nf()\nthen:\nwith(x) {\nif (c) {\na == 2\n}\n}\nxs.each {\nwith(it) {\na == 2\n}\nverifyAll(it) {\na == 2\n}\n}",
            // a command-call predicate at the top level, or not a predicate
            "when:\nf()\nthen:\nit.startsWith \"y\"\nxs.each {\nit.add \"y\"\nit.contains { it }\nstartsWith \"y\"\n}",
            // interactions, argument constraints, interaction blocks, response closures
            "when:\nf()\nthen:\n1 * m.foo({ it == 2 })\ninteraction {\n1 * m.foo({ it == 2 })\n}",
            "when:\nf()\nthen:\nif (c) {\n1 * m.foo(2)\n}\n1 * m.foo(_) >> { args -> args[0] == 2 }",
            // closures whose value the call returns, and are asserted at the top level
            "when:\nf()\nthen:\nxs.every { it == 2 }\nxs.find { it == 2 }\nxs.any {\nif (c) {\nit == 2\n}\n}",
            // an explicit assert, a thrown() check, a call, a conditional call
            "when:\nf()\nthen:\nif (c) {\nassert x == 2\nthrown(E)\nx.size()\nx != null && x.close()\ny = x == 2\n}",
            // calls run for what they do, or that may assert themselves
            "when:\nf()\nthen:\nxs.each {\nlist.add(it)\nmap.put(it, 1)\nset.remove(it)\nit.contains(1) && it.close()\n}",
            "when:\nf()\nthen:\nif (c) {\ncontains(x)\nhasBaseEnvironment(env)\nx.isValid()\nx.contains { it }\n}",
            "when:\nf()\nthen:\nif (c) {\nassertThat(r).output().contains('x')\nassertAbout(t).that(r).isEmpty()\nexpect(s).startsWith('a')\nverify(m).equals(x)\n}",
            // predicates Spock asserts: top level, with, verifyAll, every, an argument constraint
            "when:\nf()\nthen:\nxs.contains(1)\n!m.isEmpty()\nwith(xs) {\nif (c) {\nit.contains(1)\n}\n}\nverifyAll {\nif (c) {\nxs.contains(1)\n}\n}\nxs.every { it.startsWith('a') }\n1 * m.foo({ it.contains('a') })",
            // #212: property reads Spock asserts, or with a call in the path, a computed
            // index, an assignment, or a bare name
            "when:\nf()\nthen:\nx.ok\n!xs[0].ok\nxs.every { it.ok }\nwith(x) {\nif (c) {\nx.ok\n}\n}\nxs.find { it.ok }",
            "when:\nf()\nthen:\nxs.each {\nf().ok\nit.next().ok\nxs[i + 1].ok\nm[\"$k\"].ok\nit.ok = true\nok\nxs[0]\n}",
            // #212: a read a try waits on to throw, and one the grammar split off a command call
            "expect:\ntry {\nbean.notBoolean\nassert false\n} catch (MissingPropertyException e) {\n}\nxs.each {\ntry { page.requiredDiv } catch (e) { }\n}",
            "when:\nf()\nthen:\nxs.each { op ->\nop.child applyPlugin(p1)\n}",
            // not then: or expect:
            "given:\nif (c) {\nx == 2\n}\nexpect:\ntrue\ncleanup:\nif (c) {\nx == 2\n}",
            "when:\nif (c) {\nx == 2\n}\nthen:\ntrue\nwhere:\nx << [1]",
            // a lambda or an anonymous class body is code of its own
            "when:\nf()\nthen:\nif (c) {\nxs.forEach(x -> x == 2)\n}",
        ] {
            assert_eq!(unasserted(body), Vec::<usize>::new(), "{body}");
        }
    }

    /// `@Verify` / `@VerifyAll` helpers and other methods without blocks are not features.
    #[test]
    fn verify_helpers_are_not_reported() {
        let src = "class S extends Specification {\n  @Verify\n  void check(x) {\n    if (c) {\n      x == 2\n    }\n    [x].each { it == 2 }\n  }\n  @VerifyAll\n  void all(x) {\n    if (c) { x == 2 }\n  }\n}\n";
        assert_eq!(unthemed(src), vec![]);
        // and a class that is not a spec
        let src = "class T {\n  void t() {\n    when:\n    f()\n    then:\n    if (c) {\n      x == 2\n    }\n  }\n}\n";
        assert_eq!(unthemed(src), vec![]);
    }

    #[test]
    fn data_table_columns() {
        let body = "expect:\nx\nwhere:\na | b || c\n1 | 2 || 3\n4 | 5\n6 | (7 | 8) || 9\n__\nd | e\n1 | 2\nand:\n3 | 4\ncombined:\nf | g | h\n1 | 2 | 3";
        assert_eq!(
            rules(body),
            vec![("SpockDataTableColumns", 8), ("SpockDataTableColumns", 9)]
        );
        // a row 4,000 cells wide is a `|` tree that deep: counted without a stack overflow
        let row = vec!["a"; 4_000].join(" | ");
        assert_eq!(
            rules(&format!("expect:\nx\nwhere:\n{row}\n{row} | b")),
            vec![("SpockDataTableColumns", 7)]
        );
    }
}
