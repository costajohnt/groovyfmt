//! The rules on how classes, closures and conditions are set out: which types they name, the
//! order of static members, and what has a shorter or plainer form. None has a fix: another
//! file can see the change, or it takes a choice of name or type.

use super::ast::{
    annotations, first_named, has_modifier, is_comment, is_path, named, operator, params, unparen,
};
use super::options::{Opt, Preset, RuleOptions};
use super::themes::{
    Cx, On, arguments, block_statements, is_static, is_type, members, name_of, type_name,
};
use super::{Rule, Violation, at, quoted};
use crate::text;
use std::collections::{HashMap, HashSet};
use tree_sitter::Node;

pub(super) const RULES: &[Rule] = &[
    // Style (src/lint/style.rs)
    Rule {
        name: "CouldBeSwitchStatement",
        default: false,
        description: "three or more `if`s in a row, `else if` included, that compare the same variable or property with `==` or `instanceof`",
        why: "A `switch` names the value once, and shows that only it decides.",
        bad: "def label(code) {\n    if (code == 1) {\n        'new'\n    } else if (code == 2) {\n        'open'\n    } else if (code == 3) {\n        'closed'\n    }\n}",
        good: "def label(code) {\n    switch (code) {\n        case 1: return 'new'\n        case 2: return 'open'\n        case 3: return 'closed'\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "FactoryMethodName",
        default: false,
        description: "a method named as the option `regex` says (`build...` or `create...`) in a class not named `...Builder`, and one named `create...` in a class that is; not one with `@Override`",
        why: "A project that calls its factory methods `make...`, as CodeNarc's authors do, can find them all by name.",
        bad: "class Orders {\n    Order createOrder() {\n        new Order()\n    }\n}",
        good: "class Orders {\n    Order makeOrder() {\n        new Order()\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "GetterMethodCouldBeProperty",
        default: false,
        description: "a public `getX()` that only returns a number, string, boolean or `null`, a constant, or a name that starts with a capital; the option `ignoreMethodsWithOverrideAnnotation` leaves out those with `@Override`",
        why: "`final String x = 'a'` gives the class the same `getX()` in one line.",
        bad: "class Shop {\n    String getName() {\n        'corner'\n    }\n}",
        good: "class Shop {\n    final String name = 'corner'\n}",
        fixable: false,
    },
    Rule {
        name: "ImplementationAsType",
        default: false,
        description: "a variable, field, parameter or return type declared as a collection class such as `ArrayList` or `ConcurrentHashMap`, or as `GregorianCalendar`",
        why: "With the interface as its type (`List`, `Map`, `Calendar`), the code works with any implementation.",
        bad: "ArrayList<String> names = load()",
        good: "List<String> names = load()",
        fixable: false,
    },
    Rule {
        name: "ImplicitClosureParameter",
        default: false,
        description: "each use of `it` in a closure without parameters, and, unless the option `allowUsingItAsParameterName` is on, a parameter named `it`",
        why: "A name says what the closure gets, and still holds inside another closure.",
        bad: "orders.each { ship(it) }",
        good: "orders.each { order -> ship(order) }",
        fixable: false,
    },
    Rule {
        name: "JUnitPublicProperty",
        default: false,
        description: "a property (a field without `public`, `protected`, `private` or an annotation) of a class named `...Test`, `...Tests`, `...TestCase` or `...Spec`, unless the option `ignorePropertyNames` has it; not in a Spock spec",
        why: "Nothing outside a test class reads its fields, so they can be private.",
        bad: "class CartTest {\n    def cart = new Cart()\n}",
        good: "class CartTest {\n    private cart = new Cart()\n}",
        fixable: false,
    },
    Rule {
        name: "JavaIoPackageAccess",
        default: false,
        description: "`new File(...)`, `new FileOutputStream(...)`, `new FileReader(...)` or `new RandomAccessFile(...)`; not in test files",
        why: "The specification of Enterprise JavaBeans doesn't let a bean use the file system, which a server may not give it.",
        bad: "def orders = new File('orders.csv').readLines()",
        good: "def orders = getClass().getResource('/orders.csv').readLines()",
        fixable: false,
    },
    Rule {
        name: "NestedForLoop",
        default: false,
        description: "a `for` in another `for`",
        why: "The inner loop reads better as a method with a name, and its cost is multiplied by the outer one's.",
        bad: "for (order in orders) {\n    for (item in order.items) {\n        ship(item)\n    }\n}",
        good: "for (order in orders) {\n    shipItems(order)\n}",
        fixable: false,
    },
    Rule {
        name: "NoDouble",
        default: false,
        description: "a field, variable, parameter of a method or return type declared as `double` or `Double`",
        why: "A double can't hold 0.1 exactly, which adds up in amounts of money. Groovy's own decimals are BigDecimal.",
        bad: "double price = 0.1",
        good: "BigDecimal price = 0.1",
        fixable: false,
    },
    Rule {
        name: "ParameterReassignment",
        default: false,
        description: "a parameter of a method or closure that is assigned to with `=`",
        why: "Further down, the name no longer means what the caller passed.",
        bad: "def greet(name) {\n    name = name.trim()\n    \"Hello $name\"\n}",
        good: "def greet(name) {\n    def trimmed = name.trim()\n    \"Hello $trimmed\"\n}",
        fixable: false,
    },
    Rule {
        name: "PrivateFieldCouldBeFinal",
        default: false,
        description: "a private field without annotations that is set either where it is declared or in a constructor of its class, and nowhere else in the file; not one that `ignoreFieldNames` has, nor, with `ignoreJpaEntities`, one of a class marked `@Entity` or `@MappedSuperclass`",
        why: "`final` tells the reader that the field never changes, and other threads always see its value.",
        bad: "class Shop {\n    private List orders = []\n\n    void add(order) {\n        orders << order\n    }\n}",
        good: "class Shop {\n    private final List orders = []\n\n    void add(order) {\n        orders << order\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "StaticFieldsBeforeInstanceFields",
        default: false,
        description: "a static field below a field of the instances",
        why: "Constants and other fields of the class are easier to find when they come first.",
        bad: "class Shop {\n    String name\n    static final int LIMIT = 10\n}",
        good: "class Shop {\n    static final int LIMIT = 10\n    String name\n}",
        fixable: false,
    },
    Rule {
        name: "StaticMethodsBeforeInstanceMethods",
        default: false,
        description: "a static method below an instance method that is as visible as it (public, protected or private), unless the option `ignoreMethodNames` has it",
        why: "Methods that need no instance are easier to find when they come first.",
        bad: "class Shop {\n    def open() {\n        load()\n    }\n    static Shop of(name) {\n        new Shop(name: name)\n    }\n}",
        good: "class Shop {\n    static Shop of(name) {\n        new Shop(name: name)\n    }\n    def open() {\n        load()\n    }\n}",
        fixable: false,
    },
];

