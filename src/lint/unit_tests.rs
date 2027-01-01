//! The rules of CodeNarc's `junit` ruleset on how tests are written, all off by default:
//! assertions that say less than they could, `setUp()` and `tearDown()`, and tests that depend
//! on one another. JUnitLostTest is in `junit`, and the rules on what a test class shows to
//! others are in `avoided` and `style`.
//!
//! None has a fix. Another assertion takes other types (`assertFalse(x)` fails where `!x` works
//! for a list), may not be imported, and reports a failure in another way; and a subclass, or
//! JUnit itself, sees what a method declares.

use super::ast::{annotations, has_modifier, operator, params, unparen};
use super::avoided::is_public;
use super::options::{Opt, Preset, RuleOptions};
use super::themes::{Cx, arguments, block_statements, called, is_type, members, name_of};
use super::themes::{LONGEST_NAME, is_function, named_types, type_name};
use super::{Rule, Violation, at, has_interpolation, import_has, import_name, quoted};
use crate::text;
use std::cell::OnceCell;
use std::collections::HashMap;
use tree_sitter::Node;

pub(super) const RULES: &[Rule] = &[
    // JUnit tests (src/lint/unit_tests.rs)
    Rule {
        name: "ChainedTest",
        default: false,
        description: "a call of a method `test...()` without arguments, on nothing or on `this`, in a test class; not of one that the file declares and that can't be a test, nor one whose result is used",
        why: "A test that calls another fails with it, and runs it a second time. What they share can be a method that isn't a test.",
        bad: "class CartTest {\n    void testAdd() {\n        assert cart.add('a')\n    }\n\n    void testRemove() {\n        testAdd()\n        assert cart.remove('a')\n    }\n}",
        good: "class CartTest {\n    void testAdd() {\n        assert cart.add('a')\n    }\n\n    void testRemove() {\n        cart.add('a')\n        assert cart.remove('a')\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "CoupledTestCase",
        default: false,
        description: "a method called on another class named `...Test`, or a `new` one, in a test class",
        why: "A change to one test then breaks another. Code that two tests need can be in a class of its own.",
        bad: "class CartTest {\n    void testTotal() {\n        assert OrderTest.sample().total == 3\n    }\n}",
        good: "class CartTest {\n    void testTotal() {\n        assert Samples.order().total == 3\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "JUnitAssertAlwaysFails",
        default: false,
        description: "`assertTrue`, `assertFalse`, `assertNull` or `assertNotNull` on a literal that it always fails for, in a test class",
        why: "`fail('why')` does the same and says what is wrong.",
        bad: "class CartTest {\n    void testTotal() {\n        assertTrue('no total yet', false)\n    }\n}",
        good: "class CartTest {\n    void testTotal() {\n        fail('no total yet')\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "JUnitAssertAlwaysSucceeds",
        default: false,
        description: "`assertTrue`, `assertFalse`, `assertNull` or `assertNotNull` on a literal that it never fails for, in a test class",
        why: "It checks nothing, while the test looks as if it did.",
        bad: "class CartTest {\n    void testAdd() {\n        cart.add('a')\n        assertTrue(true)\n    }\n}",
        good: "class CartTest {\n    void testAdd() {\n        cart.add('a')\n        assertTrue(cart.contains('a'))\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "JUnitAssertEqualsConstantActualValue",
        default: false,
        description: "JUnit's `assertEquals` with a constant as the actual value, in a file named `...Test.groovy`, `...Tests.groovy`, `...TestCase.groovy` or `...Spec.groovy` that imports it from JUnit 4 or 5",
        why: "The expected value comes first. The other way round, a failure reports the wrong one of the two as expected.",
        bad: "import static org.junit.Assert.assertEquals\n\nassertEquals(cart.total, 3)",
        good: "import static org.junit.Assert.assertEquals\n\nassertEquals(3, cart.total)",
        fixable: false,
    },
    Rule {
        name: "JUnitFailWithoutMessage",
        default: false,
        description: "`fail()` or `Assert.fail()` without a message, in a test class",
        why: "The report of the failure then has only a line number.",
        bad: "class CartTest {\n    void testAdd() {\n        if (cart.empty) {\n            fail()\n        }\n    }\n}",
        good: "class CartTest {\n    void testAdd() {\n        if (cart.empty) {\n            fail('nothing was added')\n        }\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "JUnitPublicField",
        default: false,
        description: "a field marked `public` in a test class; not one with `@Rule` or `@ClassRule`",
        why: "Nothing outside a test class reads its fields.",
        bad: "class CartTest {\n    public int count = 3\n}",
        good: "class CartTest {\n    private int count = 3\n}",
        fixable: false,
    },
    Rule {
        name: "JUnitSetUpCallsSuper",
        default: false,
        description: "a `setUp()` without `super.setUp()` in it, in a test class that extends another; not one marked `@Before`, `@BeforeEach`, `@BeforeClass` or `@BeforeAll`",
        why: "It takes the place of the parent's `setUp()`, which then never runs.",
        bad: "class CartTest extends ShopTestCase {\n    void setUp() {\n        cart = new Cart()\n    }\n}",
        good: "class CartTest extends ShopTestCase {\n    void setUp() {\n        super.setUp()\n        cart = new Cart()\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "JUnitStyleAssertions",
        default: false,
        description: "`assertTrue`, `assertFalse`, `assertNull`, `assertNotNull` or `assertEquals`, called on nothing, `this` or `Assert`, in a test class",
        why: "When Groovy's `assert` fails, it shows the value of every part of the expression.",
        bad: "class CartTest {\n    void testTotal() {\n        assertEquals(3, cart.total)\n    }\n}",
        good: "class CartTest {\n    void testTotal() {\n        assert cart.total == 3\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "JUnitTearDownCallsSuper",
        default: false,
        description: "a `tearDown()` without `super.tearDown()` in it, in a test class that extends another; not one marked `@After`, `@AfterEach`, `@AfterClass` or `@AfterAll`",
        why: "It takes the place of the parent's `tearDown()`, which then never runs.",
        bad: "class CartTest extends ShopTestCase {\n    void tearDown() {\n        cart.clear()\n    }\n}",
        good: "class CartTest extends ShopTestCase {\n    void tearDown() {\n        cart.clear()\n        super.tearDown()\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "JUnitUnnecessarySetUp",
        default: false,
        description: "a `setUp()` that only calls `super.setUp()`, in a test class; not one marked `@Before` or the like",
        why: "Without it, JUnit calls the parent's method all the same.",
        bad: "class CartTest extends ShopTestCase {\n    void setUp() {\n        super.setUp()\n    }\n}",
        good: "class CartTest extends ShopTestCase {\n}",
        fixable: false,
    },
    Rule {
        name: "JUnitUnnecessaryTearDown",
        default: false,
        description: "a `tearDown()` that only calls `super.tearDown()`, in a test class; not one marked `@After` or the like",
        why: "Without it, JUnit calls the parent's method all the same.",
        bad: "class CartTest extends ShopTestCase {\n    void tearDown() {\n        super.tearDown()\n    }\n}",
        good: "class CartTest extends ShopTestCase {\n}",
        fixable: false,
    },
    Rule {
        name: "JUnitUnnecessaryThrowsException",
        default: false,
        description: "a `throws` on a public `void` method without parameters that is named `test...`, `setUp` or `tearDown`, or marked `@Test`, `@Before`, `@After`, `@BeforeClass`, `@AfterClass` or `@Ignore`, in a test class",
        why: "Groovy doesn't ask a method to declare what it throws, and JUnit doesn't read it.",
        bad: "class CartTest {\n    void testTotal() throws Exception {\n        assert cart.total == 3\n    }\n}",
        good: "class CartTest {\n    void testTotal() {\n        assert cart.total == 3\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "SpockIgnoreRestUsed",
        default: false,
        description: "a method marked `@IgnoreRest` in a class whose parent the option `specificationSuperclassNames` names (`*Specification`), or that `specificationClassNames` names",
        why: "Spock then runs no other feature of the class. That helps while you work on one, and hides the others once it is committed.",
        bad: "class CartSpec extends Specification {\n    @IgnoreRest\n    def 'adds'() {\n        expect:\n        cart.add('a')\n    }\n}",
        good: "class CartSpec extends Specification {\n    def 'adds'() {\n        expect:\n        cart.add('a')\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "UseAssertEqualsInsteadOfAssertTrue",
        default: false,
        description: "`assertTrue(a == b)` or `assertFalse(a != b)`, in a test class",
        why: "`assertEquals(a, b)` reports both values when it fails.",
        bad: "class CartTest {\n    void testTotal() {\n        assertTrue(cart.total == 3)\n    }\n}",
        good: "class CartTest {\n    void testTotal() {\n        assertEquals(3, cart.total)\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "UseAssertFalseInsteadOfNegation",
        default: false,
        description: "`assertTrue(!a)`, in a test class",
        why: "`assertFalse(a)` says the same without the `!`, which is easy to miss.",
        bad: "class CartTest {\n    void testAdd() {\n        assertTrue(!cart.isEmpty())\n    }\n}",
        good: "class CartTest {\n    void testAdd() {\n        assertFalse(cart.isEmpty())\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "UseAssertNullInsteadOfAssertEquals",
        default: false,
        description: "`assertEquals` with `null` as one of its two values, in a test class",
        why: "`assertNull(a)` says it in fewer words.",
        bad: "class CartTest {\n    void testOwner() {\n        assertEquals(null, cart.owner)\n    }\n}",
        good: "class CartTest {\n    void testOwner() {\n        assertNull(cart.owner)\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "UseAssertSameInsteadOfAssertTrue",
        default: false,
        description: "`assertTrue(a.is(b))` or `assertFalse(a.is(b))`, in a test class",
        why: "`assertSame(a, b)` and `assertNotSame(a, b)` report the values when they fail.",
        bad: "class CartTest {\n    void testOwner() {\n        assertTrue(cart.owner.is(user))\n    }\n}",
        good: "class CartTest {\n    void testOwner() {\n        assertSame(user, cart.owner)\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "UseAssertTrueInsteadOfAssertEquals",
        default: false,
        description: "`assertEquals` with `true` or `false` as one of its two values, in a test class; with the option `checkAssertStatements`, also `assert a == true`",
        why: "`assertTrue(a)` and `assertFalse(a)` say it in fewer words.",
        bad: "class CartTest {\n    void testAdd() {\n        assertEquals(true, cart.add('a'))\n    }\n}",
        good: "class CartTest {\n    void testAdd() {\n        assertTrue(cart.add('a'))\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "UseAssertTrueInsteadOfNegation",
        default: false,
        description: "`assertFalse(!a)`, in a test class",
        why: "`assertTrue(a)` says the same without a double negative.",
        bad: "class CartTest {\n    void testAdd() {\n        assertFalse(!cart.contains('a'))\n    }\n}",
        good: "class CartTest {\n    void testAdd() {\n        assertTrue(cart.contains('a'))\n    }\n}",
        fixable: false,
    },
];

