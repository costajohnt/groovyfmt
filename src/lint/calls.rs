//! CodeNarc rules on calls, literals and operators, from its `basic`, `convention`,
//! `groovyism`, `unnecessary` and other rulesets.
//!
//! Types are judged by name, as CodeNarc does before it resolves them. Where a rule differs
//! otherwise the function's comment says so.

use super::ast::{is_path, named, operator, unparen, variables};
use super::themes::{ASSIGNMENTS, Cx, arguments, block_statements, type_name};
use super::{
    Edit, Rule, Violation, at, has_interpolation, import_has, import_name, is_literal, quoted,
};
use crate::text;
use tree_sitter::Node;

pub(super) const RULES: &[Rule] = &[
    // Calls and literals (src/lint/calls.rs)
    Rule {
        name: "BooleanGetBoolean",
        default: false,
        description: "`Boolean.getBoolean(x)`",
        why: "It doesn't read `x` as a boolean: it looks up the system property of that name, and is false when there is none. Most code that calls it means just that, so the rule is off by default.",
        bad: "def on = Boolean.getBoolean(params.on)",
        good: "def on = Boolean.parseBoolean(params.on)",
        fixable: false,
    },
    Rule {
        name: "ClassForName",
        default: false,
        description: "`Class.forName(...)`",
        why: "It looks in the class loader of the calling code, which in a server or a Gradle plugin may not be the one that has the class. Often right, so the rule is off by default.",
        bad: "def type = Class.forName(name)",
        good: "def type = Thread.currentThread().contextClassLoader.loadClass(name)",
        fixable: false,
    },
    Rule {
        name: "CollectAllIsDeprecated",
        default: false,
        description: "`xs.collectAll { }`, in a file with no `collectAll` of its own",
        why: "Groovy 1.8.1 renamed it to `collectNested`, and Groovy 4 no longer has it. `xs` may also be of a class with a `collectAll` of its own, so the rule is off by default.",
        bad: "def lengths = [['a'], ['bc']].collectAll { it.size() }",
        good: "def lengths = [['a'], ['bc']].collectNested { it.size() }",
        fixable: false,
    },
    Rule {
        name: "ConfusingMultipleReturns",
        default: false,
        description: "`def a, b = 1`, which sets only `b`; not `int a, b = 1`",
        why: "It reads as if both were set, or as a slip for `def (a, b) = [1, 2]`. `a` is null.",
        bad: "def width, height = 10",
        good: "def (width, height) = [10, 10]",
        fixable: false,
    },
    Rule {
        name: "DateFormatWeekYear",
        default: true,
        description: "`YYYY` in a date pattern with a month and a day, or in one for `SimpleDateFormat`, `ofPattern` or `format`, and no week in it",
        why: "`Y` is the year that the week belongs to. In the last days of December or the first of January that can be another year: with the week rules of the US, 2026-12-29 comes out as 2027-12-29. Write `yyyy`. A rule of groovyfmt's own.",
        bad: "def day = new Date().format('YYYY-MM-dd')",
        good: "def day = new Date().format('yyyy-MM-dd')",
        fixable: false,
    },
    Rule {
        name: "ExplicitGarbageCollection",
        default: false,
        description: "`System.gc()`, `System.runFinalization()` or `Runtime.runtime.gc()`",
        why: "The JVM knows better when to collect, and a full collection stops every thread. Tests of memory use need it, so the rule is off by default.",
        bad: "cache.clear()\nSystem.gc()",
        good: "cache.clear()",
        fixable: false,
    },
    Rule {
        name: "GStringAsMapKey",
        default: false,
        description: "a map key with something interpolated (`[\"$name\": 1]`)",
        why: "The key is a GString, not a String, and the two never have the same hash code: `map['x']` doesn't find it. Harmless when the map is only read through its entries, so the rule is off by default.",
        bad: "def ports = [\"$host\": 80]",
        good: "def ports = [(\"$host\".toString()): 80]",
        fixable: false,
    },
    Rule {
        name: "GStringExpressionWithinString",
        default: false,
        description: "`${...}` in a string in single quotes, not in an annotation",
        why: "Only double quotes interpolate, so the text keeps `${...}` as it is. Right for a string another tool expands, so the rule is off by default.",
        bad: "println 'Hello ${name}'",
        good: "println \"Hello ${name}\"",
        fixable: false,
    },
    Rule {
        name: "HardCodedWindowsFileSeparator",
        default: false,
        description: "`new File(...)` with a backslash in the path",
        why: "Only Windows reads `\\` as a separator. `/` works on every system, Windows included. Tests of path handling need one, so the rule is off by default.",
        bad: "def config = new File('conf\\\\app.yml')",
        good: "def config = new File('conf/app.yml')",
        fixable: false,
    },
    Rule {
        name: "HardCodedWindowsRootDirectory",
        default: false,
        description: "`new File(...)` with a path on a drive (`C:\\...`)",
        why: "The path exists only on some Windows machines. Tests of path handling need one, so the rule is off by default.",
        bad: "def dir = new File('C:\\\\data')",
        good: "def dir = new File(System.getProperty('data.dir'))",
        fixable: false,
    },
    Rule {
        name: "HashtableIsObsolete",
        default: false,
        description: "the class `Hashtable`",
        why: "It locks on every call and is slower than a `HashMap`, or a `ConcurrentHashMap` where threads share it. Some old APIs ask for one, so the rule is off by default.",
        bad: "def ages = new Hashtable()",
        good: "def ages = [:]",
        fixable: false,
    },
    Rule {
        name: "ImportFromSunPackages",
        default: false,
        description: "an import from `sun.*`",
        why: "These classes are internal to one JDK: others may not have them, and Java 16 and later refuse access to most by default. `sun.misc.Signal` and `Unsafe` still work and have no full replacement, so the rule is off by default.",
        bad: "import sun.misc.BASE64Encoder\n\nnew BASE64Encoder().encode(bytes)",
        good: "bytes.encodeBase64().toString()",
        fixable: false,
    },
    Rule {
        name: "LocaleSetDefault",
        default: false,
        description: "`Locale.setDefault(...)` or `Locale.default = ...`",
        why: "It changes how every thread of the JVM formats numbers and dates. Tests set it and put it back, so the rule is off by default.",
        bad: "Locale.setDefault(Locale.FRANCE)",
        good: "def text = String.format(Locale.FRANCE, '%.2f', price)",
        fixable: false,
    },
    Rule {
        name: "LongLiteralWithLowerCaseL",
        default: false,
        description: "a long literal that ends in `l` (`10l`)",
        why: "`10l` is easily read as 101. The number is right either way, so the rule is off by default.",
        bad: "def timeout = 10l",
        good: "def timeout = 10L",
        fixable: true,
    },
    Rule {
        name: "MultipleUnaryOperators",
        default: false,
        description: "two of `!`, `~`, `-` and `+` in a row (not `!!`, which DoubleNegative reports, nor `~-x` and `-~x`)",
        why: "One of them is often a slip, or cancels the other. Rare and seldom a bug, so the rule is off by default.",
        bad: "def x = -+y",
        good: "def x = -y",
        fixable: false,
    },
    Rule {
        name: "ParameterAssignmentInFilterClosure",
        default: true,
        description: "`=` on the parameter, or a property of it, as the answer of the closure of `find`, `findAll`, `any`, `every`, `grep` and the like: its last statement, or in a `return`",
        why: "`==` was meant: `=` changes the element, and the closure's answer is the assigned value.",
        bad: "def admins = users.findAll { it.role = 'admin' }",
        good: "def admins = users.findAll { it.role == 'admin' }",
        fixable: false,
    },
    Rule {
        name: "SimpleDateFormatMissingLocale",
        default: false,
        description: "`new SimpleDateFormat(...)` without a locale",
        why: "Month and day names, and in some locales the digits, then depend on the machine the code runs on. It rarely matters for a pattern of numbers, so the rule is off by default.",
        bad: "def format = new SimpleDateFormat('d MMM yyyy')",
        good: "def format = new SimpleDateFormat('d MMM yyyy', Locale.ENGLISH)",
        fixable: false,
    },
    Rule {
        name: "UnnecessaryBooleanExpression",
        default: false,
        description: "`&&` or `||` with a constant (`x || true`), or `!` before one",
        why: "The constant decides the result, or does nothing: it is left over from an edit, or a comparison is missing (`x == 'a' || 'b'`). Nearly all of the few found in real code were in tests of the operators, so the rule is off by default.",
        bad: "if (color == 'red' || 'blue') {\n    paint()\n}",
        good: "if (color == 'red' || color == 'blue') {\n    paint()\n}",
        fixable: false,
    },
    Rule {
        name: "UnnecessaryCollectionCall",
        default: true,
        description: "`xs.containsAll(xs)` or `xs.retainAll(xs)`, outside test files",
        why: "A collection contains all of itself, so the call does nothing. Another variable was meant.",
        bad: "assert names.containsAll(names)",
        good: "assert names.containsAll(expected)",
        fixable: false,
    },
    Rule {
        name: "UnnecessarySelfAssignment",
        default: false,
        description: "`x = x` or `a.b = a.b`",
        why: "It does nothing for a plain variable: in a constructor `this.x = x` was usually meant. For a property it calls the getter and the setter, sometimes on purpose, so the rule is off by default.",
        bad: "class Point {\n    int x\n    Point(int x) {\n        x = x\n    }\n}",
        good: "class Point {\n    int x\n    Point(int x) {\n        this.x = x\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "UnusedArray",
        default: true,
        description: "a new array of a fixed size, or of values that call nothing, as a statement that isn't the last of its block",
        why: "Nothing can use the array: an assignment or a `return` is missing.",
        bad: "def f() {\n    new String[3]\n    println 'done'\n}",
        good: "def f() {\n    def names = new String[3]\n    println names.length\n}",
        fixable: false,
    },
    Rule {
        name: "UnusedObject",
        default: false,
        description: "`new X(...)` as a statement, not the last of its block, outside test files",
        why: "Nothing can use the object: an assignment, a `return` or a `throw` is missing. A constructor may do the work itself, so the rule is off by default.",
        bad: "def f() {\n    new Date()\n    println 'done'\n}",
        good: "def f() {\n    def now = new Date()\n    println now\n}",
        fixable: false,
    },
    Rule {
        name: "VectorIsObsolete",
        default: false,
        description: "the class `Vector`",
        why: "It locks on every call and is slower than an `ArrayList`. Some old APIs ask for one, so the rule is off by default.",
        bad: "def names = new Vector()",
        good: "def names = []",
        fixable: false,
    },
];