pub(super) const OPTIONS: &[RuleOptions] = &[
    RuleOptions {
        rule: "FactoryMethodName",
        options: &[Opt {
            name: "regex",
            default: Preset::Regex("(build.*|create.*)"),
            about: "the names to report",
        }],
    },
    RuleOptions {
        rule: "GetterMethodCouldBeProperty",
        options: &[Opt {
            name: "ignoreMethodsWithOverrideAnnotation",
            default: Preset::Bool(false),
            about: "leave methods with `@Override` alone",
        }],
    },
    RuleOptions {
        rule: "ImplicitClosureParameter",
        options: &[Opt {
            name: "allowUsingItAsParameterName",
            default: Preset::Bool(false),
            about: "leave `{ it -> ... }` alone",
        }],
    },
    RuleOptions {
        rule: "JUnitPublicProperty",
        options: &[Opt {
            name: "ignorePropertyNames",
            default: Preset::Names(""),
            about: "properties to leave alone",
        }],
    },
    RuleOptions {
        rule: "PrivateFieldCouldBeFinal",
        options: &[
            Opt {
                name: "ignoreFieldNames",
                default: Preset::Names(""),
                about: "fields to leave alone",
            },
            Opt {
                name: "ignoreJpaEntities",
                default: Preset::Bool(false),
                about: "leave classes marked `@Entity` or `@MappedSuperclass` alone",
            },
        ],
    },
    RuleOptions {
        rule: "StaticMethodsBeforeInstanceMethods",
        options: &[Opt {
            name: "ignoreMethodNames",
            default: Preset::Names(""),
            about: "methods to leave alone",
        }],
    },
];

const USES: On = On::of(&["ImplicitClosureParameter"]);

/// The collection classes of `java.util` and `java.util.concurrent`, and GregorianCalendar.
const IMPLEMENTATIONS: &[&str] = &[
    "ArrayList",
    "GregorianCalendar",
    "HashMap",
    "HashSet",
    "Hashtable",
    "LinkedHashMap",
    "LinkedHashSet",
    "LinkedList",
    "PriorityQueue",
    "TreeMap",
    "TreeSet",
    "Vector",
];
const CONCURRENT: &[&str] = &[
    "ArrayBlockingQueue",
    "ConcurrentHashMap",
    "ConcurrentLinkedQueue",
    "CopyOnWriteArrayList",
    "CopyOnWriteArraySet",
    "DelayQueue",
    "LinkedBlockingQueue",
    "PriorityBlockingQueue",
    "SynchronousQueue",
];

/// What the walk is in: a class, a method, a closure or a loop.
struct Scope<'t> {
    node: Node<'t>,
    kind: Kind,
    /// Of a method or closure.
    parameters: HashSet<&'t str>,
    /// Whether it is a constructor.
    constructor: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Class,
    Method,
    /// Whether it has no parameters, so that `it` is one.
    Closure(bool),
    For,
}

/// The assignments of a file that matter to PrivateFieldCouldBeFinal.
#[derive(Default)]
struct Assigned<'t> {
    /// In a constructor of the class with this id.
    built: HashSet<(usize, &'t str)>,
    /// Anywhere else, or as a named argument, which sets a property.
    set: HashSet<&'t str>,
}

/// A private field that isn't final.
struct Private<'t> {
    class: usize,
    /// Where its name is.
    id: Node<'t>,
    name: &'t str,
    has_value: bool,
    is_static: bool,
}

/// The fields of a file that the rules come back to, by the id of their class.
#[derive(Default)]
struct Fields<'t> {
    /// That PrivateFieldCouldBeFinal looks at.
    private: Vec<Private<'t>>,
    /// All of them.
    all: HashSet<(usize, &'t str)>,
    /// `static final` ones.
    constants: HashSet<(usize, &'t str)>,
}

/// A run of `if`s that compare the same thing.
struct Run<'t> {
    of: String,
    first: Node<'t>,
    count: usize,
    /// The statement that goes on with it.
    next: Option<usize>,
}

/// Every rule here, on a file.
pub(super) fn file<'t>(cx: &Cx<'t, '_>, v: &mut Vec<Violation>) {
    let src = cx.src;
    let uses = cx.on.any(USES);
    let mut around: Vec<Scope<'t>> = Vec::new();
    let mut assigned = Assigned::default();
    let mut fields = Fields::default();
    let mut runs: HashMap<usize, Run<'t>> = HashMap::new();
    let mut chained = HashSet::new();
    // where the last annotation ends: `value = 'k'` in one sets nothing
    let mut annotated = 0;
    static_methods(cx, None, &block_statements(cx.root()), v);
    crate::preorder(cx.root(), |n| {
        while around
            .pop_if(|s| s.node.end_byte() <= n.start_byte())
            .is_some()
        {}
        let kind = n.kind();
        let opens = match kind {
            k if is_type(k) || is_anonymous(n) => {
                class(cx, n, &mut fields, v);
                Some(Kind::Class)
            }
            "method_declaration" | "constructor_declaration" => {
                let class = around.iter().rev().find(|s| s.kind == Kind::Class);
                method(cx, n, class.map(|c| c.node), &fields, v);
                Some(Kind::Method)
            }
            "closure" | "lambda_expression" => {
                let parameters = child(n, "closure_parameters");
                Some(Kind::Closure(kind == "closure" && parameters.is_none()))
            }
            "for_statement" | "for_in_statement" => {
                let mut outer = around.iter().rev().take_while(|s| s.kind != Kind::Class);
                if outer.any(|s| s.kind == Kind::For) {
                    let word = n.child(0).unwrap_or(n);
                    v.push(at(word, "NestedForLoop", "A for in another for".into()));
                }
                Some(Kind::For)
            }
            _ => None,
        };
        match kind {
            "field_declaration" | "local_variable_declaration" | "multi_assignment_declaration" => {
                declaration(cx, n, v);
            }
            "closure_parameter" => parameter_of_closure(cx, n, v),
            "lambda_expression" => {
                for p in lambda_parameters(n) {
                    parameter_of_closure(cx, p, v);
                }
            }
            "object_creation_expression" => new(cx, n, v),
            "field_access" => file_system(cx, n, v),
            "identifier" if uses && text(n, src) == "it" => it(cx, n, &around, v),
            // `$it`, or `$it.a`
            "gstring_dollar_interpolation" if uses => {
                let t = text(n, src).trim_start_matches('$');
                if t.split('.').next() == Some("it") {
                    it(cx, n, &around, v);
                }
            }
            "if_statement" => condition(cx, n, &mut chained, &mut runs, v),
            "annotation" => annotated = annotated.max(n.end_byte()),
            _ if n.start_byte() < annotated => {}
            "assignment_expression" => {
                let left = n.child_by_field_name("left");
                let name = left.and_then(|l| assignment(src, l, &around, &mut assigned));
                let plain = left.zip(n.child_by_field_name("right"));
                if let (Some(name), Some((l, r))) = (name, plain)
                    && src[l.end_byte()..r.start_byte()]
                        .trim_start()
                        .starts_with('=')
                    && parameter(&around, name)
                {
                    v.push(at(
                        l,
                        "ParameterReassignment",
                        format!("The parameter {} gets another value", quoted(name)),
                    ));
                }
            }
            "multi_assignment_expression" => {
                let mut c = n.walk();
                for l in n.children_by_field_name("left", &mut c) {
                    assignment(src, l, &around, &mut assigned);
                }
            }
            "update_expression" | "unary_update_expression" => {
                if let Some(x) = n.child_by_field_name("operand") {
                    assignment(src, x, &around, &mut assigned);
                }
            }
            // `new A(name: b)` sets a property
            "named_argument" | "map_entry" => {
                if let Some(key) = n.child(0) {
                    assigned
                        .set
                        .insert(text(key, src).trim_matches(['\'', '"']));
                }
            }
            _ => {}
        }
        if let Some(kind) = opens {
            let class = around.iter().rev().find(|s| s.kind == Kind::Class);
            let method = kind != Kind::Method || is_method(src, n, class.map(|c| c.node));
            around.push(Scope {
                node: n,
                kind,
                parameters: declared(src, n, kind),
                constructor: !method,
            });
        }
        true
    });
    // a constructor can only set the final fields of its own class
    let elsewhere = assigned.built.iter().filter(|b| !fields.all.contains(*b));
    assigned.set.extend(elsewhere.map(|(_, name)| *name));
    for f in fields.private {
        let built = assigned.built.contains(&(f.class, f.name));
        // nor static ones, which only the class itself can set
        let once = f.has_value != built && !(f.is_static && built);
        if once && !assigned.set.contains(f.name) {
            v.push(at(
                f.id,
                "PrivateFieldCouldBeFinal",
                format!("{} is never set again, so it can be final", quoted(f.name)),
            ));
        }
    }
}