pub(super) const OPTIONS: &[RuleOptions] = &[
    RuleOptions {
        rule: "SpockIgnoreRestUsed",
        options: &[
            Opt {
                name: "specificationClassNames",
                default: Preset::Names(""),
                about: "classes to look at whatever they extend, with or without the package",
            },
            Opt {
                name: "specificationSuperclassNames",
                default: Preset::Names("*Specification"),
                about: "the classes that those to look at extend, as the file writes them",
            },
        ],
    },
    RuleOptions {
        rule: "UseAssertTrueInsteadOfAssertEquals",
        options: &[Opt {
            name: "checkAssertStatements",
            default: Preset::Bool(false),
            about: "also report `assert x == true` and `assert x == false`",
        }],
    },
];

/// What the rules here know about the file.
#[derive(Default)]
pub(super) struct Facts {
    /// Where `super.setUp()` and `super.tearDown()` are called, in order.
    set_ups: OnceCell<Vec<usize>>,
    tear_downs: OnceCell<Vec<usize>>,
    /// The methods of JUnit's assertion classes that a static import names, `*` for all, and
    /// the simple names of the classes themselves: whether each is JUnit 5's.
    methods: OnceCell<HashMap<String, bool>>,
    classes: OnceCell<HashMap<String, bool>>,
    package: OnceCell<String>,
    /// Where each class starts and ends, by its name and in order.
    places: OnceCell<HashMap<String, Vec<(usize, usize)>>>,
    /// The names of the file's methods `test...`: whether one of that name can be a test.
    tests: OnceCell<HashMap<String, bool>>,
}

const JUNIT_4: &str = "org.junit.Assert";
const JUNIT_5: &str = "org.junit.jupiter.api.Assertions";

/// Every rule here, on one node.
pub(super) fn node<'t>(cx: &Cx<'t, '_>, kind: &str, n: Node<'t>, v: &mut Vec<Violation>) {
    match kind {
        "method_invocation" | "command_chain" => call(cx, n, v),
        "object_creation_expression" => new(cx, n, v),
        "assert_statement" => assertion(cx, n, v),
        k if is_type(k) => class(cx, n, v),
        _ => {}
    }
}

fn is_test_name(class: &str) -> bool {
    ["Test", "Tests", "TestCase", "Spec"]
        .iter()
        .any(|e| class.ends_with(e))
}

/// Whether `rule` looks at a class: one with the name of a test, unless the config says which.
/// Those it says are sorted out from the reports (`Options::scope`).
fn looks_at(cx: &Cx, rule: &'static str, is_test: bool) -> bool {
    is_test || cx.options.is_set(rule, "applyToClassNames")
}

/// Whether the node is in a class with the name of a test. A script is none, whatever its file
/// is called.
fn in_test(cx: &Cx) -> bool {
    let class = cx.classes().next();
    class.is_some_and(|c| is_type(c.kind()) && is_test_name(name_of(cx.src, c)))
}