/// The methods whose closure answers whether an element matches. Not `filter`, which CodeNarc
/// has too: Gradle's sets up a test filter.
pub(super) fn filters(name: &str) -> bool {
    matches!(
        name,
        "find" | "findAll" | "findIndexOf" | "every" | "any" | "grep" | "dropWhile" | "takeWhile"
    )
}

/// The rules on what a method call calls.
pub(super) fn call<'t>(
    cx: &Cx<'t, '_>,
    n: Node<'t>,
    object: Option<Node>,
    name: &str,
    v: &mut Vec<Violation>,
) {
    let on = |package: &str, class: &str| {
        object.is_some_and(|o| cx.is_jdk(text(o, cx.src), package, class))
    };
    let mut push = |rule, message: &str| v.push(at(n, rule, message.into()));
    match name {
        "getBoolean" if on("java.lang", "Boolean") && arguments(n).len() == 1 => push(
            "BooleanGetBoolean",
            "This reads the system property of that name; use Boolean.parseBoolean, or System.getProperty",
        ),
        "forName" if on("java.lang", "Class") && matches!(arguments(n).len(), 1 | 3) => push(
            "ClassForName",
            "Class.forName looks only in the caller's class loader; use ClassLoader.loadClass",
        ),
        "collectAll"
            if object.is_some()
                && matches!(arguments(n)[..], [c] | [_, c] if c.kind() == "closure")
                && !cx.has_method(name) =>
        {
            push(
                "CollectAllIsDeprecated",
                "Groovy 4 has no collectAll; use collectNested",
            )
        }
        "gc" | "runFinalization" if arguments(n).is_empty() => {
            let runtime = object.is_some_and(|o| {
                matches!(text(o, cx.src), "Runtime.runtime" | "Runtime.getRuntime()")
            });
            if on("java.lang", "System") || (runtime && name == "gc") {
                push(
                    "ExplicitGarbageCollection",
                    "The JVM knows better when to collect; remove this",
                );
            }
        }
        "setDefault" if on("java.util", "Locale") => push("LocaleSetDefault", LOCALE),
        "containsAll" | "retainAll" => {
            if let ([a], Some(o)) = (&arguments(n)[..], object)
                && is_path(o)
                && text(o, cx.src) == text(*a, cx.src)
                // which may be of a collection of its own
                && !cx.in_test_file()
            {
                push(
                    "UnnecessaryCollectionCall",
                    "A collection contains all of itself; was another one meant?",
                );
            }
        }
        _ if filters(name) => {
            if let Some(c) = arguments(n).pop().filter(|c| c.kind() == "closure") {
                cx.mark_filter(c);
                let last = block_statements(c).pop();
                if let Some(a) = last.filter(|s| s.kind() == "expression_statement") {
                    cx.mark(a.named_child(0).unwrap_or(a));
                }
            }
        }
        _ => {}
    }
}