fn child<'t>(n: Node<'t>, kind: &str) -> Option<Node<'t>> {
    let mut c = n.walk();
    n.named_children(&mut c).find(|k| k.kind() == kind)
}

pub(super) fn is_anonymous(n: Node) -> bool {
    n.kind() == "object_creation_expression" && n.child_by_field_name("body").is_some()
}

/// Whether `n` is a method of `class`, or of the script without one. The grammar also reads
/// `static a() { }`, without a type, as a constructor.
fn is_method(src: &str, n: Node, class: Option<Node>) -> bool {
    n.kind() == "method_declaration"
        || n.kind() == "constructor_declaration"
            && class.is_none_or(|c| !is_type(c.kind()) || name_of(src, c) != name_of(src, n))
}

/// The parameters of a lambda, `a -> b` or `(a, b) -> c`.
pub(super) fn lambda_parameters(n: Node) -> Vec<Node> {
    let Some(p) = n.child_by_field_name("parameters") else {
        return Vec::new();
    };
    if p.kind() == "formal_parameter" {
        return vec![p];
    }
    let mut c = p.walk();
    let all = p.named_children(&mut c);
    all.filter(|p| p.kind() == "formal_parameter").collect()
}

/// The name of a parameter; the one of `a -> b` is no more than that.
pub(super) fn parameter_name<'t>(src: &'t str, p: Node<'t>) -> &'t str {
    text(p.child_by_field_name("name").unwrap_or(p), src)
}

/// The parameters of a method or closure.
fn declared<'t>(src: &'t str, n: Node<'t>, kind: Kind) -> HashSet<&'t str> {
    match kind {
        Kind::Method => params(n).into_iter().map(|p| name_of(src, p)).collect(),
        Kind::Closure(_) if n.kind() == "lambda_expression" => {
            let all = lambda_parameters(n).into_iter();
            all.map(|p| parameter_name(src, p)).collect()
        }
        Kind::Closure(_) => child(n, "closure_parameters").map_or_else(HashSet::new, |p| {
            named(p).into_iter().map(|p| name_of(src, p)).collect()
        }),
        _ => HashSet::new(),
    }
}

/// ImplementationAsType and ImplicitClosureParameter, on a parameter of a closure or lambda.
fn parameter_of_closure(cx: &Cx, n: Node, v: &mut Vec<Violation>) {
    const RULE: &str = "ImplicitClosureParameter";
    implementation(cx, n.child_by_field_name("type"), v);
    if parameter_name(cx.src, n) == "it"
        && cx.on.any(USES)
        && !cx.options.bool(RULE, "allowUsingItAsParameterName")
    {
        v.push(at(
            n.child_by_field_name("name").unwrap_or(n),
            RULE,
            "`it` is the name of the parameter that isn't declared".into(),
        ));
    }
}

/// Whether `name` is a parameter where the walk is.
fn parameter(around: &[Scope], name: &str) -> bool {
    let scopes = around.iter().rev().take_while(|s| s.kind != Kind::Class);
    scopes.into_iter().any(|s| s.parameters.contains(name))
}

/// Notes that `left` is set, and says what plain name it is.
fn assignment<'t>(
    src: &'t str,
    left: Node<'t>,
    around: &[Scope<'t>],
    assigned: &mut Assigned<'t>,
) -> Option<&'t str> {
    let left = unparen(left);
    let (name, own) = match left.kind() {
        "identifier" => (text(left, src), true),
        "field_access" | "direct_field_access_expression" | "safe_navigation_expression" => {
            let on = left.child(0).map(|o| text(o, src));
            let t = text(left, src);
            let name = t.rsplit(['.', '@']).next().unwrap_or(t).trim();
            (name.trim_matches(['\'', '"']), on == Some("this"))
        }
        // `this['a'] = b`, which can't set a final field in a constructor either
        "subscript_expression" => {
            let on = left.child_by_field_name("object")?;
            let key = left.child_by_field_name("index")?;
            if text(on, src) == "this" && key.kind() == "string_literal" {
                assigned
                    .set
                    .insert(text(key, src).trim_matches(['\'', '"']));
            }
            return None;
        }
        _ => return None,
    };
    let plain = left.kind() == "identifier";
    if plain && parameter(around, name) {
        return Some(name);
    }
    // a closure can't set a final field, even in a constructor
    let scope = around.iter().rev().find(|s| s.kind != Kind::For);
    let class = around.iter().rev().find(|s| s.kind == Kind::Class);
    match (scope, class) {
        (Some(s), Some(class)) if own && s.constructor => {
            assigned.built.insert((class.node.id(), name));
        }
        _ => {
            assigned.set.insert(name);
        }
    }
    plain.then_some(name)
}