fn call<'t>(cx: &Cx<'t, '_>, n: Node<'t>, v: &mut Vec<Violation>) {
    let src = cx.src;
    let Some((on, name)) = called(src, n) else {
        if let Some(name) = quoted_name(src, n).filter(|q| q.starts_with("test")) {
            chained(cx, n, name, v);
        }
        return;
    };
    let on_assert = match on {
        None => false,
        Some(o) => match text(o, src) {
            "this" => false,
            "Assert" => true,
            _ => {
                coupled(cx, n, o, v);
                equals_constant(cx, n, on, name, v);
                return;
            }
        },
    };
    if name.starts_with("test") && !on_assert {
        chained(cx, n, name, v);
        return;
    }
    let one = matches!(
        name,
        "assertTrue" | "assertFalse" | "assertNull" | "assertNotNull"
    );
    if !one && !matches!(name, "assertEquals" | "fail") {
        return;
    }
    equals_constant(cx, n, on, name, v);
    // a method of the file is no assertion of JUnit
    if !on_assert && cx.has_method(name) {
        return;
    }
    let is_test = in_test(cx);
    let mut report = |rule, message: String| {
        if looks_at(cx, rule, is_test) {
            v.push(at(n, rule, message));
        }
    };
    let args = arguments(n);
    if name == "fail" {
        if args.is_empty() {
            report(
                "JUnitFailWithoutMessage",
                "Say why this fails: fail('...')".into(),
            );
        }
        return;
    }
    let named = |a: &Node| matches!(a.kind(), "named_argument" | "map_entry");
    let wanted = if one { 1 } else { 2 };
    if !(wanted..=wanted + 1).contains(&args.len()) || args.iter().any(named) {
        return;
    }
    report(
        "JUnitStyleAssertions",
        format!("Write this {name} as an assert statement"),
    );
    let values = values(cx, name, &args, wanted, on.is_none());
    if !one {
        if on_assert {
            return;
        }
        if values.iter().any(|x| x.kind() == "null_literal") {
            report(
                "UseAssertNullInsteadOfAssertEquals",
                "Write this as assertNull(...)".into(),
            );
        }
        if let Some(b) = values.iter().find_map(|x| boolean(src, *x)) {
            let better = if b { "assertTrue" } else { "assertFalse" };
            report(
                "UseAssertTrueInsteadOfAssertEquals",
                format!("Write this as {better}(...)"),
            );
        }
        return;
    }
    let value = values[0];
    if !on_assert && let Some(x) = literal(src, value) {
        let passes = match name {
            "assertTrue" => x.is_true(),
            "assertFalse" => x.is_true().map(|t| !t),
            "assertNull" => Some(x == Literal::Null),
            _ => Some(x != Literal::Null),
        };
        match passes {
            Some(true) => report(
                "JUnitAssertAlwaysSucceeds",
                format!("This {name} never fails, so it checks nothing"),
            ),
            Some(false) => report(
                "JUnitAssertAlwaysFails",
                format!("This {name} always fails; call fail('...') instead"),
            ),
            None => {}
        }
    }
    if matches!(name, "assertNull" | "assertNotNull") {
        return;
    }
    let wants_true = name == "assertTrue";
    if value.kind() == "unary_expression" && operator(value) == "!" {
        let (rule, better) = if wants_true {
            ("UseAssertFalseInsteadOfNegation", "assertFalse")
        } else {
            ("UseAssertTrueInsteadOfNegation", "assertTrue")
        };
        report(rule, format!("Write this as {better}(...), without the !"));
    }
    if value.kind() == "binary_expression"
        && operator(value) == if wants_true { "==" } else { "!=" }
    {
        report(
            "UseAssertEqualsInsteadOfAssertTrue",
            "Write this as assertEquals(...)".into(),
        );
    }
    let is_same = called(src, value).is_some_and(|(_, m)| m == "is") && arguments(value).len() == 1;
    if is_same {
        let better = if wants_true {
            "assertSame"
        } else {
            "assertNotSame"
        };
        report(
            "UseAssertSameInsteadOfAssertTrue",
            format!("Write this as {better}(...)"),
        );
    }
}

/// `test a` in `'test a'()` and `this.'test a'()`.
fn quoted_name<'s>(src: &'s str, n: Node) -> Option<&'s str> {
    let f = n.child_by_field_name("function")?;
    let on_this = f
        .child_by_field_name("object")
        .is_some_and(|o| text(o, src) == "this");
    let f = if on_this {
        f.child_by_field_name("field")?
    } else {
        f
    };
    let is_name = matches!(f.kind(), "string_literal" | "quoted_identifier");
    (is_name && !has_interpolation(f)).then(|| text(f, src).trim_matches(['\'', '"']))
}

/// Of the arguments of an assertion on `wanted` values, those values. There can be a message
/// too: before them in JUnit 3 and 4, after them in JUnit 5. Which it is, the import of the
/// method says, or else a text after something that is none.
fn values<'t>(cx: &Cx, name: &str, args: &[Node<'t>], wanted: usize, bare: bool) -> Vec<Node<'t>> {
    let is_text = |a: Node| unparen(a).kind() == "string_literal";
    let extra = args.len() - wanted;
    let last = || {
        (bare && imported(cx, name) == Some(true))
            || (is_text(args[args.len() - 1]) && !is_text(args[0]))
    };
    let from = if extra > 0 && !last() { extra } else { 0 };
    let all = args[from..from + wanted].iter();
    all.map(|a| unparen(*a)).collect()
}

/// Whether a static import makes `method` one of JUnit 5's assertions, or one of JUnit 4's.
fn imported(cx: &Cx, method: &str) -> Option<bool> {
    let all = cx.unit_tests().methods.get_or_init(|| {
        let mut all = HashMap::new();
        for d in imports(cx).filter(|d| import_has(*d, "static")) {
            let (full, simple) = import_name(d, cx.src);
            let (class, name) = if import_has(d, ".*") {
                (full.as_str(), "*")
            } else {
                (full.rsplit_once('.').map_or("", |f| f.0), simple)
            };
            if let Some(five) = version(class) {
                all.insert(name.to_string(), five);
            }
        }
        all
    });
    all.get(method).or_else(|| all.get("*")).copied()
}

/// Whether `class`, a simple name, is JUnit 5's class of assertions, or JUnit 4's.
fn imported_class(cx: &Cx, class: &str) -> Option<bool> {
    let all = cx.unit_tests().classes.get_or_init(|| {
        let mut all = HashMap::new();
        for d in imports(cx).filter(|d| !import_has(*d, "static")) {
            let (full, simple) = import_name(d, cx.src);
            if import_has(d, ".*") {
                match full.as_str() {
                    "org.junit" => all.insert("Assert".to_string(), false),
                    "org.junit.jupiter.api" => all.insert("Assertions".to_string(), true),
                    _ => None,
                };
            } else if let Some(five) = version(&full) {
                all.insert(simple.to_string(), five);
            }
        }
        all
    });
    all.get(class).copied()
}

fn imports<'t>(cx: &Cx<'t, '_>) -> impl Iterator<Item = Node<'t>> {
    cx.all().filter(|d| d.kind() == "import_declaration")
}

fn version(class: &str) -> Option<bool> {
    match class {
        JUNIT_4 => Some(false),
        JUNIT_5 => Some(true),
        _ => None,
    }
}

/// JUnitAssertEqualsConstantActualValue. CodeNarc compiles the file, and so also knows an
/// inherited method and the types of the arguments.
fn equals_constant(cx: &Cx, n: Node, on: Option<Node>, name: &str, v: &mut Vec<Violation>) {
    const RULE: &str = "JUnitAssertEqualsConstantActualValue";
    if name != "assertEquals"
        || !(cx.in_test_file() || cx.options.is_set(RULE, "applyToFilesMatching"))
    {
        return;
    }
    let five = match on {
        None if cx.has_method(name) => None,
        None => imported(cx, name),
        // a long one is another expression
        Some(o) if o.byte_range().len() > 200 => None,
        Some(o) => {
            let class = type_name(cx.src, o);
            version(&class).or_else(|| imported_class(cx, &class))
        }
    };
    let Some(five) = five else { return };
    let args = arguments(n);
    if args.len() < 2 || args.len() > 4 {
        return;
    }
    let is_constant = |i: usize| constant(cx.src, args[i]);
    let found = match args.len() {
        _ if five => is_constant(1),
        2 => is_constant(1),
        4 => is_constant(2),
        // a message and two values, or two values and how far apart they may be
        _ => match unparen(args[0]).kind() {
            "string_literal" => is_constant(2),
            "number_literal" => is_constant(1),
            _ => is_constant(1) && is_constant(2),
        },
    };
    if found {
        v.push(at(
            n,
            RULE,
            "The actual value is a constant; the expected value comes first".into(),
        ));
    }
}

fn chained(cx: &Cx, n: Node, name: &str, v: &mut Vec<Violation>) {
    // a test has no result to use: `testData().size()` and `x = testStep()` call helpers
    let alone = cx
        .parent(n)
        .is_none_or(|p| p.kind() == "expression_statement");
    if arguments(n).is_empty()
        && alone
        && looks_at(cx, "ChainedTest", in_test(cx))
        && !is_helper(cx, name)
    {
        v.push(at(
            n,
            "ChainedTest",
            format!("This runs the test {} in another", quoted(name)),
        ));
    }
}

/// Whether the file declares a method `name`, and none that can be a test.
fn is_helper(cx: &Cx, name: &str) -> bool {
    let all = cx.unit_tests().tests.get_or_init(|| {
        let mut all = HashMap::new();
        for m in cx.all().filter(|m| is_function(m.kind())) {
            let name = name_of(cx.src, m).trim_matches(['\'', '"']);
            if name.starts_with("test") {
                *all.entry(name.to_string()).or_default() |= can_be_test(cx.src, m);
            }
        }
        all
    });
    all.get(name) == Some(&false)
}