/// Whether this is `new Node(parent, 'name')`: Groovy's `Node` adds itself to its parent.
fn joins_parent(cx: &Cx, n: Node) -> bool {
    n.child_by_field_name("type")
        .is_some_and(|t| cx.is_jdk(&type_name(cx.src, t), "groovy.util", "Node"))
        && arguments(n)
            .first()
            .is_some_and(|a| a.kind() != "null_literal")
}

const LOCALE: &str = "This changes the locale of the whole JVM; pass one to the call that needs it";

/// Whether `n` is a statement of a `try` that has a `catch`: `new Version(text)` there finds
/// out whether the text is valid.
fn is_tried(cx: &Cx, n: Node) -> bool {
    let block = cx
        .parent(n)
        .filter(|p| p.kind() == "expression_statement")
        .and_then(|s| cx.parent(s));
    block
        .filter(|b| b.kind() == "block")
        .and_then(|b| cx.parent(b))
        .is_some_and(|t| {
            t.kind() == "try_statement" && named(t).iter().any(|c| c.kind() == "catch_clause")
        })
}

/// The rules on what a `new` creates.
pub(super) fn new(cx: &Cx, n: Node, v: &mut Vec<Violation>) {
    if !cx.in_test_file() && discarded(cx, n) && !joins_parent(cx, n) && !is_tried(cx, n) {
        v.push(at(
            n,
            "UnusedObject",
            "Nothing uses this object; is an assignment, a return or a throw missing?".into(),
        ));
    }
    let Some(t) = n.child_by_field_name("type").map(|t| type_name(cx.src, t)) else {
        return;
    };
    if cx.is_jdk(&t, "java.text", "SimpleDateFormat") && arguments(n).len() < 2 {
        v.push(at(
            n,
            "SimpleDateFormatMissingLocale",
            "The format depends on the machine's locale; pass one".into(),
        ));
    }
    if !cx.is_jdk(&t, "java.io", "File") {
        return;
    }
    for a in arguments(n)
        .into_iter()
        .filter(|a| a.kind() == "string_literal")
    {
        // as written: the text before the first interpolation
        let raw = text(a, cx.src);
        let body = raw.trim_start_matches(['"', '\'', '/', '$']);
        let body = &body[..body.find('$').unwrap_or(body.len())];
        let slashy = raw.starts_with('/') || raw.starts_with("$/");
        let back = if slashy { "\\" } else { "\\\\" };
        if !body.contains(back) {
            continue;
        }
        v.push(at(
            a,
            "HardCodedWindowsFileSeparator",
            "Only Windows reads \\ as a separator; use /".into(),
        ));
        let mut c = body.chars();
        if c.next().is_some_and(|c| c.is_ascii_alphabetic())
            && c.as_str()
                .strip_prefix(':')
                .is_some_and(|r| r.starts_with(back))
        {
            v.push(at(
                a,
                "HardCodedWindowsRootDirectory",
                "This path exists only on some Windows machines; read it from the configuration"
                    .into(),
            ));
        }
    }
}

/// Marks the bodies without braces of an `if` or a loop, which `discarded` leaves alone.
pub(super) fn bodies(cx: &Cx, n: Node) {
    let mut c = n.walk();
    for k in n.named_children(&mut c) {
        if k.kind() == "expression_statement" {
            cx.mark(k);
        }
    }
}

/// Whether an expression is a statement whose value nothing gets: not the last of its block,
/// which may be what the block returns.
fn discarded(cx: &Cx, n: Node) -> bool {
    let Some(s) = cx.statement(n).filter(|s| !cx.is_marked(*s)) else {
        return false;
    };
    let next = skip_blank(cx.src, s.end_byte());
    let rest = &cx.src[next..];
    let word = rest
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .next();
    !rest.is_empty()
        && !rest.starts_with('}')
        // `break` ends a `case`, whose last value a `switch` returns
        && !matches!(word, Some("case" | "default" | "else" | "break"))
        // a label, such as Spock's `then:`, ends a block too
        && !word.is_some_and(|w| {
            let after = rest[w.len()..].trim_start_matches([' ', '\t']);
            !w.is_empty() && after.starts_with(':') && !after.starts_with("::")
        })
        && !rest.starts_with("@interface")
        // a script's last statement, before its methods
        && cx.node_after(next).is_none_or(|d| {
            d.start_byte() != next
                || d.kind().starts_with("local")
                || !d.kind().ends_with("_declaration")
        })
}