/// NoDouble, or NoFloat (of `classes`), where `t` is that type, and what it is called.
fn floating(cx: &Cx, t: Option<Node>) -> Option<(&'static str, &'static str)> {
    let t = text(t?, cx.src);
    match t.strip_prefix("java.lang.").unwrap_or(t) {
        "double" | "Double" => Some(("NoDouble", "double")),
        "float" | "Float" => Some(("NoFloat", "float")),
        _ => None,
    }
}

fn not_exact(
    n: Node,
    (rule, is): (&'static str, &str),
    what: &str,
    name: &str,
    v: &mut Vec<Violation>,
) {
    let name = quoted(name);
    v.push(at(
        n,
        rule,
        format!("The {what} {name} is a {is}; use a BigDecimal"),
    ));
}

/// ImplementationAsType, on the type of anything declared.
fn implementation(cx: &Cx, t: Option<Node>, v: &mut Vec<Violation>) {
    let Some(t) = t.filter(|t| {
        matches!(
            t.kind(),
            "type_identifier" | "generic_type" | "qualified_type"
        )
    }) else {
        return;
    };
    let base = t.child_by_field_name("base").unwrap_or(t);
    let simple = text(base, cx.src).rsplit('.').next().unwrap_or("").trim();
    let package = if IMPLEMENTATIONS.contains(&simple) {
        "java.util"
    } else if CONCURRENT.contains(&simple) {
        "java.util.concurrent"
    } else {
        return;
    };
    if cx.is_jdk(&type_name(cx.src, t), package, simple) {
        v.push(at(
            t,
            "ImplementationAsType",
            format!("Declare this as the interface that {simple} implements"),
        ));
    }
}

/// NoDouble, NoFloat and ImplementationAsType, on a field or variable.
fn declaration<'t>(cx: &Cx<'t, '_>, n: Node<'t>, v: &mut Vec<Violation>) {
    let t = n.child_by_field_name("type");
    implementation(cx, t, v);
    if n.kind() == "multi_assignment_declaration" {
        // in `def (int a, float b, c) = d` each type is of the name after it
        let mut is = None;
        let mut c = n.walk();
        for d in n.named_children(&mut c) {
            if d.kind() == "variable_declarator" {
                if let Some(is) = is.take() {
                    let name = d.child_by_field_name("name").unwrap_or(d);
                    not_exact(name, is, "variable", text(name, cx.src), v);
                }
            } else {
                is = floating(cx, Some(d));
            }
        }
        return;
    }
    let Some(is) = floating(cx, t) else {
        return;
    };
    let what = if n.kind() == "field_declaration" {
        "field"
    } else {
        "variable"
    };
    let mut c = n.walk();
    for name in n.children_by_field_name("name", &mut c) {
        not_exact(name, is, what, text(name, cx.src), v);
    }
    for d in n.named_children(&mut c) {
        if d.kind() == "variable_declarator" {
            let name = d.child_by_field_name("name").unwrap_or(d);
            not_exact(name, is, what, text(name, cx.src), v);
        }
    }
}

fn method<'t>(
    cx: &Cx<'t, '_>,
    n: Node<'t>,
    class: Option<Node<'t>>,
    fields: &Fields<'t>,
    v: &mut Vec<Violation>,
) {
    let src = cx.src;
    let name = name_of(src, n);
    let id = n.child_by_field_name("name").unwrap_or(n);
    for p in params(n) {
        let t = p.child_by_field_name("type");
        implementation(cx, t, v);
        if let Some(is) = floating(cx, t) {
            let id = p.child_by_field_name("name").unwrap_or(p);
            not_exact(id, is, "parameter", name_of(src, p), v);
        }
    }
    if !is_method(src, n, class) {
        return;
    }
    let returned = n.child_by_field_name("return_type");
    implementation(cx, returned, v);
    if let Some(is) = floating(cx, returned) {
        not_exact(id, is, "result of", name, v);
    }
    factory(cx, n, class, v);
    getter(cx, n, class, fields, v);
}

fn factory(cx: &Cx, n: Node, class: Option<Node>, v: &mut Vec<Violation>) {
    const RULE: &str = "FactoryMethodName";
    let name = name_of(cx.src, n);
    // a sentence: `def "create a book"()`, the feature of a Spock specification
    if name.starts_with(['\'', '"']) {
        return;
    }
    let in_builder = class.is_some_and(|c| name_of(cx.src, c).ends_with("Builder"));
    if !(in_builder && name.starts_with("build"))
        && cx.on.any(FACTORY)
        && cx
            .options
            .regex(RULE, "regex")
            .is_some_and(|re| re.matches(name))
        && !annotations(cx.src, n).contains(&"Override")
    {
        let id = n.child_by_field_name("name").unwrap_or(n);
        let instead = if in_builder { "build..." } else { "make..." };
        v.push(at(
            id,
            RULE,
            format!("Name the factory method {} {instead}", quoted(name)),
        ));
    }
}

const FACTORY: On = On::of(&["FactoryMethodName"]);

fn getter(cx: &Cx, n: Node, class: Option<Node>, fields: &Fields, v: &mut Vec<Violation>) {
    const RULE: &str = "GetterMethodCouldBeProperty";
    let src = cx.src;
    let name = name_of(src, n);
    let is_getter = name
        .strip_prefix("get")
        .is_some_and(|p| p.starts_with(|c: char| c.is_ascii_uppercase()));
    if !is_getter || !params(n).is_empty() || visibility(cx, n) != PUBLIC {
        return;
    }
    // an interface has constants, no properties
    if class.is_some_and(|c| c.kind() == "interface_declaration") {
        return;
    }
    let Some(body) = n.child_by_field_name("body") else {
        return;
    };
    let [s] = block_statements(body)[..] else {
        return;
    };
    let Some(x) = matches!(s.kind(), "expression_statement" | "return_statement")
        .then(|| first_named(s))
        .flatten()
        .map(unparen)
    else {
        return;
    };
    let constant = match x.kind() {
        "number_literal" | "boolean_literal" | "null_literal" => true,
        "string_literal" => !super::has_interpolation(x),
        "unary_expression" => {
            operator(x) == "-"
                && x.child_by_field_name("operand")
                    .is_some_and(|o| o.kind() == "number_literal")
        }
        "identifier" => {
            let t = text(x, src);
            t.starts_with(|c: char| c.is_ascii_uppercase())
                || class.is_some_and(|c| fields.constants.contains(&(c.id(), t)))
        }
        _ => false,
    };
    let ignored = || {
        cx.options.bool(RULE, "ignoreMethodsWithOverrideAnnotation")
            && annotations(src, n).contains(&"Override")
    };
    if constant && !ignored() {
        let mut property = name[3..].to_string();
        // `getURL` is the property `URL`
        if !property[1..].starts_with(char::is_uppercase) {
            property[..1].make_ascii_lowercase();
        }
        v.push(at(
            n.child_by_field_name("name").unwrap_or(n),
            RULE,
            format!("This could be the final property {}", quoted(&property)),
        ));
    }
}