/// Whether JUnit or Spock can run the method: one marked as a test (`@Test`,
/// `@ParameterizedTest`, `@TestFactory`), or one of an instance without parameters that
/// declares no result.
fn can_be_test(src: &str, m: Node) -> bool {
    annotations(src, m).iter().any(|a| a.contains("Test"))
        || !has_modifier(m, "private")
            && !has_modifier(m, "static")
            && params(m).is_empty()
            && m.child_by_field_name("return_type")
                .is_none_or(|t| matches!(text(t, src), "void" | "def"))
}

/// The last part of the name of a class: `ATest` in `A.ATest`, if it is one of a test. JUnit's
/// `DynamicTest`, which makes tests, is none.
fn other_test<'t>(cx: &Cx<'t, '_>, class: Node) -> Option<&'t str> {
    let whole = text(class, cx.src);
    let name = whole.rsplit('.').next().unwrap_or(whole).trim();
    let upper = |s: &str| s.starts_with(|c: char| c.is_ascii_uppercase());
    (name.ends_with("Test")
        && !matches!(name, "Test" | "DynamicTest")
        && upper(name)
        && upper(whole))
    .then_some(name)
}

fn coupled(cx: &Cx, n: Node, on: Node, v: &mut Vec<Violation>) {
    const RULE: &str = "CoupledTestCase";
    // `a.b().ATest` is no class; its last name is looked at first, as chains can be long
    let last = match on.kind() {
        "identifier" => Some(on),
        "field_access" => on.child_by_field_name("field"),
        _ => None,
    };
    if !last.is_some_and(|l| text(l, cx.src).ends_with("Test")) || !super::ast::is_path(on) {
        return;
    }
    let Some(name) = other_test(cx, on) else {
        return;
    };
    if !is_around(cx, name, n) && looks_at(cx, RULE, in_test(cx)) {
        v.push(at(
            n,
            RULE,
            format!("This calls a method of another test, {}", quoted(name)),
        ));
    }
}

/// Whether a class called `name` is around `n`. Classes can be nested as deep as the file is
/// long, so this doesn't go through those around each call. Two of one name can't be in each
/// other, so only the last to start before `n` can be the one.
fn is_around(cx: &Cx, name: &str, n: Node) -> bool {
    let all = cx.unit_tests().places.get_or_init(|| {
        let mut all: HashMap<String, Vec<(usize, usize)>> = HashMap::new();
        for c in cx.all().filter(|c| is_type(c.kind())) {
            let name = name_of(cx.src, c);
            if name.ends_with("Test") {
                let place = (c.start_byte(), c.end_byte());
                all.entry(name.to_string()).or_default().push(place);
            }
        }
        all
    });
    let at = n.start_byte();
    all.get(name).is_some_and(|places| {
        let next = places.partition_point(|p| p.0 <= at);
        next > 0 && places[next - 1].1 > at
    })
}

fn new(cx: &Cx, n: Node, v: &mut Vec<Violation>) {
    const RULE: &str = "CoupledTestCase";
    let Some(t) = n.child_by_field_name("type") else {
        return;
    };
    let t = t.child_by_field_name("base").unwrap_or(t);
    if n.child_by_field_name("body").is_none()
        && let Some(name) = other_test(cx, t)
        && looks_at(cx, RULE, in_test(cx))
    {
        v.push(at(n, RULE, format!("This makes a test, {}", quoted(name))));
    }
}

/// UseAssertTrueInsteadOfAssertEquals on `assert a == true`.
fn assertion(cx: &Cx, n: Node, v: &mut Vec<Violation>) {
    const RULE: &str = "UseAssertTrueInsteadOfAssertEquals";
    if !cx.options.bool(RULE, "checkAssertStatements") {
        return;
    }
    let Some(x) = super::ast::first_named(n).map(unparen) else {
        return;
    };
    if x.kind() != "binary_expression" || operator(x) != "==" {
        return;
    }
    let side = |field| {
        x.child_by_field_name(field)
            .and_then(|s| boolean(cx.src, unparen(s)))
    };
    if let Some(b) = side("left").or_else(|| side("right"))
        && looks_at(cx, RULE, in_test(cx))
    {
        let not = if b { "" } else { "!" };
        v.push(at(n, RULE, format!("Write this as assert {not}...")));
    }
}

/// `true`, `false`, `Boolean.TRUE` or `Boolean.FALSE`.
fn boolean(src: &str, n: Node) -> Option<bool> {
    if !matches!(n.kind(), "boolean_literal" | "field_access") {
        return None;
    }
    match text(n, src) {
        "true" | "Boolean.TRUE" => Some(true),
        "false" | "Boolean.FALSE" => Some(false),
        _ => None,
    }
}

#[derive(PartialEq)]
enum Literal {
    Null,
    True,
    False,
}

impl Literal {
    /// Whether Groovy takes it for true; `None` for `null`, which no `boolean` can be.
    fn is_true(&self) -> Option<bool> {
        match self {
            Literal::Null => None,
            Literal::True => Some(true),
            Literal::False => Some(false),
        }
    }
}

/// What a literal is in a condition. A list or a map counts by whether it is empty, whatever
/// is in it.
fn literal(src: &str, n: Node) -> Option<Literal> {
    let t = text(n, src);
    let is_true = match n.kind() {
        "null_literal" => return Some(Literal::Null),
        "boolean_literal" => t == "true",
        "number_literal" => !is_zero(t),
        "unary_expression" => {
            let x = n.child_by_field_name("operand")?;
            if x.kind() != "number_literal" || operator(n) != "-" {
                return None;
            }
            !is_zero(text(x, src))
        }
        "string_literal" if has_interpolation(n) => return None,
        "string_literal" => !matches!(t, "''" | "\"\"" | "''''''" | "\"\"\"\"\"\""),
        "list_literal" | "map_literal" => super::ast::first_named(n).is_some(),
        _ => return None,
    };
    Some(if is_true {
        Literal::True
    } else {
        Literal::False
    })
}

fn is_zero(number: &str) -> bool {
    let t = number.to_ascii_lowercase();
    let digits = if let Some(hex) = t.strip_prefix("0x") {
        hex.trim_end_matches(['l', 'g', 'i'])
    } else if let Some(binary) = t.strip_prefix("0b") {
        binary
    } else {
        t.split('e').next().unwrap_or(&t)
    };
    let hex = t.starts_with("0x");
    !digits
        .chars()
        .any(|c| c != '0' && (c.is_ascii_digit() || (hex && c.is_ascii_hexdigit())))
}

/// Whether `n` is a literal, `Boolean.TRUE` or `Boolean.FALSE`, or a list or map of such.
fn constant(src: &str, n: Node) -> bool {
    let mut left = vec![unparen(n)];
    while let Some(n) = left.pop() {
        let mut c = n.walk();
        match n.kind() {
            "list_literal" | "map_literal" => {
                let parts = n.named_children(&mut c);
                left.extend(parts.filter(|p| !super::ast::is_comment(*p)).map(|p| {
                    if p.kind() == "map_entry" {
                        p
                    } else {
                        unparen(p)
                    }
                }));
            }
            "map_entry" => {
                let key = n.child_by_field_name("key");
                // `a` in `[a: 1]` is a text, `(a)` is a variable
                left.extend(
                    key.filter(|k| k.kind() != "identifier")
                        .into_iter()
                        .chain(n.child_by_field_name("value"))
                        .map(unparen),
                );
            }
            _ if literal(src, n).is_some() || boolean(src, n).is_some() => {}
            _ => return false,
        }
    }
    true
}