/// Where the first thing after `i` that isn't a blank, a `;` or a comment starts.
fn skip_blank(src: &str, mut i: usize) -> usize {
    loop {
        let rest = &src[i..];
        let end = if rest.starts_with("//") {
            rest.find('\n')
        } else if rest.starts_with("/*") {
            rest.find("*/").map(|e| e + 2)
        } else {
            let blank = rest.trim_start_matches(|c: char| c.is_whitespace() || c == ';');
            match rest.len() - blank.len() {
                0 => return i,
                n => Some(n),
            }
        };
        i += end.unwrap_or(rest.len());
    }
}

/// UnusedArray. Not one that can fail or do something, `new int[n]` or `new int[]{f()}`: a
/// test may want just that.
pub(super) fn array(cx: &Cx, n: Node, v: &mut Vec<Violation>) {
    if discarded(cx, n) && !has_effects(n) {
        v.push(at(
            n,
            "UnusedArray",
            "Nothing uses this array; is an assignment or a return missing?".into(),
        ));
    }
}

fn has_effects(array: Node) -> bool {
    let mut found = false;
    crate::preorder(array, |x| {
        found |= match x.kind() {
            "dimension_expression" => {
                // up to six digits, which any heap has room for
                !named(x)
                    .iter()
                    .all(|d| d.kind() == "number_literal" && d.byte_range().len() < 7)
            }
            "method_invocation" | "command_chain" | "object_creation_expression" => true,
            _ => false,
        };
        !found
    });
    found
}

/// The rules on `=`: UnnecessarySelfAssignment, ParameterAssignmentInFilterClosure and
/// LocaleSetDefault.
pub(super) fn assignment(cx: &Cx, n: Node, v: &mut Vec<Violation>) {
    let (Some(l), Some(r)) = (
        n.child_by_field_name("left"),
        n.child_by_field_name("right"),
    ) else {
        return;
    };
    if cx.on.any(ASSIGNMENTS) {
        assigned(cx, n, l, r, v);
    }
    // the closure's answer: its last statement, or in a `return`
    let returned = || {
        let before = cx.src[..n.start_byte()].trim_end();
        before
            .strip_suffix("return")
            .is_some_and(|b| !b.ends_with(|c: char| c.is_alphanumeric() || "_$.".contains(c)))
    };
    if !cx.in_filter() || !(cx.is_marked(n) || returned()) {
        return;
    }
    // the variable whose property this sets
    let mut root = l;
    while matches!(
        root.kind(),
        "field_access" | "direct_field_access_expression"
    ) {
        let Some(o) = root.child_by_field_name("object") else {
            return;
        };
        root = o;
    }
    if root.kind() == "identifier"
        && cx.filter_parameter(text(root, cx.src))
        && !depends_on(cx, l, r)
    {
        v.push(at(
            n,
            "ParameterAssignmentInFilterClosure",
            "This sets the value instead of comparing it; was == meant?".into(),
        ));
    }
}

/// Whether a value assigned in a filter may differ from element to element, so that the
/// filter can work by it: `{ it.ok = check(it) }`. `{ it.name = 'a' && it.b }` can't be meant,
/// nor `{ it.name = x.name && it.b }`, which has the same property on both sides.
fn depends_on(cx: &Cx, set: Node, value: Node) -> bool {
    let mut x = unparen(value);
    let mut first = false;
    while x.kind() == "binary_expression" && matches!(operator(x), "&&" | "||") {
        let Some(l) = x.child_by_field_name("left") else {
            return true;
        };
        x = unparen(l);
        first = true;
    }
    if is_literal(x) && !has_interpolation(x) {
        return false;
    }
    let root = text(x, cx.src).split('.').next().unwrap_or("").trim();
    let property = |n: Node| {
        text(n, cx.src)
            .rsplit_once('.')
            .map(|(_, name)| name.trim_start_matches(['@', '&']).trim())
    };
    let same = property(x).is_some_and(|name| property(set) == Some(name));
    first && !same || !is_path(x) || cx.filter_parameter(root)
}

/// UnnecessarySelfAssignment, and LocaleSetDefault on `Locale.default = x`.
fn assigned(cx: &Cx, n: Node, l: Node, r: Node, v: &mut Vec<Violation>) {
    let left = text(l, cx.src);
    // `state.list = state.list` saves a change inside the list on Hubitat and SmartThings
    let saves = left
        .split_once('.')
        .is_some_and(|(of, _)| matches!(of, "state" | "atomicState") && !cx.is_variable(n, of));
    if is_path(l) && is_path(r) && left == text(r, cx.src) && !saves {
        // `f(x = x)`, written for `f(x: x)`, passes on the variable
        let argument = operator(n) == "="
            && l.kind() == "identifier"
            && cx.parent(n).is_some_and(|p| p.kind() == "argument_list")
            && !cx.has_comment(n.byte_range())
            && cx.is_variable(n, left);
        v.push(Violation {
            fix: argument.then(|| Edit {
                range: n.byte_range(),
                with: left.to_string(),
            }),
            ..at(
                n,
                "UnnecessarySelfAssignment",
                "This assigns the variable to itself; was `this.` or another name meant?".into(),
            )
        });
    }
    if matches!(left, "Locale.default" | "java.util.Locale.default") {
        v.push(at(n, "LocaleSetDefault", LOCALE.into()));
    }
}