pub(super) const PUBLIC: usize = 0;
const VISIBLE: [&str; 3] = ["public", "protected", "private"];

/// Where in `VISIBLE` a method is, or past its end for one with `@PackageScope`.
pub(super) fn visibility(cx: &Cx, m: Node) -> usize {
    if has_modifier(m, "protected") {
        1
    } else if has_modifier(m, "private") {
        2
    } else if annotations(cx.src, m).contains(&"PackageScope") {
        VISIBLE.len()
    } else {
        PUBLIC
    }
}

/// The rules on the members of a class.
fn class<'t>(cx: &Cx<'t, '_>, n: Node<'t>, fields: &mut Fields<'t>, v: &mut Vec<Violation>) {
    let src = cx.src;
    let all = members(n);
    static_methods(cx, Some(n), &all, v);
    let name = if is_type(n.kind()) {
        name_of(src, n)
    } else {
        ""
    };
    let is_test = ["Test", "Tests", "TestCase", "Spec"]
        .iter()
        .any(|e| name.ends_with(e))
        || cx
            .options
            .is_set("JUnitPublicProperty", "applyToClassNames");
    let is_test = is_test && !super::spock::is_spec(src, n, &all);
    let entity = cx
        .options
        .bool("PrivateFieldCouldBeFinal", "ignoreJpaEntities")
        && annotations(src, n)
            .iter()
            .any(|a| matches!(*a, "Entity" | "MappedSuperclass"));
    let mut instance = false;
    for f in all.iter().filter(|m| m.kind() == "field_declaration") {
        // asked once for all the names of the declaration
        let fixed = n.kind() == "interface_declaration" || is_static(*f);
        let constant = fixed && has_modifier(*f, "final");
        let marked = annotations(src, *f);
        let property = !VISIBLE.iter().any(|m| has_modifier(*f, m)) && marked.is_empty();
        let could = !entity
            && marked.iter().all(|a| *a == "SuppressWarnings")
            && has_modifier(*f, "private")
            && !has_modifier(*f, "final")
            && !has_modifier(*f, "volatile");
        let mut c = f.walk();
        let declared = f.named_children(&mut c);
        let declared = declared.filter(|d| d.kind() == "variable_declarator");
        let first = f.child_by_field_name("name").map(|_| *f);
        for d in first.into_iter().chain(declared) {
            let Some(id) = d.child_by_field_name("name") else {
                continue;
            };
            let name = text(id, src);
            fields.all.insert((n.id(), name));
            if constant {
                fields.constants.insert((n.id(), name));
            }
            if fixed && instance {
                v.push(at(
                    id,
                    "StaticFieldsBeforeInstanceFields",
                    format!(
                        "The static field {} is below an instance field",
                        quoted(name)
                    ),
                ));
            }
            if property
                && is_test
                && !cx
                    .options
                    .names("JUnitPublicProperty", "ignorePropertyNames", name)
            {
                v.push(at(
                    id,
                    "JUnitPublicProperty",
                    format!("The property {} of a test can be private", quoted(name)),
                ));
            }
            if could
                && !cx
                    .options
                    .names("PrivateFieldCouldBeFinal", "ignoreFieldNames", name)
            {
                let value = d.child_by_field_name("value").is_some();
                fields.private.push(Private {
                    class: n.id(),
                    id,
                    name,
                    has_value: value,
                    is_static: fixed,
                });
            }
        }
        instance |= !fixed;
    }
}

/// StaticMethodsBeforeInstanceMethods, on the members of a class or a script's statements.
fn static_methods(cx: &Cx, class: Option<Node>, all: &[Node], v: &mut Vec<Violation>) {
    const RULE: &str = "StaticMethodsBeforeInstanceMethods";
    let mut instance = [false; VISIBLE.len() + 1];
    let methods = all
        .iter()
        .filter(|m| m.kind().ends_with("_declaration") && is_method(cx.src, **m, class));
    for m in methods {
        let name = name_of(cx.src, *m);
        if cx.options.names(RULE, "ignoreMethodNames", name) {
            continue;
        }
        let i = visibility(cx, *m);
        if !is_static(*m) {
            instance[i] = true;
        } else if instance[i] {
            v.push(at(
                m.child_by_field_name("name").unwrap_or(*m),
                RULE,
                format!(
                    "The static method {} is below an instance method as visible as it",
                    quoted(name)
                ),
            ));
        }
    }
}

/// JavaIoPackageAccess, on a `new`.
fn new(cx: &Cx, n: Node, v: &mut Vec<Violation>) {
    let Some(t) = n.child_by_field_name("type") else {
        return;
    };
    let simple = text(t, cx.src).rsplit('.').next().unwrap_or("").trim();
    let counts = match simple {
        "File" | "FileOutputStream" => 1..=2,
        "FileReader" => 1..=1,
        "RandomAccessFile" => 2..=2,
        _ => return,
    };
    if !cx.in_test_file()
        && counts.contains(&arguments(n).len())
        && cx.is_jdk(&type_name(cx.src, t), "java.io", simple)
    {
        v.push(at(
            t,
            "JavaIoPackageAccess",
            format!("A new {simple} uses the file system directly"),
        ));
    }
}

/// JavaIoPackageAccess, on `FileSystem.a`.
fn file_system(cx: &Cx, n: Node, v: &mut Vec<Violation>) {
    if n.child_by_field_name("object")
        .is_some_and(|o| text(o, cx.src) == "FileSystem")
        && !cx.in_test_file()
        && cx.is_jdk("FileSystem", "java.io", "FileSystem")
    {
        v.push(at(
            n,
            "JavaIoPackageAccess",
            "java.io.FileSystem is not for use outside of the JDK".into(),
        ));
    }
}

/// ImplicitClosureParameter, on the name `it`.
fn it(cx: &Cx, n: Node, around: &[Scope], v: &mut Vec<Violation>) {
    let closure = around.iter().rev().find(|s| s.kind != Kind::For);
    if closure.is_none_or(|s| s.kind != Kind::Closure(true)) {
        return;
    }
    // a member, a key or a method of that name
    let other = cx.parent(n).is_some_and(|p| {
        let is = |field| p.child_by_field_name(field) == Some(n);
        match p.kind() {
            "field_access" => is("field"),
            "safe_navigation_expression" => is("property"),
            "method_invocation" => is("function"),
            "command_chain" => is("receiver"),
            "map_entry" | "named_argument" => p.child(0) == Some(n),
            "gstring_dollar_interpolation" => true,
            _ => is("name"),
        }
    });
    if !other {
        v.push(at(
            n,
            "ImplicitClosureParameter",
            "Give the parameter of this closure a name".into(),
        ));
    }
}