/// The rules on the members of a class.
fn class<'t>(cx: &Cx<'t, '_>, n: Node<'t>, v: &mut Vec<Violation>) {
    let is_test = is_test_name(name_of(cx.src, n));
    let all = members(n);
    if n.kind() != "interface_declaration" && looks_at(cx, "JUnitPublicField", is_test) {
        for f in &all {
            if f.kind() != "field_declaration" || !has_modifier(*f, "public") {
                continue;
            }
            let marks = annotations(cx.src, *f);
            if marks.iter().any(|a| matches!(*a, "Rule" | "ClassRule")) {
                continue;
            }
            for (name, place) in super::unused::declarators(cx.src, *f) {
                v.push(at(
                    place,
                    "JUnitPublicField",
                    format!("The field {} of a test is public", quoted(name)),
                ));
            }
        }
    }
    // a method without a type looks like a constructor
    let methods = all
        .iter()
        .filter(|m| matches!(m.kind(), "method_declaration" | "constructor_declaration"));
    let has_parent = !named_types(cx.src, n, "superclass").is_empty();
    let ignore_rest = is_specification(cx, n);
    for &m in methods {
        around(cx, m, is_test, has_parent, v);
        throws(cx, m, is_test, v);
        if ignore_rest && annotations(cx.src, m).contains(&"IgnoreRest") {
            v.push(at(
                m.child_by_field_name("name").unwrap_or(m),
                "SpockIgnoreRestUsed",
                "@IgnoreRest keeps Spock from running the other features of this class".into(),
            ));
        }
    }
}

/// Whether SpockIgnoreRestUsed looks at the class `n`.
fn is_specification(cx: &Cx, n: Node) -> bool {
    const RULE: &str = "SpockIgnoreRestUsed";
    let parents = named_types(cx.src, n, "superclass");
    if parents
        .iter()
        .any(|p| cx.options.names(RULE, "specificationSuperclassNames", p))
    {
        return true;
    }
    if !cx.options.is_set(RULE, "specificationClassNames") {
        return false;
    }
    let name = name_of(cx.src, n);
    let package = cx.unit_tests().package.get_or_init(|| {
        let root = cx.root();
        let mut c = root.walk();
        let package = root
            .named_children(&mut c)
            .find(|k| k.kind() == "package_declaration");
        let name = package.and_then(|p| p.child_by_field_name("name"));
        // each class asks for its full name, so a package longer than any real one is left out
        name.map(|p| text(p, cx.src))
            .filter(|p| p.len() <= LONGEST_NAME)
            .map_or_else(String::new, |p| p.split_whitespace().collect())
    });
    [name.to_string(), format!("{package}.{name}")]
        .iter()
        .any(|n| cx.options.names(RULE, "specificationClassNames", n))
}

/// The rules on `setUp()` and `tearDown()`.
fn around(cx: &Cx, m: Node, is_test: bool, has_parent: bool, v: &mut Vec<Violation>) {
    let name = name_of(cx.src, m);
    let (calls_super, unnecessary, marks) = match name {
        "setUp" => (
            "JUnitSetUpCallsSuper",
            "JUnitUnnecessarySetUp",
            ["Before", "BeforeAll", "BeforeClass", "BeforeEach"],
        ),
        "tearDown" => (
            "JUnitTearDownCallsSuper",
            "JUnitUnnecessaryTearDown",
            ["After", "AfterAll", "AfterClass", "AfterEach"],
        ),
        _ => return,
    };
    let Some(body) = m.child_by_field_name("body") else {
        return;
    };
    if !params(m).is_empty() || annotations(cx.src, m).iter().any(|a| marks.contains(a)) {
        return;
    }
    let place = m.child_by_field_name("name").unwrap_or(m);
    let facts = cx.unit_tests();
    let all = match name {
        "setUp" => &facts.set_ups,
        _ => &facts.tear_downs,
    };
    let all = all.get_or_init(|| {
        let calls = cx.all().filter(|c| is_super_call(cx.src, *c, name));
        calls.map(|c| c.start_byte()).collect()
    });
    let next = all.partition_point(|&c| c < body.start_byte());
    if all.get(next).is_none_or(|&c| c >= body.end_byte()) {
        // a class that extends nothing has no such method to call
        if has_parent && looks_at(cx, calls_super, is_test) {
            let message =
                format!("The {name}() of the parent class never runs; call super.{name}()");
            v.push(at(place, calls_super, message));
        }
        return;
    }
    let only = match block_statements(body)[..] {
        [s] if s.kind() == "expression_statement" => s.named_child(0),
        _ => None,
    };
    if only.is_some_and(|c| is_super_call(cx.src, c, name)) && looks_at(cx, unnecessary, is_test) {
        let message = format!("This {name}() does nothing that the parent's doesn't");
        v.push(at(place, unnecessary, message));
    }
}

/// `super.name()`.
fn is_super_call(src: &str, n: Node, name: &str) -> bool {
    called(src, n).is_some_and(|(on, m)| m == name && on.is_some_and(|o| text(o, src) == "super"))
        && arguments(n).is_empty()
}

/// JUnitUnnecessaryThrowsException.
fn throws(cx: &Cx, m: Node, is_test: bool, v: &mut Vec<Violation>) {
    const RULE: &str = "JUnitUnnecessaryThrowsException";
    const MARKS: [&str; 6] = [
        "Test",
        "Before",
        "BeforeClass",
        "AfterClass",
        "After",
        "Ignore",
    ];
    let mut c = m.walk();
    if !m.children(&mut c).any(|k| k.kind() == "throws_clause") {
        return;
    }
    let name = name_of(cx.src, m);
    let of_junit = name.trim_start_matches(['\'', '"']).starts_with("test")
        || matches!(name, "setUp" | "tearDown")
        || annotations(cx.src, m).iter().any(|a| MARKS.contains(a));
    let is_void = m
        .child_by_field_name("return_type")
        .is_some_and(|t| text(t, cx.src) == "void");
    if of_junit
        && is_void
        && params(m).is_empty()
        && is_public(cx, m)
        && !has_modifier(m, "static")
        && looks_at(cx, RULE, is_test)
    {
        v.push(at(
            m.child_by_field_name("name").unwrap_or(m),
            RULE,
            format!("{} doesn't need its throws clause", quoted(name)),
        ));
    }
}

#[cfg(test)]
mod tests {
    use crate::lint::options::tests::lines as with;
    use crate::lint::themes::tests::{lines, lines_in, walk};

    /// Each body of a test is reported once by `rule`.
    fn reports(rule: &str, all: &[&str]) {
        for body in all {
            let src = format!("class ATest extends B {{\n  def f() {{\n    {body}\n  }}\n}}\n");
            assert_eq!(lines(&src, rule), [3], "{rule}: {body}");
        }
    }

    fn silent(rule: &str, all: &[&str]) {
        for body in all {
            let src = format!("class ATest extends B {{\n  def f() {{\n    {body}\n  }}\n}}\n");
            assert_eq!(lines(&src, rule), [], "{rule}: {body}");
        }
    }

    #[test]
    fn which_classes_are_tests() {
        let rule = "JUnitFailWithoutMessage";
        let class = |name: &str| format!("class {name} {{ def f() {{ fail() }} }}\n");
        for name in ["ATest", "ATests", "ATestCase", "ASpec"] {
            assert_eq!(lines(&class(name), rule), [1], "{name}");
        }
        assert_eq!(lines(&class("A"), rule), []);
        assert_eq!(lines(&class("TestA"), rule), []);
        // the innermost class counts, and one without a name is no test
        let inner = |a: &str, b: &str| format!("class {a} {{ static {}}}\n", class(b));
        assert_eq!(lines(&inner("ATest", "B"), rule), []);
        assert_eq!(lines(&inner("A", "BTest"), rule), [1]);
        silent(rule, &["new Object() { def g() { fail() } }"]);
        // a script is no test class
        let script = "fail()\ndef f() { fail() }\n";
        assert_eq!(lines_in("ATest.groovy", script, rule), []);
        assert_eq!(lines_in("ATest.groovy", &class("A"), rule), []);
        // or the config says which
        let to = "{ applyToClassNames = '*Check' }";
        assert_eq!(with("A.groovy", &class("ACheck"), rule, to), [1]);
        assert_eq!(
            with("A.groovy", &class("ATest"), rule, to),
            Vec::<usize>::new()
        );
    }