/// UnnecessaryBooleanExpression on `&&` and `||`. A row of a Spock table (`1 || 2`) is a
/// statement of its own and isn't reported; CodeNarc does.
pub(super) fn binary(cx: &Cx, n: Node, v: &mut Vec<Violation>) {
    // the operands of a row are marked, for when the walk comes to them
    if cx.is_marked(n) || cx.statement(n).is_some() {
        for x in ["left", "right"] {
            if let Some(x) = n
                .child_by_field_name(x)
                .filter(|x| x.kind() == "binary_expression")
            {
                cx.mark(x);
            }
        }
        return;
    }
    if !matches!(operator(n), "&&" | "||") {
        return;
    }
    let constant = ["left", "right"].iter().any(|f| {
        n.child_by_field_name(f)
            .map(unparen)
            .is_some_and(|x| is_literal(x) || matches!(x.kind(), "list_literal" | "map_literal"))
    });
    if !constant {
        return;
    }
    v.push(at(
        n,
        "UnnecessaryBooleanExpression",
        "A constant decides this, or does nothing; is a comparison missing?".into(),
    ));
}

/// Marks the arguments that `unary` leaves alone.
pub(super) fn arguments_of(cx: &Cx, n: Node) {
    for a in arguments(n) {
        // `!null as Runnable` picks the method to match
        let of = a
            .child_by_field_name("value")
            .filter(|_| a.kind() == "cast_expression");
        let a = of.unwrap_or(a);
        if a.kind() == "unary_expression" {
            cx.mark(a);
        }
    }
}

/// MultipleUnaryOperators, and UnnecessaryBooleanExpression on `!`. Not `~-x` and `-~x`, which
/// are x - 1 and x + 1, and not `f(!null)`, which is how a Spock interaction says that an
/// argument is something else.
pub(super) fn unary(cx: &Cx, n: Node, v: &mut Vec<Violation>) {
    let Some(x) = n.child_by_field_name("operand") else {
        return;
    };
    let outer = operator(n);
    if x.kind() == "unary_expression"
        && !matches!((outer, operator(x)), ("!", "!") | ("~", "-") | ("-", "~"))
    {
        v.push(at(
            n,
            "MultipleUnaryOperators",
            format!("{outer}{} is one operator too many", operator(x)),
        ));
    }
    let x = unparen(x);
    if outer == "!"
        && (is_literal(x) || matches!(x.kind(), "list_literal" | "map_literal"))
        && !cx.is_marked(n)
    {
        v.push(at(
            n,
            "UnnecessaryBooleanExpression",
            "This is always the same; write true or false".into(),
        ));
    }
}

/// LongLiteralWithLowerCaseL. CodeNarc looks only at a literal at the end of a line.
pub(super) fn number(cx: &Cx, n: Node, v: &mut Vec<Violation>) {
    if let Some(digits) = text(n, cx.src).strip_suffix('l') {
        v.push(Violation {
            // the whole literal: `--fix` compares the tokens outside an edit
            fix: Some(Edit {
                range: n.byte_range(),
                with: format!("{digits}L"),
            }),
            ..at(
                n,
                "LongLiteralWithLowerCaseL",
                "The l is easily read as a 1; write L".into(),
            )
        });
    }
}

/// GStringAsMapKey.
pub(super) fn entry(n: Node, v: &mut Vec<Violation>) {
    if let Some(k) = n
        .child_by_field_name("key")
        .filter(|k| unparen(*k).kind() == "string_literal" && has_interpolation(unparen(*k)))
    {
        v.push(at(
            k,
            "GStringAsMapKey",
            "A String never finds this key, which is a GString; add .toString()".into(),
        ));
    }
}

/// DateFormatWeekYear. A pattern with `YYYY`, `MM` and `dd` is one of Java's wherever it is:
/// others, such as Oracle's or Moment's, write the day `DD`. One without a day must be passed
/// to a method that takes Java's. Joda-Time's `Y` is the year of the era.
pub(super) fn week_year(cx: &Cx, n: Node, v: &mut Vec<Violation>) {
    let raw = text(n, cx.src);
    if !raw.contains("YY") || has_interpolation(n) || cx.src.contains("org.joda.time") {
        return;
    }
    let mut letters = String::new();
    // between single quotes is text, such as the `T` in `yyyy-MM-dd'T'HH:mm`
    for (i, part) in raw
        .trim_matches(['"', '\'', '/', '$'])
        .split('\'')
        .enumerate()
    {
        if i % 2 == 0 {
            letters.extend(
                part.trim_end_matches('\\')
                    .chars()
                    .filter(|c| c.is_alphabetic()),
            );
        }
    }
    let has = |c: char| letters.contains(c);
    if !letters
        .chars()
        .all(|c| "GyYMLdDEaHhKkmsSnXxzZV".contains(c))
    {
        return;
    }
    if (has('M') && has('d')) || takes_pattern(cx, n) {
        v.push(at(
            n,
            "DateFormatWeekYear",
            "YYYY is the year of the week, which can be another around New Year; write yyyy".into(),
        ));
    }
}

/// Whether `n` is the first argument of a call that takes a date pattern of Java's.
fn takes_pattern(cx: &Cx, n: Node) -> bool {
    let Some(call) = cx
        .parent(n)
        .filter(|p| p.kind() == "argument_list" && named(*p).first() == Some(&n))
        .and_then(|p| cx.parent(p))
    else {
        return false;
    };
    if call.kind() == "object_creation_expression" {
        return call
            .child_by_field_name("type")
            .is_some_and(|t| cx.is_jdk(&type_name(cx.src, t), "java.text", "SimpleDateFormat"));
    }
    let Some(f) = call.child_by_field_name("function") else {
        return false;
    };
    let name = f
        .child_by_field_name("field")
        .or_else(|| f.child_by_field_name("property"));
    name.is_some_and(|m| matches!(text(m, cx.src), "format" | "ofPattern" | "appendPattern"))
        // `String.format('YY', a)`
        && f.child_by_field_name("object")
            .is_none_or(|o| text(o, cx.src) != "String")
}