/// What an `if` compares with `==` or `instanceof`, without spaces.
fn compared(src: &str, n: Node) -> Option<String> {
    let c = unparen(n.child_by_field_name("condition")?);
    let left = match c.kind() {
        "binary_expression" if operator(c) == "==" => c.child_by_field_name("left")?,
        "instanceof_expression" if operator(c) == "instanceof" => c.child_by_field_name("value")?,
        _ => return None,
    };
    let left = unparen(left);
    let short = left.byte_range().len() <= 200;
    (short && is_path(left)).then(|| text(left, src).split_whitespace().collect())
}

/// CouldBeSwitchStatement, on an `if` and those that go on from it.
fn condition<'t>(
    cx: &Cx<'t, '_>,
    n: Node<'t>,
    chained: &mut HashSet<usize>,
    runs: &mut HashMap<usize, Run<'t>>,
    v: &mut Vec<Violation>,
) {
    let mut other = n.child_by_field_name("alternative");
    // the walk comes to the outer one first
    if let Some(o) = other.filter(|o| o.kind() == "if_statement") {
        chained.insert(o.id());
    }
    if chained.contains(&n.id()) {
        return;
    }
    let Some(parent) = cx.parent(n) else { return };
    let run = runs.remove(&parent.id());
    let mut run = run.filter(|r| r.next == Some(n.id()));
    let mut one = Some(n);
    while let Some(i) = one {
        match (compared(cx.src, i), &mut run) {
            (Some(x), Some(r)) if x == r.of => r.count += 1,
            (Some(of), _) => {
                run = Some(Run {
                    of,
                    first: i,
                    count: 1,
                    next: None,
                });
            }
            (None, _) => run = None,
        }
        if let Some(r) = run.as_ref().filter(|r| r.count == 3) {
            v.push(at(
                r.first.child_by_field_name("condition").unwrap_or(r.first),
                "CouldBeSwitchStatement",
                format!(
                    "This and the next ifs could be a switch on {}",
                    quoted(&r.of)
                ),
            ));
        }
        one = other.filter(|o| o.kind() == "if_statement");
        other = one.and_then(|o| o.child_by_field_name("alternative"));
    }
    if let Some(mut r) = run {
        let mut next = cx.after(n);
        while let Some(c) = next.filter(|c| is_comment(*c)) {
            next = cx.after(c);
        }
        r.next = next.map(|x| x.id());
        runs.insert(parent.id(), r);
    }
}

#[cfg(test)]
mod tests {
    use crate::lint::options::tests::lines as with;
    use crate::lint::themes::tests::{lines, lines_in, walk};

    /// The lines of `src` with a report, as many times as it has some.
    fn found(rule: &str, src: &str) -> Vec<usize> {
        lines(src, rule)
    }

    #[test]
    fn switches() {
        let rule = "CouldBeSwitchStatement";
        let ifs = |tests: &[&str], sep: &str| {
            let all: Vec<String> = tests
                .iter()
                .map(|t| format!("if ({t}) {{ b() }}"))
                .collect();
            format!("def f(x) {{\n{}\n}}\n", all.join(sep))
        };
        for (tests, sep) in [
            (vec!["x == 1", "x == 2", "x == 3"], " else "),
            (vec!["x == 1", "x == 2", "x == 3", "x == 4"], "\n"),
            (vec!["x.y == 1", "x . y == 2", "(x.y) == 3"], "\n// a\n"),
            (vec!["x instanceof A", "x == 2", "x instanceof C"], " else "),
        ] {
            assert_eq!(found(rule, &ifs(&tests, sep)), [2], "{tests:?}");
        }
        assert_eq!(
            found(rule, &ifs(&["y == 1", "x == 1", "x == 2", "x == 3"], "\n")),
            [3]
        );
        for (tests, sep) in [
            (vec!["x == 1", "x == 2"], " else "),
            (vec!["x == 1", "y == 2", "x == 3"], " else "),
            (vec!["x == 1", "x != 2", "x == 3"], " else "),
            (vec!["x == 1", "x == 2", "x == 3"], "\nc()\n"),
            (vec!["x == 1", "x == 2", "x == 3"], " else { c() }\n"),
            (vec!["x() == 1", "x() == 2", "x() == 3"], " else "),
            (vec!["1 == x", "1 == y", "1 == z"], " else "),
            (vec!["!(x instanceof A)", "x == 2", "x == 3"], " else "),
        ] {
            let src = ifs(&tests, sep);
            if sep.contains("{ c() }") {
                // the last `else` goes on with the next `if`
                assert_eq!(found(rule, &src), [2]);
                continue;
            }
            assert!(found(rule, &src).is_empty(), "{tests:?} {sep}");
        }
        let inside = "if (x == 1) {\nif (x == 2) { if (x == 3) { a() } }\n}\n";
        assert!(found(rule, inside).is_empty());
    }

    #[test]
    fn factories() {
        let rule = "FactoryMethodName";
        let src = "class A {\n  def createA() { }\n  static A buildA() { }\n  def makeA() { }\n  def recreate() { }\n  @Override def createB() { }\n}\n";
        assert_eq!(found(rule, src), [2, 3]);
        let src = "class ABuilder {\n  def createA() { }\n  A build() { }\n}\n";
        assert_eq!(found(rule, src), [2]);
        assert_eq!(found(rule, "def createA() { }\n"), [1]);
        let src = "class ASpec {\n  def 'create a book'() { }\n  void \"build() works\"() { }\n}\n";
        assert!(found(rule, src).is_empty());
        assert_eq!(
            with(
                "A.groovy",
                "class A {\n  def makeA() { }\n  def createA() { }\n}\n",
                rule,
                "{ regex = 'make.*' }"
            ),
            [2]
        );
    }