    #[test]
    fn tests_that_call_tests() {
        let rule = "ChainedTest";
        reports(
            rule,
            &[
                "testA()",
                "this.testA()",
                "5.times { testA() }",
                "'test a'()",
                "this.\"test a\"()",
                "test()",
            ],
        );
        silent(
            rule,
            &[
                "testA(1)",
                "testA { }",
                "b.testA()",
                "super.testA()",
                "A.testA()",
                "runTest()",
                "testA",
                "\"test$a\"()",
                "b.'test a'()",
                "testA().b()",
                "x = testA()",
                "def x = testA()",
                "f(testA())",
                "[a: testA()]",
                "assert testA() == 1",
                "'a test'()",
            ],
        );
    }

    #[test]
    fn helpers_named_as_tests() {
        let calls = |declared: &str| {
            let src = format!(
                "class ATest extends B {{\n  def f() {{ testA() }}\n  def g() {{ this.'test a'() }}\n  {declared}\n}}\n"
            );
            lines(&src, "ChainedTest")
        };
        for helper in [
            "private void testA() { }",
            "private testA() { }",
            "static void testA() { }",
            "def testA(int b = 1) { }",
            "void testA(int... b) { }",
            "Map testA() { [:] }",
            "protected List<String> testA() { [] }",
            "def String testA() { '' }",
            "@Override String testA() { '' }",
            "static testA() { }\n  String testA(b) { b }",
        ] {
            assert_eq!(calls(helper), [3], "{helper}");
        }
        assert_eq!(calls("private void 'test a'() { }"), [2]);
        for test in [
            "void testA() { }",
            "def testA() { }",
            "public testA() { }",
            "final void testA() { }",
            "@Test String testA() { '' }",
            "@org.junit.Test private void testA() { }",
            "@ParameterizedTest void testA(int b) { }",
            "@TestFactory List testA() { [] }",
            // the one without parameters is called
            "void testA() { }\n  private testA(b) { }",
            "private void testB() { }",
        ] {
            assert_eq!(calls(test), [2, 3], "{test}");
        }
    }

    #[test]
    fn tests_that_use_other_tests() {
        let rule = "CoupledTestCase";
        reports(
            rule,
            &[
                "BTest.a()",
                "BTest.a 1",
                "x = BTest.a().b",
                "B.CTest.a()",
                "new BTest()",
                "new B.CTest(1)",
                // CodeNarc leaves only a call on the class itself alone
                "new ATest()",
            ],
        );
        silent(
            rule,
            &[
                "ATest.a()",
                "b.ATest.a()",
                "someTest.a()",
                "B.someTest.a()",
                "Test.a()",
                "DynamicTest.dynamicTest('a') { }",
                "new Test()",
                "BTests.a()",
                "BTest.a",
                "B().CTest.a()",
                "new BTest() { }",
                "new b.CTest()",
            ],
        );
        let nested =
            "class ATest {\n  static class BTest {\n    def f() { ATest.a(); BTest.a() }\n  }\n}\n";
        assert_eq!(lines(nested, rule), []);
    }

    #[test]
    fn assertions_on_literals() {
        let (fails, passes) = ("JUnitAssertAlwaysFails", "JUnitAssertAlwaysSucceeds");
        for x in [
            "true", "1", "-1", "0.10", "0x0F", "1e0", "'a'", "/a/", "[0]", "[a: 0]",
        ] {
            let t = format!("assertTrue({x})");
            let f = format!("assertFalse('why', {x})");
            reports(passes, &[&t]);
            reports(fails, &[&f]);
            silent(passes, &[&f]);
            silent(fails, &[&t]);
        }
        for x in [
            "false", "0", "0L", "0.0f", "0x0L", "0b0", "0e5", "''", "\"\"", "[]", "[:]",
        ] {
            let t = format!("assertTrue({x})");
            let f = format!("this.assertFalse 'why', {x}");
            reports(fails, &[&t]);
            reports(passes, &[&f]);
            silent(fails, &[&f]);
            silent(passes, &[&t]);
        }
        for x in ["1", "''", "false", "[]"] {
            reports(fails, &[&format!("assertNull({x})")]);
            reports(passes, &[&format!("assertNotNull({x})")]);
        }
        reports(passes, &["assertNull(null)", "assertNull('why', null)"]);
        reports(fails, &["assertNotNull(null)"]);
        for rule in [fails, passes] {
            silent(
                rule,
                &[
                    "assertTrue(null)",
                    "assertTrue(a)",
                    "assertTrue(\"$a\")",
                    "assertTrue()",
                    "assertTrue(1, 2, 3)",
                    "assertTrue(a, 'why')",
                    "assertNotNull(a, 'why')",
                    "assertTrue(a: 1)",
                    "Assert.assertTrue(true)",
                    "b.assertTrue(true)",
                    "assertTrue(Boolean.TRUE)",
                ],
            );
        }
        // JUnit 5's message comes last
        reports(
            passes,
            &["assertTrue(true, 'why')", "assertNotNull(1, 'why')"],
        );
        let src = "import static org.junit.jupiter.api.Assertions.*\nclass ATest {\n  def f() {\n    assertNotNull('a', 'why')\n    assertNotNull(a('b'), why)\n    assertNull('a', null)\n  }\n}\n";
        assert_eq!(lines(src, passes), [4]);
        assert_eq!(lines(src, fails), [6]);
    }

    #[test]
    fn a_method_of_the_file_is_no_assertion() {
        let src = "class ATest {\n  def f() {\n    fail()\n    assertTrue(true)\n  }\n  def fail() { }\n  def assertTrue(a) { }\n}\n";
        for rule in [
            "JUnitFailWithoutMessage",
            "JUnitStyleAssertions",
            "JUnitAssertAlwaysSucceeds",
        ] {
            assert_eq!(lines(src, rule), [], "{rule}");
        }
        let src = src.replace("    fail()", "    Assert.fail()");
        assert_eq!(lines(&src, "JUnitFailWithoutMessage"), [3]);
    }

    #[test]
    fn failing() {
        let rule = "JUnitFailWithoutMessage";
        reports(rule, &["fail()", "Assert.fail()", "this.fail()"]);
        silent(rule, &["fail('a')", "a.fail()", "fail { }", "fail"]);
    }

    #[test]
    fn style() {
        let rule = "JUnitStyleAssertions";
        for call in [
            "assertTrue(a)",
            "assertFalse('why', a)",
            "assertNull(a)",
            "assertNotNull(a, 'why')",
            "assertEquals(a, b)",
            "assertEquals('why', a, b)",
            "assertEquals a, b",
        ] {
            reports(
                rule,
                &[call, &format!("Assert.{call}"), &format!("this.{call}")],
            );
            silent(rule, &[&format!("a.{call}")]);
        }
        silent(
            rule,
            &[
                "assertTrue()",
                "assertTrue(a, b, c)",
                "assertEquals(a)",
                "assertEquals(a, b, c, d)",
                "assertSame(a, b)",
                "assert a",
            ],
        );
    }

    #[test]
    fn better_assertions() {
        let equals = "UseAssertEqualsInsteadOfAssertTrue";
        let same = "UseAssertSameInsteadOfAssertTrue";
        let (no, yes) = (
            "UseAssertFalseInsteadOfNegation",
            "UseAssertTrueInsteadOfNegation",
        );
        for on in ["", "Assert.", "this."] {
            for (rule, t, x) in [
                (equals, "assertTrue", "a == b"),
                (equals, "assertFalse", "a != b"),
                (same, "assertTrue", "a.is(b)"),
                (same, "assertFalse", "a().is(b)"),
                (no, "assertTrue", "!a"),
                (yes, "assertFalse", "!a"),
                (yes, "assertFalse", "!(a == b)"),
            ] {
                reports(
                    rule,
                    &[
                        &format!("{on}{t}({x})"),
                        &format!("{on}{t}(({x}))"),
                        &format!("{on}{t}('why', {x})"),
                        &format!("{on}{t}({x}, \"why $a\")"),
                    ],
                );
                silent(rule, &[&format!("b.{t}({x})"), &format!("{on}{t}({x}, a)")]);
            }
        }
        silent(
            equals,
            &[
                "assertTrue(a != b)",
                "assertFalse(a == b)",
                "assertTrue(a > b)",
            ],
        );
        silent(same, &["assertTrue(a.is(b, c))", "assertTrue(a.is(b).c)"]);
        silent(
            no,
            &["assertFalse(!a)", "assertTrue(-a)", "assertTrue(a !in b)"],
        );
        silent(yes, &["assertTrue(!a)", "assertFalse(a)"]);
    }