/// GStringExpressionWithinString. CodeNarc also reports `"\${x}"`, where the escape shows it
/// is meant; groovyfmt doesn't.
pub(super) fn string(cx: &Cx, n: Node, v: &mut Vec<Violation>) {
    let t = text(n, cx.src);
    if t.starts_with('\'')
        && t.find("${")
            .is_some_and(|i| t[i..].lines().next().is_some_and(|l| l.contains('}')))
        && !cx.in_annotation()
    {
        v.push(at(
            n,
            "GStringExpressionWithinString",
            "Single quotes don't interpolate ${...}; use double quotes".into(),
        ));
    }
}

/// ConfusingMultipleReturns: a declaration of several variables on one line of which the last
/// is set, and for fields none of the others. One with a type, `int i, n = 0`, can't be a slip
/// for `def (a, b) = [1, 2]`.
pub(super) fn declaration(cx: &Cx, n: Node, v: &mut Vec<Violation>) {
    let all = variables(n);
    let Some((last, before)) = all.split_last().filter(|(_, b)| !b.is_empty()) else {
        return;
    };
    if last.1.is_none()
        || n.child_by_field_name("type").is_some()
        || before[0].0.start_position().row != last.0.start_position().row
        || (n.kind() == "field_declaration" && before.iter().any(|(_, value)| value.is_some()))
    {
        return;
    }
    for (d, _) in before.iter().filter(|(_, value)| value.is_none()) {
        v.push(at(
            *d,
            "ConfusingMultipleReturns",
            format!(
                "{} isn't set here: only the last variable is",
                quoted(text(*d, cx.src))
            ),
        ));
    }
}

/// ImportFromSunPackages.
pub(super) fn import(cx: &Cx, n: Node, v: &mut Vec<Violation>) {
    let name = import_name(n, cx.src).0;
    if name.starts_with("sun.") && !import_has(n, "static") {
        v.push(at(
            n,
            "ImportFromSunPackages",
            format!(
                "{name} is internal to one JDK; use a public class",
                name = quoted(&name)
            ),
        ));
    }
}