    #[test]
    fn getters() {
        let rule = "GetterMethodCouldBeProperty";
        let class =
            |m: &str| format!("class A {{\n  static final b = 1\n  static c = 2\n  {m}\n}}\n");
        for m in [
            "String getName() { 'a' }",
            "int getX() { return -1 }",
            "def getX() { null }",
            "static getX() { true }",
            "def getX() { B }",
            "def getX() { return b }",
            "@Override def getX() { 1 }",
        ] {
            assert_eq!(found(rule, &class(m)), [4], "{m}");
        }
        let src =
            "interface A {\n  default int getX() { 1 }\n}\ntrait B {\n  int getX() { 1 }\n}\n";
        assert_eq!(found(rule, src), [5]);
        // the names Groovy has for them
        for (m, property) in [
            ("getName", "name"),
            ("getX", "x"),
            ("getURL", "URL"),
            ("getUrl", "url"),
            ("getX1", "x1"),
        ] {
            let all = crate::lint::lint(&class(&format!("def {m}() {{ 1 }}"))).unwrap();
            let v = all.into_iter().find(|v| v.rule == rule).expect(m);
            assert_eq!(
                v.message,
                format!("This could be the final property {property}")
            );
        }
        for m in [
            "def getX() { \"a$b\" }",
            "def getX() { c }",
            "def getX(a) { 1 }",
            "private getX() { 1 }",
            "protected getX() { 1 }",
            "def getX() { a(); 1 }",
            "def getX() { [] }",
            "def get() { 1 }",
            "def getter() { 1 }",
            "def x() { 1 }",
            "abstract getX()",
            "def getX() { }",
        ] {
            assert!(found(rule, &class(m)).is_empty(), "{m}");
        }
        let to = "{ ignoreMethodsWithOverrideAnnotation = true }";
        let src = class("@Override def getX() { 1 }\ndef getY() { 1 }");
        assert_eq!(with("A.groovy", &src, rule, to), [5]);
    }

    #[test]
    fn implementations() {
        let rule = "ImplementationAsType";
        let src = "import java.util.concurrent.ConcurrentHashMap\nclass A {\n  private HashMap<String, List> a\n  TreeSet b() { }\n  A(LinkedList c) { }\n  def d(java.util.ArrayList e) {\n    ConcurrentHashMap f = g()\n    h.each { Vector i -> i }\n    for (HashSet j = k; j; l()) { }\n  }\n}\n";
        assert_eq!(found(rule, src), [3, 4, 5, 6, 7, 8, 9]);
        for src in [
            "def a = new ArrayList()\n",
            "List a = b as ArrayList\n",
            "Map<String, ArrayList> a\n",
            "import a.b.HashMap\nHashMap c = d\n",
            "a.b.ArrayList c = d\n",
            "ArrayList[] a = b\n",
        ] {
            assert!(found(rule, src).is_empty(), "{src}");
        }
    }

    #[test]
    fn implicit_parameters() {
        let rule = "ImplicitClosureParameter";
        let src = "a.each { b(it) }\na.each {\n  it.c + d.it\n  b(it: 1) { x -> it }\n  \"$it ${it.e} it\"\n}\na.each { it -> b }\n";
        assert_eq!(found(rule, src), [1, 3, 5, 5, 7]);
        for src in [
            "a.each { b -> c(b) }\n",
            "a.each { -> it }\n",
            "def it = 1\nb(it)\n",
            "a.each { b.it() }\n",
            "a.each { it('b') }\n",
            "def f(it) { it }\n",
            "a.each(b -> c(b))\n",
        ] {
            assert!(found(rule, src).is_empty(), "{src}");
        }
        assert_eq!(found(rule, "a.b(it -> c)\na.b((it) -> c)\n"), [1, 2]);
        let to = "{ allowUsingItAsParameterName = true }";
        assert_eq!(with("A.groovy", src, rule, to), [1, 3, 5, 5]);
    }

    #[test]
    fn properties_of_tests() {
        let rule = "JUnitPublicProperty";
        let class = |name: &str| {
            format!(
                "class {name} {{\n  def a = 1\n  static final B = 1, c\n  private d\n  public e\n  protected f\n  @PackageScope g\n  @Rule h\n}}\n"
            )
        };
        assert_eq!(found(rule, &class("ATest")), [2, 3, 3]);
        assert_eq!(found(rule, &class("ASpec")), [2, 3, 3]);
        assert!(found(rule, &class("A")).is_empty());
        assert!(found(rule, &class("ASpec extends Specification")).is_empty());
        let feature = "class ATest extends ABase {\n  def a\n  def b() { expect: a }\n}\n";
        assert!(found(rule, feature).is_empty());
        let to = "{ ignorePropertyNames = 'a,B' }";
        assert_eq!(with("A.groovy", &class("ATest"), rule, to), [3]);
    }

    #[test]
    fn files() {
        let rule = "JavaIoPackageAccess";
        for src in [
            "a = new File('b')\n",
            "a = new java.io.File(b, 'c')\n",
            "new FileOutputStream('b', true)\n",
            "new FileReader('b')\n",
            "new RandomAccessFile('b', 'r')\n",
            "a = FileSystem.fileSystem\n",
        ] {
            assert_eq!(found(rule, src), [1], "{src}");
            assert!(lines_in("ATest.groovy", src, rule).is_empty(), "{src}");
        }
        for src in [
            "import a.File\nnew File('b')\n",
            "import java.nio.file.FileSystem\nFileSystem.a\n",
            "new File()\n",
            "new FileWriter('b')\n",
            "File a = b\n",
            "new a.File('b')\n",
        ] {
            assert!(found(rule, src).is_empty(), "{src}");
        }
    }

    #[test]
    fn loops() {
        let rule = "NestedForLoop";
        let src = "for (a in b) {\n  for (int i = 0; i < 1; i++) {\n    c.each {\n      for (d : e) f()\n    }\n  }\n}\n";
        assert_eq!(found(rule, src), [2, 4]);
        let src = "for (a in b) { c() }\nfor (a in b) { while (c) { d() } }\nfor (a in b) { new C() {\n def f() { for (d in e) g() } } }\n";
        assert!(found(rule, src).is_empty());
    }

    #[test]
    fn doubles() {
        let rule = "NoDouble";
        let src = "class A {\n  double a\n  private Double b = 1, c\n  java.lang.Double d(double e,\n    int f) {\n    double g = 1\n    def (double h, i) = f\n  }\n  A(Double j) { }\n}\n";
        assert_eq!(found(rule, src), [2, 3, 3, 4, 4, 6, 7, 9]);
        for src in [
            "BigDecimal a = 1\n",
            "a = (double) b\n",
            "double[] a = b\n",
            "def a = 1.0d\n",
        ] {
            assert!(found(rule, src).is_empty(), "{src}");
        }
        assert_eq!(found(rule, "double a = 1, b\n"), [1, 1]);
        let several = "def (int a, double b, c) = d\n";
        assert_eq!(found(rule, several), [1]);
        let rule = "NoFloat";
        let src = "class A {\n  float a\n  java.lang.Float b(Float c) {\n    float d = 1, e\n    def f = 1.0f\n  }\n  double g\n  float[] h\n}\n";
        assert_eq!(found(rule, src), [2, 3, 3, 4, 4]);
    }