    #[test]
    fn equals_null_or_a_boolean() {
        let (null, boolean) = (
            "UseAssertNullInsteadOfAssertEquals",
            "UseAssertTrueInsteadOfAssertEquals",
        );
        for (rule, x) in [
            (null, "null"),
            (boolean, "true"),
            (boolean, "false"),
            (boolean, "Boolean.TRUE"),
        ] {
            for call in [
                "assertEquals(X, a)",
                "assertEquals(a, X)",
                "assertEquals('why', X, a)",
                "assertEquals('why', a, X)",
                "assertEquals(X, a, 'why')",
            ] {
                reports(rule, &[&call.replace('X', x)]);
            }
            for call in [
                "assertEquals(X, a, b)",
                "assertEquals(a, X, b, c)",
                "assertEquals([X], a)",
                "Assert.assertEquals(X, a)",
                "assertSame(X, a)",
                "assert a == X",
            ] {
                silent(rule, &[&call.replace('X', x)]);
            }
        }
        let asserts = "class ATest {\n  def f() {\n    assert a == true\n    assert false == a() : 'why'\n    assert (a == Boolean.FALSE)\n    assert a != true\n    assert a == true && b\n    assert a\n    assertEquals(1, 2)\n  }\n}\n";
        let to = "{ checkAssertStatements = true }";
        assert_eq!(with("A.groovy", asserts, boolean, to), [3, 4, 5]);
        assert_eq!(lines(asserts, boolean), []);
    }

    #[test]
    fn a_constant_as_the_actual_value() {
        let rule = "JUnitAssertEqualsConstantActualValue";
        let found = |src: &str| lines_in("ATest.groovy", src, rule).len();
        let four = |call: &str| found(&format!("import static org.junit.Assert.*\n{call}\n"));
        let five = |call: &str| {
            found(&format!(
                "import static org.junit.jupiter.api.Assertions.assertEquals\n{call}\n"
            ))
        };
        for call in [
            "assertEquals(a, 2)",
            "assertEquals(a, -2)",
            "assertEquals(a, null)",
            "assertEquals(a, [1, [b: 'c']])",
            "assertEquals(a, [])",
            "assertEquals(a, Boolean.TRUE)",
            "xs.each { assertEquals(it, 'b') }",
        ] {
            assert_eq!((four(call), five(call)), (1, 1), "{call}");
        }
        for call in [
            "assertEquals(2, a)",
            "assertEquals(a, [b])",
            "assertEquals(a, [(b): 1])",
            "assertEquals(a, \"$b\")",
            "assertEquals(a, A.B)",
            "assertEquals(a)",
            "assertNotEquals(a, 2)",
            "b.assertEquals(a, 2)",
        ] {
            assert_eq!((four(call), five(call)), (0, 0), "{call}");
        }
        // JUnit 4 has the message first, JUnit 5 last
        for (call, in_four, in_five) in [
            ("assertEquals('why', a, 2)", 1, 0),
            ("assertEquals('b', a, 'why')", 1, 0),
            ("assertEquals('why', 2, a)", 0, 1),
            ("assertEquals(a, 2, 'why')", 1, 1),
            ("assertEquals(a, 2.3d, 0.5d)", 1, 1),
            ("assertEquals(1, a, 0.5d)", 0, 0),
            ("assertEquals(b, a, 0.5d)", 0, 0),
            ("assertEquals('why', a, 2.3d, 0.5d)", 1, 0),
            ("assertEquals('why', 2.3d, a, 0.5d)", 0, 1),
        ] {
            assert_eq!((four(call), five(call)), (in_four, in_five), "{call}");
        }
        // which class it is a method of
        for (src, want) in [
            ("import org.junit.Assert\nAssert.assertEquals(a, 2)\n", 1),
            ("import org.junit.*\nAssert.assertEquals(a, 2)\n", 1),
            (
                "import org.junit.jupiter.api.Assertions as B\nB.assertEquals(a, 2)\n",
                1,
            ),
            ("org.junit.Assert.assertEquals(a, 2)\n", 1),
            ("import b.Assert\nAssert.assertEquals(a, 2)\n", 0),
            ("Assert.assertEquals(a, 2)\n", 0),
            ("assertEquals(a, 2)\n", 0),
            (
                "import static org.junit.Assert.assertTrue\nassertEquals(a, 2)\n",
                0,
            ),
            (
                "import static org.junit.Assert.*\nassertEquals(a, 2)\ndef assertEquals(a, b) { }\n",
                0,
            ),
        ] {
            assert_eq!(found(src), want, "{src}");
        }
        let src = "import static org.junit.Assert.*\nassertEquals(a, 2)\n";
        assert_eq!(lines_in("A.groovy", src, rule), []);
        let to = "{ applyToFilesMatching = '.*' }";
        assert_eq!(with("A.groovy", src, rule, to), [2]);
    }

    #[test]
    fn public_fields() {
        let rule = "JUnitPublicField";
        let class = "ATest {\n  public int a\n  public static final B = 1, C = 2\n  @Rule public d = e()\n  @org.junit.ClassRule public static f = g()\n  int h\n  private i\n  public j() { }\n}\n";
        assert_eq!(lines(&format!("class {class}"), rule), [2, 3, 3]);
        assert_eq!(
            lines("interface ATest {\n  public static final A = 1\n}\n", rule),
            []
        );
        assert_eq!(lines("enum ATest {\n  A, B\n}\n", rule), []);
        assert_eq!(lines("class A {\n  public int a\n}\n", rule), []);
    }

    #[test]
    fn set_up_and_tear_down() {
        for (rule, only, name, mark) in [
            (
                "JUnitSetUpCallsSuper",
                "JUnitUnnecessarySetUp",
                "setUp",
                "Before",
            ),
            (
                "JUnitTearDownCallsSuper",
                "JUnitUnnecessaryTearDown",
                "tearDown",
                "After",
            ),
        ] {
            let class = |body: &str| {
                format!("class ATest extends B {{\n  {body}\n}}\n").replace("NAME", name)
            };
            for (body, calls, unnecessary) in [
                ("void NAME() { a() }", 1, 0),
                ("def NAME() { }", 1, 0),
                ("protected NAME() { super.b() }", 1, 0),
                ("void NAME() { super.NAME(1) }", 1, 0),
                ("void NAME() { super.NAME(); a() }", 0, 0),
                ("void NAME() { super.NAME() }", 0, 1),
                ("void NAME() { /* why */ super.NAME() }", 0, 1),
                ("void NAME() { return super.NAME() }", 0, 0),
                // CodeNarc looks only at the statements of the method itself
                ("void NAME() { try { a() } finally { super.NAME() } }", 0, 0),
                ("void NAME(a) { }", 0, 0),
                ("abstract void NAME()", 0, 0),
                ("void other() { }", 0, 0),
            ] {
                assert_eq!(lines(&class(body), rule).len(), calls, "{body}");
                assert_eq!(lines(&class(body), only).len(), unnecessary, "{body}");
            }
            for suffix in ["", "All", "Class", "Each"] {
                for body in ["{ }", "{ super.NAME() }"] {
                    let src = class(&format!("@{mark}{suffix} void NAME() {body}"));
                    assert_eq!(lines(&src, rule), [], "{src}");
                    assert_eq!(lines(&src, only), [], "{src}");
                }
            }
            // no parent, so nothing to call
            let alone = class("void NAME() { }").replace(" extends B", "");
            assert_eq!(lines(&alone, rule), []);
        }
    }