/// HashtableIsObsolete and VectorIsObsolete: every place that names the class as a type, a
/// `new` included, or imports it.
pub(super) fn obsolete(cx: &Cx, leaves: &[Node], v: &mut Vec<Violation>) {
    let wanted: Vec<(&str, &'static str, &str)> = [
        (
            "Hashtable",
            "HashtableIsObsolete",
            "a HashMap, or a ConcurrentHashMap",
        ),
        ("Vector", "VectorIsObsolete", "an ArrayList"),
    ]
    .into_iter()
    .filter(|(name, _, _)| cx.src.contains(name) && cx.is_jdk(name, "java.util", name))
    .collect();
    if wanted.is_empty() {
        return;
    }
    for n in leaves.iter().filter(|n| n.kind() == "type_identifier") {
        let t = text(*n, cx.src);
        for (name, rule, instead) in &wanted {
            if t == *name {
                v.push(at(
                    *n,
                    rule,
                    format!(
                        "{name} locks on every call; use {instead}",
                        name = quoted(name)
                    ),
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::lint::lint;
    use crate::lint::themes::tests::{lines, lines_in};
    use crate::lint::unnecessary::tests::{fixes, reports_only};

    #[test]
    fn calls() {
        let src = "Boolean.getBoolean('a')\nx.getBoolean('a')\nClass.forName('a')\nClass.forName('a', true, b)\nxs.collectAll { it }\ncollectAll { it }\nxs.collectAll(ys) { it }\nSystem.gc()\nRuntime.runtime.gc()\nRuntime.getRuntime().gc()\nx.gc()\nSystem.runFinalization()\nLocale.setDefault(l)\nLocale.default = l\nLocale.setDefault(a, b)\nxs.containsAll(xs)\na.xs.retainAll(a.xs)\nxs.containsAll(ys)\nf().containsAll(f())\n";
        for (rule, at) in [
            ("BooleanGetBoolean", vec![1]),
            ("ClassForName", vec![3, 4]),
            ("CollectAllIsDeprecated", vec![5, 7]),
            ("ExplicitGarbageCollection", vec![8, 9, 10, 12]),
            ("LocaleSetDefault", vec![13, 14, 15]),
            ("UnnecessaryCollectionCall", vec![16, 17]),
        ] {
            assert_eq!(lines(src, rule), at, "{rule}");
        }
    }

    #[test]
    fn a_collection_with_itself() {
        let src = "assert xs.containsAll(xs)\n";
        let rule = "UnnecessaryCollectionCall";
        assert_eq!(lines(src, rule), [1]);
        assert_eq!(lines_in("MyListTest.groovy", src, rule), []);
    }

    #[test]
    fn collect_all_of_the_file_itself() {
        let found = |src: &str| lines(src, "CollectAllIsDeprecated");
        assert_eq!(found("xs.collectAll(names)\n"), []);
        let class = "class A { int collectAll(Closure c) { 1 } }\n";
        assert_eq!(found(&format!("{class}new A().collectAll {{ it }}\n")), []);
    }

    #[test]
    fn windows_paths() {
        let src = "new File('a\\\\b')\nnew File(\"C:\\\\a$b\")\nnew File('a/b')\nnew File(d, 'a\\\\b')\nnew File(/C:\\a/)\nf('a\\\\b')\nnew File(\"a/$b\\\\c\")\nnew File('C:/a')\nnew File('a\\tb')\n";
        assert_eq!(
            lines(src, "HardCodedWindowsFileSeparator"),
            vec![1, 2, 4, 5]
        );
        assert_eq!(lines(src, "HardCodedWindowsRootDirectory"), vec![2, 5]);
    }

    #[test]
    fn assignments() {
        let src = "x = x\na.b = a.b\nthis.x = x\nx = y\na[0] = a[0]\nxs.findAll { it = 1 }\nxs.find { it.a.b = 1 }\nxs.any { x -> x.a = 1 }\nxs.each { it.a = 1 }\nxs.any { x -> y.a = 1 }\nxs.any { it.xs.each { it.a = 1 } }\nxs.any { x -> x.ys.each { x.a = 1 } }\nxs.any { it.a == 1 }\nx += x\nxs.find { it.@a = 1 && it.b }\nxs.filter { it.a = 1 }\n";
        assert_eq!(lines(src, "UnnecessarySelfAssignment"), vec![1, 2]);
        let saved = "state.a = state.a\natomicState.a.b = atomicState.a.b\nstate = state\ndef f(state) {\n    state.a = state.a\n}\n";
        assert_eq!(lines(saved, "UnnecessarySelfAssignment"), vec![3, 5]);
        assert_eq!(
            lines(src, "ParameterAssignmentInFilterClosure"),
            vec![6, 7, 8, 15]
        );
        let found = |closure: &str| {
            let src = format!("def r = xs.find {closure}\n");
            lines(&src, "ParameterAssignmentInFilterClosure").len()
        };
        for closure in [
            "{ it.a = 'b' }",
            "{ x -> f(x); x.a = 'b' // c\n }",
            "{ if (it.b) return it.a = 1; false }",
            "{ it.owner = owner }",
            "{ it.@a = 'b' && it.c == d }",
            "{ it.a = b.a && it.c == b.c }",
            "{ x -> x.@a = b.c.a || x.d }",
        ] {
            assert_eq!(found(closure), 1, "{closure}");
        }
        for closure in [
            // the answer is another
            "{ it = it.role; it == 'admin' }",
            "{ u -> u.seen = true; u.role == 'admin' }",
            "{ u -> if (!u.role) { u.role = 'none' }; u.role == 'admin' }",
            "{ u -> (u.match = u.role =~ /x/) && u.match.find() }",
            "{ u -> u.xs.each { u.a = 1 } }",
            "{ u -> u.xs.each { return u.a = 1 } }",
            // it depends on the element
            "{ it.ok = check(it) }",
            "{ it.big = it.size > 3 }",
            "{ it.copy = it.name }",
            "{ it.label = \"$it.name\" }",
            "{ it.ok = enabled && it.ready }",
            // not the closure's parameter
            "{ x -> it.a = 1 }",
            "{ -> it.a = 1 }",
        ] {
            assert_eq!(found(closure), 0, "{closure}");
        }
        // a named argument was meant, but the call gets the variable's value
        let of = |arg: &str| format!("def f(x) {{\n    g({arg})\n}}\n");
        let rule = "UnnecessarySelfAssignment";
        fixes(rule, &[(&of("1, x = x"), &of("1, x"))]);
        reports_only(
            rule,
            &[
                &of("y = y"),
                &of("a.x = a.x"),
                &of("[x = x]"),
                &of("x = /* why */ x"),
            ],
        );
    }

    #[test]
    fn boolean_expressions() {
        let src = "if (a || true) { f() }\nx = a && 'b'\nx = !1\nx = a || b\nx = a ?: 1\nx = a == 'b' || 'c'\n1 || 2\na | b || 'c'\nx = a || \"$b\"\nx = a && [1]\nx = !!a\nx = -+a\nx = ~+a\nx = -a\nx = -(-a)\nx = ~-a\n1 * f(!null)\n";
        assert_eq!(
            lines(src, "UnnecessaryBooleanExpression"),
            vec![1, 2, 3, 6, 10]
        );
        assert_eq!(lines(src, "MultipleUnaryOperators"), vec![12, 13]);
        let src = "1 * f(!null as Runnable, !null)\nx = !null as Runnable\n";
        assert_eq!(lines(src, "UnnecessaryBooleanExpression"), vec![2]);
    }

    #[test]
    fn literals() {
        let src = "x = 1l\nx = [2l, 3L, 0x1]\nx = 1.0\nx = [\"$a\": 1, (\"$b\"): 2, 'c': 3]\nf(\"$a\": 1)\nx = 'a ${b}'\nx = '''a\n${b}'''\nx = \"\\${b}\"\n@V('${a}') def y = '$b'\n@V(['${a}']) class A { def b = '${c}' }\n";
        assert_eq!(lines(src, "LongLiteralWithLowerCaseL"), vec![1, 2]);
        assert_eq!(lines(src, "GStringAsMapKey"), vec![4, 4, 5]);
        assert_eq!(lines(src, "GStringExpressionWithinString"), vec![6, 7, 11]);
        let v = lint("f(1l + 2)\n").unwrap();
        let fix = v[0].fix.clone().unwrap();
        assert_eq!((fix.range, fix.with.as_str()), (2..4, "1L"));
    }

    #[test]
    fn week_years() {
        let src = "d.format('YYYY-MM-dd') //!
def p = a ? 'MMdd' : \"YYYYMMdd\" //!
DAYS(of('YYYYMMddHHmmssSSS')) //!
d.format(\"YYYY-MM-dd'T'HH:mm:ssX\") //!
d.format('YYYY-MM-dd\\'T\\'HH:mm') //!
new SimpleDateFormat('YYYY/MM') //!
DateTimeFormatter.ofPattern('MMM YYYY', Locale.US) //!
d?.format('YYYY', zone) //!
@JsonFormat(pattern = 'dd.MM.YYYY') def e //!
d.format('yyyy-MM-dd')
d.format(\"YYYY-'W'ww\")
d.format('YYYY-ww-dd')
to_date(x, 'YYYY-MM-DD')
new SimpleDateFormat('YYYYMMDDHHmm') //!
final P = 'DD/MM/YYYY HH:mm:ss'
def q = 'YYYY-MM'
def s = 'Use YYYY-MM-dd'
d.format(\"YYYY-MM-dd $a\")
String.format('YY', a)
f('YYYY')
'YY'.format(a)
";
        let expected: Vec<usize> = src
            .lines()
            .enumerate()
            .filter(|(_, l)| l.ends_with("//!"))
            .map(|(i, _)| i + 1)
            .collect();
        assert_eq!(lines(src, "DateFormatWeekYear"), expected);
        let joda =
            "import org.joda.time.format.DateTimeFormat\nDateTimeFormat.forPattern('YYYY-MM-dd')\n";
        assert_eq!(lines(joda, "DateFormatWeekYear"), []);
    }

    #[test]
    fn declarations_of_several() {
        let src = "def a, b = 1\ndef c = 1, d = 2\ndef e, f\ndef g,\n  h = 1\nclass A {\n  def i, j = 1\n  def k = 1, l, m = 2\n  int p, q = 1\n}\ndef (n, o) = [1, 2]\n";
        assert_eq!(lines(src, "ConfusingMultipleReturns"), vec![1, 7]);
        // names that have no declarator of their own (#426)
        let src = "final a, b = 1\nFoo c, d = 1\nint e, f\n";
        assert_eq!(lines(src, "ConfusingMultipleReturns"), vec![1]);
        let src = "def a = 1, b, c = 2\nObject h = 1, i, j = 2\ndef d = 1, e = 2\ndef f = 1, g\n";
        assert_eq!(lines(src, "ConfusingMultipleReturns"), vec![1]);
    }

    #[test]
    fn discarded_values() {
        let src = "def f() {\n  new A()\n  new String[1]\n  g(new A())\n  def x = new A()\n  xs.each { new A() }\n  new A().g()\n  new A()\n}\nx =\n  new A()\nnew A()\nh()\n";
        assert_eq!(lines(src, "UnusedObject"), vec![2, 12]);
        assert_eq!(lines(src, "UnusedArray"), vec![3]);
        // the body of an `if` or a loop, the last of a `case` or before a script's methods
        let src = "if (a) new A()\nif (a) new A()\nelse new A()\nwhile (a) new A()\nswitch (a) {\n  case 1: new A()\n  case 2:\n    new A() // b\n    /* } */\n    c()\n}\nnew A()\nvoid m() { }\n";
        assert_eq!(lines(src, "UnusedObject"), vec![8]);
        let src = "new A()\ndefault_a()\n";
        assert_eq!(lines(src, "UnusedObject"), vec![1]);
        assert_eq!(lines_in("ATest.groovy", src, "UnusedObject"), vec![]);
        // a script's last statement, before its methods
        assert_eq!(lines("new A()\ndef f() { 1 }\n", "UnusedObject"), vec![]);
        // is the text valid?
        let src = "try {\n  new A(b)\n  c()\n} catch (e) {\n  new A(b)\n  c()\n}\ntry {\n  new A(b)\n  c()\n} finally {\n  d()\n}\ntry {\n  if (b) {\n    new A(b)\n    c()\n  }\n} catch (e) { }\n";
        assert_eq!(lines(src, "UnusedObject"), vec![5, 9, 16]);
        // a `Node` adds itself to its parent, if it gets one
        let src = "new Node(a, 'b', [c: 1])\nnew groovy.util.Node(a, 'b')\nnew Node(null, 'b')\nnew d.Node(a, 'b')\nh()\n";
        assert_eq!(lines(src, "UnusedObject"), vec![3, 4]);
        let src = "import d.Node\nnew Node(a, 'b')\nh()\n";
        assert_eq!(lines(src, "UnusedObject"), vec![2]);
        for (src, at) in [
            ("def f() {\n  new int[3]\n  g()\n}\n", vec![2]),
            ("def f() {\n  new int[]{1, a}\n  g()\n}\n", vec![2]),
            ("new int[3]\nbreaks()\n", vec![1]),
            ("new int[3]\na ? b : c\n", vec![1]),
            // what a `switch` returns
            (
                "def f(n) {\n  switch (n) {\n    case 0:\n      new String[0]\n      break\n    default:\n      new String[1]\n  }\n}\n",
                vec![],
            ),
            // the last of a Spock block, and of a script
            (
                "def f() {\n  when:\n  new int[1]\n  then:\n  thrown(A)\n}\n",
                vec![],
            ),
            ("new int[1]\n@interface A { }\n", vec![]),
            // it may be there to fail, or to call something
            (
                "def f() {\n  try {\n    new int[n]\n    g()\n  } catch (e) { }\n}\n",
                vec![],
            ),
            ("new int[-1]\nfail()\n", vec![]),
            ("new byte[2147483647]\nfail()\n", vec![]),
            ("new int[]{f()}\ng()\n", vec![]),
        ] {
            assert_eq!(lines(src, "UnusedArray"), at, "{src}");
        }
    }

    #[test]
    fn classes_by_name() {
        let src = "import sun.misc.Unsafe\nimport sun.a.*\nimport com.sun.b.C\nHashtable a = new Hashtable<String, String>()\nVector b = null\ndef c = x as Vector\ndef Vector = 1\nnew SimpleDateFormat('y')\nnew java.text.SimpleDateFormat('y', l)\n";
        assert_eq!(lines(src, "ImportFromSunPackages"), vec![1, 2]);
        assert_eq!(lines(src, "HashtableIsObsolete"), vec![4, 4]);
        assert_eq!(lines(src, "VectorIsObsolete"), vec![5, 6]);
        assert_eq!(lines(src, "SimpleDateFormatMissingLocale"), vec![8]);
        let src = "import org.apache.spark.Vector\nVector b = null\n";
        assert_eq!(lines(src, "VectorIsObsolete"), vec![]);
    }
}