    #[test]
    fn parameters() {
        let rule = "ParameterReassignment";
        let src = "def f(a, b) {\n  a = 1\n  c.each { d ->\n    d = 2\n    b = 3\n  }\n}\nclass A { A(e) {\n  e = 1 } }\n";
        assert_eq!(found(rule, src), [2, 4, 5, 9]);
        assert_eq!(
            found(rule, "a(b -> b = 2)\na((b, c) -> { c = 2 })\n"),
            [1, 2]
        );
        for src in [
            "def f(a) { a += 1; a.b = 2; a[0] = 3; b = a; this.a = 4 }\n",
            "def f(a) { new B() { def g() { a = 1 } } }\n",
            "def f(a) { }\na = 1\n",
            "def f(a) { a == 1 }\n",
            "a = 1\nb(c -> a = 2)\n",
            "@CachePut(value = 'k', key = { key })\ndef f(key, value) { }\n",
        ] {
            assert!(found(rule, src).is_empty(), "{src}");
        }
    }

    #[test]
    fn fields_that_never_change() {
        let rule = "PrivateFieldCouldBeFinal";
        let class =
            |rest: &str| format!("class A {{\n  private a = 1\n  private b\n  {rest}\n}}\n");
        assert_eq!(found(rule, &class("def f() { a.b() }")), [2]);
        assert_eq!(found(rule, &class("A(c) { b = c }")), [2, 3]);
        assert_eq!(found(rule, &class("A(c) { this.b = c }")), [2, 3]);
        // the parameter, not the field
        assert_eq!(found(rule, &class("A(b) { b = 1 }")), [2]);
        // Groovy 2.4 to 5 compile and run these with `final`
        for rest in [
            "A() { b = 1 }\n  A(int c) { }",
            "A() { this(1); b = 1 }\n  A(int c) { b = c }",
            "A() { b = 1; b = 2 }",
            "A() { for (c in 1..3) { b = c } }",
            "A() { b += 1 }",
            "A() { b++ }",
            "A(c) { if (c) { b = 1 } }",
        ] {
            assert_eq!(found(rule, &class(rest)), [2, 3], "{rest}");
        }
        // an annotation's `b = 1` sets nothing, nor does a key of something else
        for rest in [
            "@C(a = 1) def f() { }",
            "@C(a = { a: 1 }) def f() { }",
            "def f() { c['a'] = 1 }",
            "def f() { this['c'] = 1 }",
        ] {
            assert_eq!(found(rule, &class(rest)), [2], "{rest}");
        }
        // and none of these
        let own =
            "class A {\n  private a = 1\n  class B {\n    private a\n    B() { a = 2 }\n  }\n}\n";
        assert_eq!(found(rule, own), [2, 4]);
        for src in [
            "class A { private static int a; A() { a = 1 } }\n",
            "class A { private int a = 1; class B { B() { a = 2 } } }\n",
            "class A { private a; A() { b { a = 1 } } }\n",
            "class A { private a; A() { new B() { def c() { a = 1 } } } }\n",
        ] {
            assert!(found(rule, src).is_empty(), "{src}");
        }
        for rest in [
            "A() { c { b = 1 } }\ndef f() { a = 2 }",
            "A() { a = 1 }",
            "def f() { a++ }",
            "def f() { --a }",
            "def f() { a += 1 }",
            "def f() { this.a = 2 }",
            "def f() { this.@a = 2 }",
            "def f() { this['a'] = 2 }",
            "def f() { this[\"a\"] += 2 }",
            "A() { this['a'] = 2 }",
            "def f(A c) { c.a = 2 }",
            "def f() { (a, c) = [1, 2] }",
            "static f() { new A(a: 1) }",
            "class B { def f() { a = 2 } }",
        ] {
            assert!(found(rule, &class(rest)).is_empty(), "{rest}");
        }
        for field in [
            "private final a = 1",
            "def a = 1",
            "protected a = 1",
            "@Option private a = 1",
            "private volatile a = 1",
            "private a",
        ] {
            assert!(
                found(rule, &format!("class A {{ {field} }}\n")).is_empty(),
                "{field}"
            );
        }
        let src = "@Entity class A {\n  private a = 1\n}\nclass B {\n  private a = 1\n  private c = 1\n}\n";
        assert_eq!(found(rule, src), [2, 5, 6]);
        let to = "{ ignoreJpaEntities = true, ignoreFieldNames = 'c' }";
        assert_eq!(with("A.groovy", src, rule, to), [5]);
    }

    #[test]
    fn static_members_first() {
        let rule = "StaticFieldsBeforeInstanceFields";
        let src = "class A {\n  static a\n  def b\n  private static final c = 1\n  static d\n  class B { static e }\n}\n";
        assert_eq!(found(rule, src), [4, 5]);
        assert!(found(rule, "interface A { int B = 1; static int C = 2 }\n").is_empty());
        let rule = "StaticMethodsBeforeInstanceMethods";
        let src = "class A {\n  static a() { }\n  def b() { }\n  private static c() { }\n  private d() { }\n  private static e() { }\n  static f() { }\n}\nclass B { static g() { } }\n";
        assert_eq!(found(rule, src), [6, 7]);
        assert_eq!(found(rule, "def a() { }\nstatic b() { }\n"), [2]);
        let own = "class A {\n  @PackageScope def a() { }\n  static b() { }\n  private static c() { }\n  @PackageScope static d() { }\n}\n";
        assert_eq!(found(rule, own), [5]);
        assert!(with("A.groovy", src, rule, "{ ignoreMethodNames = 'b,e' }").is_empty());
    }

    #[test]
    fn these_rules_are_linear() {
        for (what, open, close) in [
            ("closures", "a.each { it = b(it)\n", "}\n"),
            (
                "classes",
                "class A { private a = 1\n def getX() { a }\n static b() { a = 1 }\n",
                "}\n",
            ),
            ("ifs", "if (a == 1) {\n", "} else if (a == 2) { a = 1 }\n"),
            ("else ifs", "if (a == 1) { } else {\n", "}\n"),
            ("loops", "for (double a in b) {\n", "}\n"),
        ] {
            let run = |n: usize| {
                std::hint::black_box(walk(&format!(
                    "{}def c\n{}",
                    open.repeat(n),
                    close.repeat(n)
                )));
            };
            crate::scaling::assert_scales_up_to(what, run, 25, 400, 4, 8);
        }
        for (what, start, one, end) in [
            (
                "members",
                "class ATest {\n",
                "private a = 1\ndef b\nstatic c() { new File(a: 1) }\ndef getX() { a }\n",
                "}\n",
            ),
            ("statements", "", "if (a == 1) { a = 2 }\n", ""),
            ("a chain", "", "if (a == 1) { b() } else ", "c()\n"),
            ("uses", "a.each {\n", "it\n", "}\n"),
        ] {
            let run = |n: usize| {
                std::hint::black_box(walk(&format!("{start}{}{end}", one.repeat(n))));
            };
            crate::scaling::assert_scales_up_to(what, run, 50, 800, 4, 8);
        }
    }
}