    #[test]
    fn declared_exceptions() {
        let rule = "JUnitUnnecessaryThrowsException";
        let found =
            |m: &str| lines(&format!("class ATest {{\n  {m} throws B {{ }}\n}}\n"), rule).len();
        for m in [
            "void testA()",
            "public void testA()",
            "void setUp()",
            "void tearDown()",
            "@Test void a()",
            "@org.junit.Before void a()",
            "@Ignore void a()",
        ] {
            assert_eq!(found(m), 1, "{m}");
        }
        for m in [
            "void a()",
            "def testA()",
            "void testA(b)",
            "private void testA()",
            "protected void setUp()",
            "static void testA()",
            "@BeforeEach void a()",
        ] {
            assert_eq!(found(m), 0, "{m}");
        }
        assert_eq!(lines("class ATest { void testA() { } }\n", rule), []);
        assert_eq!(lines("class A { void testA() throws B { } }\n", rule), []);
    }

    #[test]
    fn ignoring_the_rest() {
        let rule = "SpockIgnoreRestUsed";
        let class = |head: &str| {
            format!(
                "package b.c\nclass {head} {{\n  def 'a b'() {{ }}\n  @IgnoreRest\n  def 'c d'() {{ }}\n  @spock.lang.IgnoreRest def e() {{ }}\n}}\n"
            )
        };
        for head in [
            "A extends Specification",
            "A extends spock.lang.Specification",
            "A extends MySpecification",
        ] {
            assert_eq!(lines(&class(head), rule), [5, 6], "{head}");
        }
        for head in ["A", "ASpec extends BSpec"] {
            assert_eq!(lines(&class(head), rule), [], "{head}");
        }
        let found = |head: &str, to: &str| with("A.groovy", &class(head), rule, to).len();
        assert_eq!(
            found(
                "A extends BSpec",
                "{ specificationSuperclassNames = '*Spec' }"
            ),
            2
        );
        assert_eq!(found("ASpec", "{ specificationClassNames = 'X,*Spec' }"), 2);
        assert_eq!(
            found("ASpec", "{ specificationClassNames = 'b.c.ASpec' }"),
            2
        );
        assert_eq!(found("ASpec", "{ specificationClassNames = 'BSpec' }"), 0);
    }

    #[test]
    fn zeros() {
        for zero in [
            "0", "0L", "0.0", ".0", "0x0", "0x0L", "0b0", "00", "0e9", "0_0", "0.0f",
        ] {
            assert!(super::is_zero(zero), "{zero}");
        }
        for other in ["1", "0.01d", "0xF", "0x0d", "0b01", "1e0", "010"] {
            assert!(!super::is_zero(other), "{other}");
        }
    }

    #[test]
    fn these_rules_are_linear() {
        let check = |src: String| {
            std::hint::black_box(walk(&src));
        };
        let one = "void setUp() { super.setUp(); assertTrue(!a, 'b') }\n@Test void tearDown() throws A { BTest.a(); testB() }\npublic int c\n";
        let methods = |n: usize| check(format!("class ATest extends B {{\n{}}}\n", one.repeat(n)));
        crate::scaling::assert_scales_up_to("methods", methods, 100, 3_200, 4, 8);
        let classes = |n: usize| {
            let open = format!("class ATest extends B {{\n{one}");
            check(format!("{}{}\n", open.repeat(n), "}".repeat(n)));
        };
        crate::scaling::assert_scales_up_to("classes in classes", classes, 25, 200, 4, 8);
        for (what, open, close) in [
            ("assertions in assertions", "assertEquals(a, [1, ", "])"),
            ("lists in a list", "assertEquals(a, [1, [", "]])"),
            ("calls on calls", "ATest.a(", ").bTest.c()"),
        ] {
            let nested = |n: usize| {
                let (open, close) = (open.repeat(n), close.repeat(n));
                check(format!(
                    "class ATest {{ def f() {{\n{open}1{close}\n}} }}\n"
                ));
            };
            crate::scaling::assert_scales_up_to(what, nested, 25, 200, 4, 8);
        }
        let list = |n: usize| {
            let imports = "import static org.junit.Assert.assertEquals\n";
            let list = "[1, [a: 2]], ".repeat(n);
            let calls = "assertEquals(a, 1)\n".repeat(n);
            let src = format!("{}assertEquals(a, [{list}])\n{calls}", imports.repeat(n));
            std::hint::black_box(lines_in(
                "ATest.groovy",
                &src,
                "JUnitAssertEqualsConstantActualValue",
            ));
        };
        crate::scaling::assert_scales_up_to("imports, a list and calls", list, 50, 1_600, 4, 8);
        let bodies = |n: usize| {
            let anonymous = "void setUp() { new B() { ".repeat(n) + &"} }\n".repeat(n);
            check(format!("class ATest extends B {{\n{anonymous}}}\n"));
        };
        crate::scaling::assert_scales_up_to("setUp in setUp", bodies, 25, 200, 4, 8);
    }

    /// Of a class, everything there can be many of at once: what is worked out for each of one
    /// may not read all of another.
    #[test]
    fn many_of_two_things_are_linear() {
        let scales = |what: &str, src: &dyn Fn(usize) -> String| {
            let run = |n: usize| {
                std::hint::black_box(walk(&src(n)));
            };
            crate::scaling::assert_scales_up_to(what, run, 500, 8_000, 4, 8);
        };
        let set_up = "void setUp() throws A { b() }\n";
        scales("annotations and methods", &|n| {
            let marks = "@A\n".repeat(n);
            let methods = set_up.repeat(n);
            format!("class ATest extends B {{\n{marks}void setUp() throws A {{ }}\n{methods}}}\n")
        });
        scales("exceptions and methods", &|n| {
            let all = "A, ".repeat(n);
            let methods = set_up.repeat(n);
            format!("class ATest extends B {{\nvoid testA() throws {all}B {{ }}\n{methods}}}\n")
        });
        scales("interfaces, type parameters and methods", &|n| {
            let all = "A, ".repeat(n);
            let methods = set_up.repeat(n);
            format!("class ATest<{all}B> extends C<{all}B> implements {all}B {{\n{methods}}}\n")
        });
        scales("fields and methods", &|n| {
            let names = "a, ".repeat(n);
            let fields = "@Rule public int a = 1\n".repeat(n);
            let methods = set_up.repeat(n);
            format!("class ATest extends B {{\npublic int {names}b\n{fields}{methods}}}\n")
        });
        scales("statements of setUp and methods", &|n| {
            let statements = "a(); super.setUp(); ".repeat(n);
            let methods = set_up.repeat(n);
            format!("class ATest extends B {{\nvoid setUp() {{ {statements} }}\n{methods}}}\n")
        });
        scales("classes and calls", &|n| {
            let classes = "class ATest extends B { def f() { ATest.a(); BTest.b() } }\n";
            classes.repeat(n)
        });
        scales("arguments and assertions", &|n| {
            let all = "a, ".repeat(n);
            let calls = "assertEquals(true, a, 'b')\n".repeat(n);
            format!("class ATest {{ def f() {{\nassertEquals({all}b)\n{calls}}} }}\n")
        });
        // each call in as many classes as there are calls
        let deep = |n: usize| {
            let open = "class ATest { def f() { BTest.a() }\n".repeat(n);
            std::hint::black_box(walk(&format!("{open}{}\n", "}".repeat(n))));
        };
        crate::scaling::assert_scales_up_to("calls in classes", deep, 100, 1_600, 4, 8);
        // a package as long as there are classes, which each have it in their full name
        let package = |n: usize| {
            let classes = "class ASpec { @IgnoreRest def b() { } }\n".repeat(n);
            let src = format!("package {}a\n{classes}", "a.".repeat(n));
            let to = "{ specificationClassNames = 'b.*' }";
            std::hint::black_box(with("A.groovy", &src, "SpockIgnoreRestUsed", to));
        };
        crate::scaling::assert_scales_up_to("a package and classes", package, 500, 8_000, 4, 8);
    }
}
