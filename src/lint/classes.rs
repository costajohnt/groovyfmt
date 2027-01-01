//! The rules on how a class and its members are declared, on a few classes of the JDK, and on
//! methods of collections that are easily misread. None has a fix: another file can see the
//! change, or the code would do something else.
//!
//! What a class inherits is known only where the file declares the parent. NoFloat is in
//! `style`, with NoDouble.
//!
//! Three are here only so that a configuration carries over whole. VolatileLongOrDoubleField:
//! Java makes reads and writes of a volatile long or double atomic (JLS 17.7).
//! SystemRunFinalizersOnExit: Java 11 removed the method. NonFinalSubclassOfSensitiveInterface:
//! it guards against code that a SecurityManager confines, which Java 24 disabled.

use super::ast::{annotations, has_modifier, is_comment, params, unparen};
use super::generic::references;
use super::options::{Opt, Preset, RuleOptions};
use super::style::{PUBLIC, is_anonymous, lambda_parameters, parameter_name, visibility};
use super::themes::{
    Cx, On, arguments, block_statements, called, closure_parameters, is_static, is_type, members,
    name_of, named_types, type_name,
};
use super::{Rule, Violation, at, import_has, import_name, quoted};
use crate::text;
use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use tree_sitter::{Node, TreeCursor};

pub(super) const RULES: &[Rule] = &[
    // Classes and members (src/lint/classes.rs)
    Rule {
        name: "AbstractClassWithPublicConstructor",
        default: false,
        description: "a public constructor of an abstract class",
        why: "Only a subclass can call it, so `protected` says what it is.",
        bad: "abstract class Shape {\n    Shape(String name) { }\n    abstract int area()\n}",
        good: "abstract class Shape {\n    protected Shape(String name) { }\n    abstract int area()\n}",
        fixable: false,
    },
    Rule {
        name: "AbstractClassWithoutAbstractMethod",
        default: false,
        description: "an abstract class without an abstract method, unless it extends a class named `Abstract...` or `Base...`; with the option `enhancedMode`, nor one that extends an abstract class of the file",
        why: "`abstract` promises something for the subclasses to fill in. To keep others from creating the class, a protected constructor is enough. One that leaves a method of its interface to the subclasses is reported too.",
        bad: "abstract class Report {\n    String title() { 'Report' }\n}",
        good: "abstract class Report {\n    String title() { 'Report' }\n    abstract String body()\n}",
        fixable: false,
    },
    Rule {
        name: "AssignCollectionSort",
        default: false,
        description: "a variable declared with the result of `list.sort()`, on its own or with one more call after it; not with `false` as the first argument",
        why: "`sort()` sorts the list itself, so both names mean the same list. `sort(false)` makes a new one.",
        bad: "def sorted = names.sort()",
        good: "def sorted = names.sort(false)",
        fixable: false,
    },
    Rule {
        name: "AssignCollectionUnique",
        default: false,
        description: "a variable declared with the result of `list.unique()`, on its own or with one more call after it; not with `false` as the first argument",
        why: "`unique()` removes items from the list itself, so both names mean the same list. `unique(false)` makes a new one.",
        bad: "def once = names.unique()",
        good: "def once = names.unique(false)",
        fixable: false,
    },
    Rule {
        name: "CloneWithoutCloneable",
        default: false,
        description: "a `clone()` in a class that isn't Cloneable, where the file declares every type it extends and implements",
        why: "`Object.clone()`, which such a method usually calls, throws a CloneNotSupportedException for a class that isn't Cloneable.",
        bad: "class Settings {\n    Settings clone() {\n        (Settings) super.clone()\n    }\n}",
        good: "class Settings implements Cloneable {\n    Settings clone() {\n        (Settings) super.clone()\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "ConstantsOnlyInterface",
        default: false,
        description: "an interface with fields and no methods",
        why: "An interface says what a class can do. A class that implements one for its constants makes them part of its own API; a final class can hold them.",
        bad: "interface Limits {\n    int MOST = 10\n}",
        good: "final class Limits {\n    static final int MOST = 10\n}",
        fixable: false,
    },
    Rule {
        name: "DirectConnectionManagement",
        default: false,
        description: "a call of `DriverManager.getConnection(...)`",
        why: "It opens a new connection each time. A server has a DataSource, which keeps a pool of them.",
        bad: "def connection = DriverManager.getConnection(url)",
        good: "def connection = dataSource.connection",
        fixable: false,
    },
    Rule {
        name: "EmptyMethodInAbstractClass",
        default: false,
        description: "a method of an abstract class that is `void` and has no code, or only returns `null`; not a private or static one",
        why: "A subclass that forgets to override it does nothing, without a word. The compiler asks for an abstract method.",
        bad: "abstract class Job {\n    void run() { }\n}",
        good: "abstract class Job {\n    abstract void run()\n}",
        fixable: false,
    },
    Rule {
        name: "FinalClassWithProtectedMember",
        default: false,
        description: "a protected field, method or constructor of a final class; not a method with `@Override`",
        why: "`protected` is for subclasses, and a final class has none.",
        bad: "final class Token {\n    protected String text\n}",
        good: "final class Token {\n    private String text\n}",
        fixable: false,
    },
    Rule {
        name: "JdbcConnectionReference",
        default: false,
        description: "`java.sql.Connection` by its full name, in an import too",
        why: "For projects that leave JDBC to `groovy.sql.Sql` or a library, which close what they open.",
        bad: "import java.sql.Connection\n\nConnection connection = open()",
        good: "import groovy.sql.Sql\n\nSql sql = open()",
        fixable: false,
    },
    Rule {
        name: "JdbcResultSetReference",
        default: false,
        description: "`java.sql.ResultSet` by its full name, in an import too",
        why: "For projects that leave JDBC to `groovy.sql.Sql` or a library, which close what they open.",
        bad: "import java.sql.ResultSet\n\nResultSet found = find()",
        good: "import groovy.sql.GroovyRowResult\n\nList<GroovyRowResult> found = find()",
        fixable: false,
    },
    Rule {
        name: "JdbcStatementReference",
        default: false,
        description: "`java.sql.Statement`, `PreparedStatement` or `CallableStatement` by its full name, in an import too",
        why: "For projects that leave JDBC to `groovy.sql.Sql` or a library, which close what they open.",
        bad: "import java.sql.Statement\n\nStatement statement = make()",
        good: "import groovy.sql.Sql\n\nSql sql = open()",
        fixable: false,
    },
    Rule {
        name: "MissingOverrideAnnotation",
        default: false,
        description: "a method without `@Override` that overrides one of a class or interface in the same file, or `toString()`, `hashCode()`, `equals(Object)`, `clone()` or `finalize()`",
        why: "With `@Override`, the compiler says so when the parent's method is renamed or gets another parameter.",
        bad: "class Point {\n    String toString() { 'point' }\n}",
        good: "class Point {\n    @Override\n    String toString() { 'point' }\n}",
        fixable: false,
    },
    Rule {
        name: "NoFloat",
        default: false,
        description: "a field, variable, parameter of a method or return type declared as `float` or `Float`",
        why: "A float can't hold 0.1 exactly and has only about 7 digits, which adds up in amounts of money. Groovy's own decimals are BigDecimal.",
        bad: "float price = 0.1",
        good: "BigDecimal price = 0.1",
        fixable: false,
    },
    Rule {
        name: "NoJavaUtilDate",
        default: false,
        description: "`new Date(...)`, `Date.parse(text)` or `Date.UTC(...)` of `java.util.Date`",
        why: "A Date can be changed by whoever has it, and has no time zone. The classes of `java.time` say what they mean: Instant, LocalDate, ZonedDateTime.",
        bad: "def now = new Date()",
        good: "def now = Instant.now()",
        fixable: false,
    },
    Rule {
        name: "NonFinalSubclassOfSensitiveInterface",
        default: false,
        description: "a class that isn't final and extends `Permission`, `BasicPermission` or `PrivilegedActionException` or implements `PrivilegedAction`, all of `java.security`; not an abstract one",
        why: "A subclass could change what the class allows. The SecurityManager that asks these classes does nothing since Java 24, so the rule is for code that runs on older versions.",
        bad: "class ReadPermission extends java.security.BasicPermission {\n    ReadPermission(String name) { super(name) }\n}",
        good: "final class ReadPermission extends java.security.BasicPermission {\n    ReadPermission(String name) { super(name) }\n}",
        fixable: false,
    },
    Rule {
        name: "OptionalCollectionReturnType",
        default: false,
        description: "a method that returns an `Optional` of a collection or map, such as `Optional<List<String>>`",
        why: "An empty collection already says that there is nothing, and needs no unwrapping.",
        bad: "Optional<List<String>> names() {\n    Optional.of(['a'])\n}",
        good: "List<String> names() {\n    ['a']\n}",
        fixable: false,
    },
    Rule {
        name: "OptionalField",
        default: false,
        description: "a field or property declared as `Optional`",
        why: "Optional is meant for results. As a field it can be null itself, and it isn't Serializable.",
        bad: "class Person {\n    Optional<String> email\n}",
        good: "class Person {\n    String email\n}",
        fixable: false,
    },
    Rule {
        name: "OptionalMethodParameter",
        default: false,
        description: "a parameter of a method or constructor declared as `Optional`",
        why: "Every caller has to wrap what it passes, and can still pass null. A default value or a second method does without.",
        bad: "void send(String text, Optional<String> to) {\n    post(text, to.orElse('all'))\n}",
        good: "void send(String text, String to = 'all') {\n    post(text, to)\n}",
        fixable: false,
    },
    Rule {
        name: "PublicInstanceField",
        default: false,
        description: "a field declared `public` that isn't static",
        why: "Without `public` it is a property: callers write the same, and a getter or setter can be added later.",
        bad: "class Person {\n    public String name\n}",
        good: "class Person {\n    String name\n}",
        fixable: false,
    },
    Rule {
        name: "PublicMethodsBeforeNonPublicMethods",
        default: false,
        description: "a public method below one of the same class that isn't, unless the option `ignoreMethodNames` has either",
        why: "What a class offers is easier to find when it comes first.",
        bad: "class Shop {\n    private load() { }\n    def open() { load() }\n}",
        good: "class Shop {\n    def open() { load() }\n    private load() { }\n}",
        fixable: false,
    },
    Rule {
        name: "StatelessSingleton",
        default: false,
        description: "a class that extends nothing, has `@Singleton` or a single static field that holds its instance (of its own type, or untyped and named as the option `instanceRegex` says), and has no other field",
        why: "Without a field, one object is as good as another: `new` does, and a test can use one of its own.",
        bad: "@Singleton\nclass Prices {\n    int of(item) { item.price }\n}",
        good: "class Prices {\n    int of(item) { item.price }\n}",
        fixable: false,
    },
    Rule {
        name: "SwallowThreadDeath",
        default: false,
        description: "a `catch` of ThreadDeath that doesn't throw it again",
        why: "`Thread.stop()` ends a thread by this error, so a thread that catches it goes on. Since Java 20 that method only throws an UnsupportedOperationException.",
        bad: "try {\n    work()\n} catch (ThreadDeath e) {\n    log(e)\n}",
        good: "try {\n    work()\n} catch (ThreadDeath e) {\n    log(e)\n    throw e\n}",
        fixable: false,
    },
    Rule {
        name: "SystemRunFinalizersOnExit",
        default: false,
        description: "a call of `System.runFinalizersOnExit(...)`",
        why: "It runs finalizers on objects that other threads still use. Java 11 removed the method, so there the call fails.",
        bad: "System.runFinalizersOnExit(true)",
        good: "addShutdownHook { close() }",
        fixable: false,
    },
    Rule {
        name: "UnsafeImplementationAsMap",
        default: false,
        description: "a map cast to an interface or trait of the same file, `[run: { }] as Job`, without a key for each of its methods; not in test files",
        why: "A call of a method that has no key throws an UnsupportedOperationException.",
        bad: "interface Job {\n    void run()\n    void stop()\n}\n\ndef job = [run: { work() }] as Job",
        good: "interface Job {\n    void run()\n    void stop()\n}\n\ndef job = [run: { work() }, stop: { }] as Job",
        fixable: false,
    },
    Rule {
        name: "UseCollectMany",
        default: false,
        description: "`collect { }.flatten()`, but where the closure ends in a call that gives an array, as `split(',')` does",
        why: "`collectMany { }` does it in one call. It takes away one level of lists, where `flatten()` takes away all, and the closure has to return a collection.",
        bad: "def items = orders.collect { it.items }.flatten()",
        good: "def items = orders.collectMany { it.items }",
        fixable: false,
    },
    Rule {
        name: "UseCollectNested",
        default: false,
        description: "a statement in the closure of a `collect` that calls `collect` on that closure's parameter",
        why: "`collectNested { }` goes into lists in lists by itself.",
        bad: "def doubled = rows.collect { row -> row.collect { it * 2 } }",
        good: "def doubled = rows.collectNested { it * 2 }",
        fixable: false,
    },
    Rule {
        name: "VolatileLongOrDoubleField",
        default: false,
        description: "a `volatile` field declared as `long`, `Long`, `double` or `Double`",
        why: "`count++` reads and writes it in two steps, between which another thread can change it; an AtomicLong has one. To only read or set such a field is safe: `volatile` makes that atomic, on every JVM.",
        bad: "class Counter {\n    private volatile long count\n    void add() { count++ }\n}",
        good: "class Counter {\n    private final AtomicLong count = new AtomicLong()\n    void add() { count.incrementAndGet() }\n}",
        fixable: false,
    },
];

pub(super) const OPTIONS: &[RuleOptions] = &[
    RuleOptions {
        rule: "AbstractClassWithoutAbstractMethod",
        options: &[Opt {
            name: "enhancedMode",
            default: Preset::Bool(false),
            about: "leave a class alone that extends an abstract class of the same file",
        }],
    },
    RuleOptions {
        rule: "PublicMethodsBeforeNonPublicMethods",
        options: &[Opt {
            name: "ignoreMethodNames",
            default: Preset::Names(""),
            about: "methods to leave alone",
        }],
    },
    RuleOptions {
        rule: "StatelessSingleton",
        options: &[Opt {
            name: "instanceRegex",
            default: Preset::Regex("instance|_instance"),
            about: "the names, as a whole, of a field that holds the instance",
        }],
    },
];

const JDBC: On = On::of(&[
    "JdbcConnectionReference",
    "JdbcResultSetReference",
    "JdbcStatementReference",
]);
const SINGLETONS: On = On::of(&["StatelessSingleton"]);
const ORDER: On = On::of(&["PublicMethodsBeforeNonPublicMethods"]);

/// What the rules know about the file, and what the walk is in.
struct State<'t> {
    /// Whether the file imports every class of `java.sql`, of `java.security`, or of a package
    /// such as `javax.inject`.
    all_of_sql: bool,
    all_of_security: bool,
    all_of_inject: bool,
    types: OnceCell<Types<'t>>,
    /// The closures around the node: where each ends, and the parameter of the innermost one
    /// that `collect` calls, unless a closure in that has a parameter of the same name.
    closures: Vec<(usize, Option<&'t str>)>,
    /// The closures to come that `collect` calls.
    collected: HashSet<usize>,
    /// The `catch`es of ThreadDeath: the type, the block, and the name of what is caught.
    deaths: Vec<(Node<'t>, Node<'t>, &'t str)>,
    /// Where each name is thrown, in order; `NEW_DEATH` stands for `new ThreadDeath()`.
    thrown: HashMap<&'t str, Vec<usize>>,
}

const SECURITY: &str = "java.security";
const NEW_DEATH: &str = "new ThreadDeath";

/// Every rule here, on a file.
pub(super) fn file<'t>(cx: &Cx<'t, '_>, v: &mut Vec<Violation>) {
    let mut s = State {
        all_of_sql: false,
        all_of_security: false,
        all_of_inject: false,
        types: OnceCell::new(),
        closures: Vec::new(),
        collected: HashSet::new(),
        deaths: Vec::new(),
        thrown: HashMap::new(),
    };
    let stars = cx
        .all()
        .filter(|n| n.kind() == "import_declaration")
        .filter(|n| import_has(*n, ".*") && !import_has(*n, "static"));
    for n in stars {
        let package = import_name(n, cx.src).0;
        s.all_of_sql |= package == "java.sql";
        s.all_of_security |= package == SECURITY;
        s.all_of_inject |= package.ends_with("inject");
    }
    methods(cx, &s, None, &block_statements(cx.root()), v);
    crate::preorder(cx.root(), |n| {
        while s.closures.pop_if(|c| c.0 <= n.start_byte()).is_some() {}
        let kind = n.kind();
        if is_type(kind)
            || is_anonymous(n)
            || (kind == "enum_constant" && n.child_by_field_name("body").is_some())
            || kind == "annotation_type_declaration"
        {
            class(cx, &s, n, v);
            s.closures.push((n.end_byte(), None));
        }
        match kind {
            "local_variable_declaration" | "multi_assignment_declaration" => declared(cx, n, v),
            "method_invocation" | "command_chain" => call(cx, &mut s, n, v),
            "object_creation_expression" => {
                let t = n.child_by_field_name("type");
                if t.is_some_and(|t| is_date(cx, &s, text(t, cx.src))) {
                    v.push(date(n));
                }
            }
            "closure" | "lambda_expression" => {
                let parameters = parameters(cx.src, n);
                let outer = s.closures.last().and_then(|c| c.1);
                let of_collect = if s.collected.remove(&n.id()) {
                    // of a map's entries, which collectNested doesn't take apart
                    (parameters.len() == 1).then(|| parameters[0])
                } else {
                    outer.filter(|p| !parameters.contains(p))
                };
                s.closures.push((n.end_byte(), of_collect));
            }
            "catch_clause" => caught(cx, &mut s, n),
            "throw_statement" => {
                if let Some(what) = thrown(cx, n) {
                    s.thrown.entry(what).or_default().push(n.start_byte());
                }
            }
            "cast_expression" | "parenthesized_type_cast" => as_map(cx, &s, n, v),
            _ => {}
        }
        true
    });
    for (t, body, name) in &s.deaths {
        let again = [*name, NEW_DEATH].iter().any(|what| {
            let all = s.thrown.get(what).map_or(&[][..], |all| all);
            let next = all.partition_point(|&at| at < body.start_byte());
            all.get(next).is_some_and(|&at| at < body.end_byte())
        });
        if !again {
            v.push(at(
                *t,
                "SwallowThreadDeath",
                "Throw the ThreadDeath again, or the thread doesn't end".into(),
            ));
        }
    }
    if cx.on.any(JDBC) {
        jdbc(cx, v);
    }
}

fn jdbc(cx: &Cx, v: &mut Vec<Violation>) {
    const CLASSES: &[(&str, &str)] = &[
        ("JdbcConnectionReference", "Connection"),
        ("JdbcResultSetReference", "ResultSet"),
        ("JdbcStatementReference", "Statement"),
        ("JdbcStatementReference", "PreparedStatement"),
        ("JdbcStatementReference", "CallableStatement"),
    ];
    for r in references(cx.src, cx.root()) {
        let mut names = r.classes().filter_map(|c| c.strip_prefix("java.sql."));
        let found = names.find_map(|name| CLASSES.iter().find(|(_, c)| *c == name));
        if let Some((rule, name)) = found {
            v.push(at(
                r.node,
                rule,
                format!("java.sql.{name} is JDBC, used directly"),
            ));
        }
    }
}

/// The names of the parameters of a closure or lambda, `it` for a closure that lists none.
fn parameters<'t>(src: &'t str, n: Node<'t>) -> Vec<&'t str> {
    let names = if n.kind() == "closure" {
        closure_parameters(src, n)
    } else {
        let all = lambda_parameters(n).into_iter();
        all.map(|p| parameter_name(src, p)).collect()
    };
    if names.is_empty() { vec![""] } else { names }
}

/// What a call is of, and the name of the method; also for `lists*.sort()`, with whether it is
/// such a call.
fn method_called<'s, 't>(src: &'s str, n: Node<'t>) -> Option<(Node<'t>, &'s str, bool)> {
    if let Some((on, name)) = called(src, n) {
        return on.map(|on| (on, name, false));
    }
    let f = n
        .child_by_field_name("function")
        .filter(|f| f.kind() == "spread_dot_expression")?;
    let name = f.child_by_field_name("property")?;
    Some((f.child_by_field_name("object")?, text(name, src), true))
}

/// The rule for `x`, where that sorts a list in a variable or removes what is in it twice.
fn changes_list(cx: &Cx, x: Node) -> Option<&'static str> {
    let (on, name, _) = method_called(cx.src, x)?;
    let rule = match name {
        "sort" => "AssignCollectionSort",
        "unique" => "AssignCollectionUnique",
        _ => return None,
    };
    let list = text(on, cx.src);
    // `Sorter.sort(a)` calls a static method
    let is_variable = on.kind() == "identifier"
        && !matches!(list, "this" | "super")
        && !list.starts_with(char::is_uppercase);
    let arguments = arguments(x);
    // with two arguments, the first says whether to change the list
    let changes = match arguments[..] {
        [] => true,
        [how] => {
            !matches!(text(how, cx.src), "false" | "Boolean.FALSE")
                && !matches!(
                    how.kind(),
                    "string_literal" | "list_literal" | "map_literal"
                )
                && !list.to_ascii_lowercase().ends_with("sorter")
        }
        [change, _] => matches!(text(change, cx.src), "true" | "Boolean.TRUE"),
        _ => false,
    };
    (is_variable && changes).then_some(rule)
}

/// AssignCollectionSort and AssignCollectionUnique, on a declaration of variables.
fn declared<'t>(cx: &Cx, n: Node<'t>, v: &mut Vec<Violation>) {
    // `int a = 1, b = 2` has the names and values themselves, `def a = 1, b = 2` declarators
    let mut name: Option<Node<'t>> = None;
    let mut one = |c: &TreeCursor<'t>| match c.field_name() {
        Some("name") => name = Some(c.node()),
        Some("value") => {
            let x = unparen(c.node());
            let rule = changes_list(cx, x).or_else(|| {
                let (on, ..) = method_called(cx.src, x)?;
                changes_list(cx, unparen(on))
            });
            if let Some(rule) = rule {
                let call = if rule == "AssignCollectionSort" {
                    "sort"
                } else {
                    "unique"
                };
                let message =
                    format!("{call}() changes the list itself; {call}(false) makes a new one");
                v.push(at(name.unwrap_or(n), rule, message));
            }
        }
        _ => {}
    };
    let mut c = n.walk();
    let mut more = c.goto_first_child();
    while more {
        one(&c);
        if c.node().kind() == "variable_declarator" && c.goto_first_child() {
            one(&c);
            while c.goto_next_sibling() {
                one(&c);
            }
            c.goto_parent();
        }
        more = c.goto_next_sibling();
    }
}

/// Whether `t` is `java.util.Date`: not where the file imports all of `java.sql`, whose own
/// comes first.
fn is_date(cx: &Cx, s: &State, t: &str) -> bool {
    cx.is_jdk(t, "java.util", "Date") && !(t == "Date" && s.all_of_sql)
}

fn date(n: Node) -> Violation {
    at(
        n,
        "NoJavaUtilDate",
        "Use a class of java.time rather than java.util.Date".into(),
    )
}

/// The rules on a call.
fn call<'t>(cx: &Cx<'t, '_>, s: &mut State<'t>, n: Node<'t>, v: &mut Vec<Violation>) {
    let Some((on, name)) = called(cx.src, n) else {
        return;
    };
    let of = on.map_or("", |on| text(on, cx.src));
    match name {
        "getConnection" if cx.is_jdk(of, "java.sql", "DriverManager") => v.push(at(
            n,
            "DirectConnectionManagement",
            "Take the connection from a DataSource, which keeps a pool of them".into(),
        )),
        "runFinalizersOnExit"
            if cx.is_jdk(of, "java.lang", "System") && arguments(n).len() == 1 =>
        {
            v.push(at(
                n,
                "SystemRunFinalizersOnExit",
                "This runs finalizers on objects still in use, and Java 11 removed it".into(),
            ));
        }
        "parse" | "UTC" if is_date(cx, s, of) => {
            if arguments(n).len() == if name == "parse" { 1 } else { 6 } {
                v.push(date(n));
            }
        }
        "flatten" if arguments(n).is_empty() => {
            let collected = on.map(unparen).filter(|on| {
                called(cx.src, *on).is_some_and(|(_, f)| f == "collect")
                    && matches!(arguments(*on)[..], [f] if !gives_array(cx.src, f))
            });
            if collected.is_some() {
                // the calls are often on a line each
                let name = n.child_by_field_name("function").and_then(|f| {
                    ["field", "property"]
                        .iter()
                        .find_map(|p| f.child_by_field_name(p))
                });
                v.push(at(
                    name.unwrap_or(n),
                    "UseCollectMany",
                    "collectMany { } does what collect { } and flatten() do".into(),
                ));
            }
        }
        "collect" => {
            let arguments = arguments(n);
            let closure = arguments
                .last()
                .filter(|a| matches!(a.kind(), "closure" | "lambda_expression"));
            let Some(closure) = closure.filter(|_| arguments.len() <= 2) else {
                return;
            };
            s.collected.insert(closure.id());
            let outer = s.closures.last().and_then(|c| c.1);
            // as a part of something else, the result need not be a list any more
            let alone = || {
                cx.parent(n).is_some_and(|p| {
                    matches!(p.kind(), "expression_statement" | "lambda_expression")
                })
            };
            if on.is_some_and(|on| on.kind() == "identifier") && outer == Some(of) && alone() {
                v.push(at(
                    n,
                    "UseCollectNested",
                    "collectNested { } does what a collect { } in a collect { } does".into(),
                ));
            }
        }
        _ => {}
    }
}

/// Whether the closure `f` ends in a call that gives an array, which `collectMany` can't take.
fn gives_array(src: &str, f: Node) -> bool {
    let body = match f.kind() {
        "closure" => f,
        "lambda_expression" => match f.child_by_field_name("body") {
            Some(b) => b,
            None => return false,
        },
        _ => return false,
    };
    let last = match body.kind() {
        "closure" | "block" => block_statements(body).pop(),
        _ => Some(body),
    };
    let value = last.and_then(|s| match s.kind() {
        "expression_statement" | "return_statement" => super::ast::first_named(s),
        _ => Some(s),
    });
    let Some(x) = value.map(unparen) else {
        return false;
    };
    match called(src, x) {
        // `split { }` divides a collection in two lists
        Some((Some(_), "split")) => arguments(x).iter().all(|a| a.kind() != "closure"),
        Some((Some(_), name)) => matches!(name, "toArray" | "getBytes" | "listFiles"),
        _ => false,
    }
}

/// Notes a `catch` of ThreadDeath.
fn caught<'t>(cx: &Cx<'t, '_>, s: &mut State<'t>, n: Node<'t>) {
    let Some((p, body)) = n
        .child_by_field_name("parameter")
        .zip(n.child_by_field_name("body"))
    else {
        return;
    };
    let Some(t) = p.child_by_field_name("type") else {
        return;
    };
    let mut c = t.walk();
    let types: Vec<Node> = if t.kind() == "multi_type" {
        t.named_children(&mut c).collect()
    } else {
        vec![t]
    };
    let death = |t: &Node| cx.is_jdk(text(*t, cx.src), "java.lang", "ThreadDeath");
    if let Some(t) = types.into_iter().find(death) {
        s.deaths.push((t, body, name_of(cx.src, p)));
    }
}

/// The variable that a `throw` throws, or `NEW_DEATH`.
fn thrown<'t>(cx: &Cx<'t, '_>, n: Node<'t>) -> Option<&'t str> {
    let mut x = unparen(super::ast::first_named(n)?);
    while matches!(x.kind(), "cast_expression" | "parenthesized_type_cast") {
        x = unparen(x.child_by_field_name("value")?);
    }
    match x.kind() {
        "identifier" => Some(text(x, cx.src)),
        "object_creation_expression" => {
            let t = text(x.child_by_field_name("type")?, cx.src);
            cx.is_jdk(t, "java.lang", "ThreadDeath")
                .then_some(NEW_DEATH)
        }
        _ => None,
    }
}

/// The rules on a class, interface, enum or trait, or on the body of an anonymous class or of
/// an enum's constant.
fn class<'t>(cx: &Cx<'t, '_>, s: &State<'t>, n: Node<'t>, v: &mut Vec<Violation>) {
    let src = cx.src;
    let all = members(n);
    if matches!(
        n.kind(),
        "interface_declaration" | "annotation_type_declaration"
    ) {
        let has = |kind| all.iter().any(|m| m.kind() == kind);
        if has("field_declaration") && !has("method_declaration") {
            v.push(at(
                n.child_by_field_name("name").unwrap_or(n),
                "ConstantsOnlyInterface",
                format!(
                    "{} has constants and no methods; a final class can hold them",
                    quoted(name_of(src, n))
                ),
            ));
        }
        if n.kind() == "annotation_type_declaration" {
            return;
        }
    }
    methods(cx, s, Some(n), &all, v);
    let fields = fields(src, n, &all);
    let final_name = is_final(n).then(|| name_of(src, n));
    for f in &fields {
        field(cx, final_name, f, v);
    }
    if n.kind() == "class_declaration" {
        if has_modifier(n, "abstract") {
            without_abstract(cx, s, n, &all, v);
        } else if !has_modifier(n, "final") {
            sensitive(cx, s, n, v);
        }
        if cx.on.any(SINGLETONS) {
            singleton(cx, s, n, &fields, v);
        }
    }
}

/// Whether a type can have no subclass, as an enum can't unless a constant has a body.
fn is_final(n: Node) -> bool {
    match n.kind() {
        "class_declaration" => has_modifier(n, "final"),
        "enum_declaration" => !members(n)
            .iter()
            .any(|m| m.kind() == "enum_constant" && m.child_by_field_name("body").is_some()),
        _ => false,
    }
}

/// A name that a field is declared with. The modifiers are looked up once per declaration,
/// which can have many names.
struct Field<'t> {
    id: Node<'t>,
    name: &'t str,
    /// As written, without type arguments; empty for `def`.
    of_type: &'t str,
    is_static: bool,
    is_public: bool,
    is_protected: bool,
    is_volatile: bool,
}

fn fields<'t>(src: &'t str, class: Node<'t>, all: &[Node<'t>]) -> Vec<Field<'t>> {
    let mut out = Vec::new();
    for f in all.iter().filter(|m| m.kind() == "field_declaration") {
        let of_type = f.child_by_field_name("type");
        let of_type = of_type.map_or("", |t| {
            text(t.child_by_field_name("base").unwrap_or(t), src)
        });
        let is_static = class.kind() == "interface_declaration" || is_static(*f);
        let [is_public, is_protected, is_volatile] =
            ["public", "protected", "volatile"].map(|m| has_modifier(*f, m));
        let declared = super::unused::declarators(src, *f);
        out.extend(declared.into_iter().map(|(name, id)| Field {
            id,
            name,
            of_type,
            is_static,
            is_public,
            is_protected,
            is_volatile,
        }));
    }
    out
}

/// The rules on a field, of the class `final_name` if that is final.
fn field(cx: &Cx, final_name: Option<&str>, f: &Field, v: &mut Vec<Violation>) {
    let name = quoted(f.name);
    if let Some(class) = final_name.filter(|_| f.is_protected) {
        v.push(protected(class, f.id, "field", f.name));
    }
    if cx.is_jdk(f.of_type, "java.util", "Optional") {
        v.push(at(
            f.id,
            "OptionalField",
            format!("The field {name} is an Optional; leave it null instead"),
        ));
    }
    if !f.is_static && f.is_public {
        v.push(at(
            f.id,
            "PublicInstanceField",
            format!("Without `public`, {name} is a property, and callers write the same"),
        ));
    }
    let wide = matches!(
        f.of_type.strip_prefix("java.lang.").unwrap_or(f.of_type),
        "long" | "Long" | "double" | "Double"
    );
    if wide && f.is_volatile {
        v.push(at(
            f.id,
            "VolatileLongOrDoubleField",
            format!("volatile doesn't make {name}++ one step; an atomic class does"),
        ));
    }
}

fn protected(class: &str, id: Node, what: &str, name: &str) -> Violation {
    let name = quoted(name);
    at(
        id,
        "FinalClassWithProtectedMember",
        format!(
            "The {what} {name} is protected, but {} can have no subclass",
            quoted(class)
        ),
    )
}

/// AbstractClassWithoutAbstractMethod, on an abstract class.
fn without_abstract<'t>(
    cx: &Cx<'t, '_>,
    s: &State<'t>,
    n: Node<'t>,
    all: &[Node],
    v: &mut Vec<Violation>,
) {
    const RULE: &str = "AbstractClassWithoutAbstractMethod";
    let is_method =
        |m: &&Node| matches!(m.kind(), "method_declaration" | "constructor_declaration");
    if all
        .iter()
        .filter(is_method)
        .any(|m| has_modifier(*m, "abstract"))
    {
        return;
    }
    let base = named_types(cx.src, n, "superclass").into_iter().any(|p| {
        let simple = p.rsplit('.').next().unwrap_or("");
        simple.starts_with("Abstract")
            || simple.starts_with("Base")
            || (cx.options.bool(RULE, "enhancedMode")
                && s.types(cx)
                    .find(&p)
                    .is_some_and(|t| has_modifier(t.node, "abstract")))
    });
    if !base {
        v.push(at(
            n.child_by_field_name("name").unwrap_or(n),
            RULE,
            format!(
                "{} is abstract but has no abstract method",
                quoted(name_of(cx.src, n))
            ),
        ));
    }
}

/// NonFinalSubclassOfSensitiveInterface, on a class that a subclass can extend.
fn sensitive(cx: &Cx, s: &State, n: Node, v: &mut Vec<Violation>) {
    const PARENTS: &[&str] = &[
        "Permission",
        "BasicPermission",
        "PrivilegedAction",
        "PrivilegedActionException",
    ];
    let parents = ["superclass", "super_interfaces"]
        .into_iter()
        .flat_map(|clause| named_types(cx.src, n, clause));
    for p in parents {
        // not imported by default, so without an import it is another class
        let full = match cx.imported_as(&p) {
            Some(full) => full,
            None if PARENTS.contains(&p.as_str())
                && s.all_of_security
                && cx.is_jdk(&p, SECURITY, &p) =>
            {
                &format!("{SECURITY}.{p}")
            }
            None => p.as_str(),
        };
        let name = full
            .strip_prefix(SECURITY)
            .and_then(|name| name.strip_prefix('.'));
        if let Some(name) = name.filter(|name| PARENTS.contains(name)) {
            v.push(at(
                n.child_by_field_name("name").unwrap_or(n),
                "NonFinalSubclassOfSensitiveInterface",
                format!(
                    "{} is a {name}, so make it final",
                    quoted(name_of(cx.src, n))
                ),
            ));
            return;
        }
    }
}

/// StatelessSingleton, on a class.
fn singleton(cx: &Cx, s: &State, n: Node, fields: &[Field], v: &mut Vec<Violation>) {
    const RULE: &str = "StatelessSingleton";
    if !named_types(cx.src, n, "superclass").is_empty() {
        return;
    }
    let name = name_of(cx.src, n);
    let named = cx.options.regex(RULE, "instanceRegex");
    let holds = |f: &&Field| named.is_some_and(|re| re.matches(f.name));
    if fields.iter().any(|f| f.of_type != name && !holds(&f)) {
        return;
    }
    let mut c = n.walk();
    let marked = n
        .children(&mut c)
        .filter(|a| a.kind() == "annotation")
        // `javax.inject` has one too
        .any(|a| {
            let a = name_of(cx.src, a);
            cx.is_jdk(a, "groovy.lang", "Singleton") && !(a == "Singleton" && s.all_of_inject)
        });
    let own = |f: &&Field| f.is_static && f.of_type == name;
    let untyped = |f: &&Field| f.is_static && f.of_type.is_empty() && holds(f);
    if marked
        || fields.iter().filter(own).count() == 1
        || fields.iter().filter(untyped).count() == 1
    {
        v.push(at(
            n.child_by_field_name("name").unwrap_or(n),
            RULE,
            format!(
                "{name} has no state, so it needs no single instance; use new {name}()",
                name = quoted(name)
            ),
        ));
    }
}

/// The rules on methods and constructors, on the members of a class or a script's statements.
fn methods<'t>(
    cx: &Cx<'t, '_>,
    s: &State<'t>,
    class: Option<Node<'t>>,
    all: &[Node<'t>],
    v: &mut Vec<Violation>,
) {
    const ORDER_RULE: &str = "PublicMethodsBeforeNonPublicMethods";
    let src = cx.src;
    let is_abstract =
        class.is_some_and(|c| c.kind() == "class_declaration" && has_modifier(c, "abstract"));
    // what the class says is looked at once, not for each method
    let class_name = class.filter(|c| is_type(c.kind())).map(|c| name_of(src, c));
    let final_name = class_name.filter(|_| class.is_some_and(is_final));
    let above = OnceCell::new();
    let above = || above.get_or_init(|| s.types(cx).above_class(cx, class));
    let mut hidden = false;
    for m in all
        .iter()
        .copied()
        .filter(|m| matches!(m.kind(), "method_declaration" | "constructor_declaration"))
    {
        let id = m.child_by_field_name("name").unwrap_or(m);
        let name = name_of(src, m);
        let shown = quoted(name);
        let constructor = is_constructor(src, m, class_name);
        for p in params(m) {
            let t = p.child_by_field_name("type");
            if t.is_some_and(|t| is_optional(cx, t)) {
                let p = p.child_by_field_name("name").unwrap_or(p);
                v.push(at(
                    p,
                    "OptionalMethodParameter",
                    format!(
                        "The parameter {} is an Optional, which every caller has to make",
                        quoted(text(p, src))
                    ),
                ));
            }
        }
        if let Some(class) = final_name.filter(|_| has_modifier(m, "protected")) {
            let what = if constructor { "constructor" } else { "method" };
            if constructor || !annotations(src, m).contains(&"Override") {
                v.push(protected(class, id, what, name));
            }
        }
        if constructor {
            if is_abstract && visibility(cx, m) == PUBLIC {
                v.push(at(
                    id,
                    "AbstractClassWithPublicConstructor",
                    format!(
                        "Only a subclass can call this constructor of {shown}; make it protected"
                    ),
                ));
            }
            continue;
        }
        if is_abstract && does_nothing(cx, m) {
            v.push(at(
                id,
                "EmptyMethodInAbstractClass",
                format!(
                    "{shown} does nothing; make it abstract, so that subclasses can't forget it"
                ),
            ));
        }
        if m.child_by_field_name("return_type")
            .is_some_and(|t| is_optional(cx, t) && holds_collection(cx, t))
        {
            v.push(at(
                id,
                "OptionalCollectionReturnType",
                format!("{shown} returns an Optional collection; return an empty one instead"),
            ));
        }
        if cx.on.any(ORDER) && !cx.options.names(ORDER_RULE, "ignoreMethodNames", name) {
            if visibility(cx, m) != PUBLIC {
                hidden = true;
            } else if hidden {
                v.push(at(
                    id,
                    ORDER_RULE,
                    format!("The public method {shown} is below one that isn't public"),
                ));
            }
        }
        if name == "clone"
            && class.is_some()
            && params(m).is_empty()
            && !is_static(m)
            && above().is_not_cloneable
        {
            v.push(at(
                id,
                "CloneWithoutCloneable",
                "The class has a clone() but doesn't implement Cloneable".into(),
            ));
        }
        if cx.on.any(OVERRIDES)
            && let Some(of) = overridden(cx, s.types(cx), above(), m)
        {
            v.push(at(
                id,
                OVERRIDE_RULE,
                format!("{shown} overrides the one of {}; add @Override", quoted(of)),
            ));
        }
    }
}

fn is_optional(cx: &Cx, t: Node) -> bool {
    let base = t.child_by_field_name("base").unwrap_or(t);
    cx.is_jdk(text(base, cx.src), "java.util", "Optional")
}

/// Whether the first type argument of `t` is a collection or map.
fn holds_collection(cx: &Cx, t: Node) -> bool {
    const COLLECTIONS: &[&str] = &[
        "ArrayList",
        "Collection",
        "EnumMap",
        "EnumSet",
        "HashMap",
        "HashSet",
        "LinkedHashMap",
        "LinkedHashSet",
        "LinkedList",
        "List",
        "Map",
        "Set",
        "SortedMap",
        "SortedSet",
        "TreeMap",
        "TreeSet",
    ];
    let first = t
        .child_by_field_name("arguments")
        .and_then(super::ast::first_named);
    first.is_some_and(|t| {
        let t = text(t.child_by_field_name("base").unwrap_or(t), cx.src);
        COLLECTIONS.contains(&t.strip_prefix("java.util.").unwrap_or(t))
    })
}

/// EmptyMethodInAbstractClass: whether a method that a subclass can override is `void` and
/// has no statement, or has only a `null` or `return`.
fn does_nothing(cx: &Cx, m: Node) -> bool {
    let Some(body) = m.child_by_field_name("body") else {
        return false;
    };
    if has_modifier(m, "private") || has_modifier(m, "static") {
        return false;
    }
    let mut c = body.walk();
    let mut statements = body
        .named_children(&mut c)
        .filter(|s| !is_comment(*s) && s.kind() != "empty_statement");
    let first = statements.next();
    let void = m
        .child_by_field_name("return_type")
        .is_some_and(|t| text(t, cx.src) == "void");
    match first {
        None => void,
        Some(s) => {
            let null = |x: Option<Node>| match x.map(unparen) {
                Some(x) => x.kind() == "null_literal",
                None => s.kind() == "return_statement",
            };
            !void
                && matches!(s.kind(), "expression_statement" | "return_statement")
                && null(super::ast::first_named(s))
                && statements.next().is_none()
        }
    }
}

/// Whether `m` is a constructor of the class of that name. The grammar also reads
/// `static a() { }`, without a type, as one.
fn is_constructor(src: &str, m: Node, class_name: Option<&str>) -> bool {
    m.kind() == "constructor_declaration" && class_name == Some(name_of(src, m))
}

const OVERRIDE_RULE: &str = "MissingOverrideAnnotation";
const OVERRIDES: On = On::of(&[OVERRIDE_RULE]);

/// The most types above a class that are looked at, and the most parameters with a default of
/// a method: without a limit, the time would grow with the types times their methods.
const MOST_ABOVE: usize = 50;
const MOST_DEFAULTS: usize = 10;

/// The methods of `Object` that a class can override.
const OBJECT: &[&str] = &[
    "clone()",
    "equals(Object)",
    "finalize()",
    "hashCode()",
    "toString()",
];

/// What the file shows of the types above a class.
struct Above {
    /// Those it declares, the nearest first.
    types: Vec<usize>,
    /// The class itself, if it has a name.
    own: Option<usize>,
    /// CloneWithoutCloneable: whether the class surely isn't Cloneable.
    is_not_cloneable: bool,
    is_spec: bool,
}

/// MissingOverrideAnnotation: the name of a type above a class that has its method `m`.
fn overridden<'t>(
    cx: &Cx<'t, '_>,
    types: &Types<'t>,
    above: &Above,
    m: Node<'t>,
) -> Option<&'t str> {
    let name = name_of(cx.src, m);
    if has_modifier(m, "private")
        || is_static(m)
        || annotations(cx.src, m).contains(&"Override")
        // Spock runs the ones of the parents as well
        || (above.is_spec && matches!(name, "setup" | "cleanup" | "setupSpec" | "cleanupSpec"))
    {
        return None;
    }
    let mut parameters = signature(cx.src, above.own.map(|i| &types.all[i].bounds), m);
    let mut found = None;
    // the compiler makes a method without each parameter that has a default, from the last
    // on: all have to override one
    let defaults = parameters.iter().filter(|p| p.1).count();
    if defaults > MOST_DEFAULTS {
        return None;
    }
    for _ in 0..=defaults {
        let signature = joined(name, &parameters);
        let of = match types.methods.get(&signature) {
            Some(declared) => above.types.iter().find(|t| declared.contains(t)),
            None => None,
        };
        let object = || OBJECT.contains(&signature.as_str()).then_some("Object");
        found = Some(of.map(|t| types.all[*t].name).or_else(object)?);
        if let Some(last) = parameters.iter().rposition(|p| p.1) {
            parameters.remove(last);
        }
    }
    found
}

/// What each type parameter of a class or method extends.
type Bounds<'t> = HashMap<&'t str, String>;

fn bounds<'t>(src: &'t str, of: Node<'t>) -> Bounds<'t> {
    let mut bounds = HashMap::new();
    let Some(list) = of.child_by_field_name("type_parameters") else {
        return bounds;
    };
    let mut c = list.walk();
    for p in list.named_children(&mut c) {
        let mut c = p.walk();
        let bound = p
            .named_children(&mut c)
            .skip(1)
            .find(|b| !is_comment(*b))
            .map_or_else(|| "Object".into(), |b| plain(src, b));
        bounds.insert(name_of(src, p), bound);
    }
    bounds
}

/// The type of each parameter of a method, and whether it has a default. A type parameter is
/// what it extends.
fn signature(src: &str, of_class: Option<&Bounds>, m: Node) -> Vec<(String, bool)> {
    let all = params(m);
    if all.is_empty() {
        return Vec::new();
    }
    let own = bounds(src, m);
    all.into_iter()
        .map(|p| {
            let t = p
                .child_by_field_name("type")
                .map_or_else(|| "Object".into(), |t| plain(src, t));
            let bound = own.get(t.as_str()).or_else(|| of_class?.get(t.as_str()));
            let t = bound.cloned().unwrap_or(t);
            (t, p.child_by_field_name("default").is_some())
        })
        .collect()
}

/// A type as two declarations can be compared by: without type arguments, and without the
/// package of a class that needs no import.
fn plain(src: &str, t: Node) -> String {
    let t = type_name(src, t).replace("...", "[]");
    let short = ["java.lang.", "java.util."]
        .iter()
        .find_map(|p| t.strip_prefix(p).filter(|t| !t.contains('.')));
    match short.unwrap_or(&t) {
        "def" => "Object".into(),
        t => t.into(),
    }
}

fn joined(name: &str, parameters: &[(String, bool)]) -> String {
    let types: Vec<&str> = parameters.iter().map(|p| p.0.as_str()).collect();
    format!("{name}({})", types.join(","))
}

/// The types that a class extends and implements, by the names the code has for them.
fn parents(src: &str, n: Node) -> Vec<String> {
    match n.kind() {
        "object_creation_expression" => n
            .child_by_field_name("type")
            .map(|t| type_name(src, t))
            .into_iter()
            .collect(),
        _ => ["superclass", "super_interfaces", "extends_interfaces"]
            .into_iter()
            .flat_map(|clause| named_types(src, n, clause))
            .collect(),
    }
}

/// A type that the file declares.
struct Type<'t> {
    node: Node<'t>,
    name: &'t str,
    parents: Vec<String>,
    is_cloneable: bool,
    bounds: Bounds<'t>,
    /// The names of its methods with a body and of those without.
    concrete: HashSet<&'t str>,
    open: Vec<&'t str>,
    /// Of an interface or trait: see `Types::needed`.
    needed: OnceCell<Vec<&'t str>>,
}

struct Types<'t> {
    all: Vec<Type<'t>>,
    /// Where each is, by its name; `None` for a name that two have.
    by_name: HashMap<&'t str, Option<usize>>,
    /// Where each is, by its node.
    by_node: HashMap<usize, usize>,
    /// The types that declare a method, by its name and the types of its parameters.
    methods: HashMap<String, HashSet<usize>>,
}

impl<'t> State<'t> {
    fn types(&self, cx: &Cx<'t, '_>) -> &Types<'t> {
        self.types.get_or_init(|| Types::new(cx))
    }
}

impl<'t> Types<'t> {
    fn new(cx: &Cx<'t, '_>) -> Types<'t> {
        let src = cx.src;
        let mut types = Types {
            all: Vec::new(),
            by_name: HashMap::new(),
            by_node: HashMap::new(),
            methods: HashMap::new(),
        };
        for n in cx.all().filter(|n| is_type(n.kind())) {
            let (name, i) = (name_of(src, n), types.all.len());
            types
                .by_name
                .entry(name)
                .and_modify(|known| *known = None)
                .or_insert(Some(i));
            types.by_node.insert(n.id(), i);
            let parents = parents(src, n);
            let is_cloneable = annotations(src, n).contains(&"AutoClone")
                || parents
                    .iter()
                    .any(|p| cx.is_jdk(p, "java.lang", "Cloneable"));
            let mut one = Type {
                node: n,
                name,
                parents,
                is_cloneable,
                bounds: bounds(src, n),
                concrete: HashSet::new(),
                open: Vec::new(),
                needed: OnceCell::new(),
            };
            let mut seen = HashSet::new();
            for m in members(n) {
                if !matches!(m.kind(), "method_declaration" | "constructor_declaration")
                    || is_constructor(src, m, Some(name))
                    || has_modifier(m, "private")
                    || is_static(m)
                {
                    continue;
                }
                let method = name_of(src, m);
                if m.child_by_field_name("body").is_some() {
                    one.concrete.insert(method);
                } else if seen.insert(method) {
                    one.open.push(method);
                }
                let signature = joined(method, &signature(src, Some(&one.bounds), m));
                types.methods.entry(signature).or_default().insert(i);
            }
            types.all.push(one);
        }
        types
    }

    /// The type of the file that `name` means.
    fn find(&self, name: &str) -> Option<&Type<'t>> {
        self.by_name
            .get(name)
            .copied()
            .flatten()
            .map(|i| &self.all[i])
    }

    /// What is above a class, an anonymous one or a constant of an enum, or a script.
    fn above_class(&self, cx: &Cx<'t, '_>, class: Option<Node<'t>>) -> Above {
        let own = class.and_then(|c| self.by_node.get(&c.id()).copied());
        let unnamed;
        let mut first = Vec::new();
        let parents: &[String] = match (own, class) {
            (Some(i), _) => &self.all[i].parents,
            (None, Some(c)) if c.kind() == "enum_constant" => {
                let of = cx.parent(c).and_then(|body| cx.parent(body));
                first.extend(of.and_then(|e| self.by_node.get(&e.id())));
                &[]
            }
            (None, Some(c)) => {
                unnamed = parents(cx.src, c);
                &unnamed
            }
            (None, None) => &[],
        };
        let (types, known) = self.above(first, parents);
        let cloneable = own.iter().chain(&types).any(|t| self.all[*t].is_cloneable);
        Above {
            is_not_cloneable: known && !cloneable,
            is_spec: parents
                .iter()
                .any(|p| p.ends_with("Spec") || p.ends_with("Specification")),
            types,
            own,
        }
    }

    /// UnsafeImplementationAsMap: the methods that an object of the type `of` needs, as neither
    /// that nor a type above it has a body for them. Of the ones above, `MOST_OPEN` are looked
    /// at: many types can have the same ones above.
    fn needed(&self, of: &'_ Type<'t>) -> Vec<&'t str> {
        const MOST_OPEN: usize = 200;
        let (above, _) = self.above(Vec::new(), &of.parents);
        let above: Vec<&Type> = above.into_iter().map(|i| &self.all[i]).collect();
        let inherited = above.iter().flat_map(|t| &t.open).take(MOST_OPEN);
        let mut seen = HashSet::new();
        of.open
            .iter()
            .chain(inherited)
            .copied()
            .filter(|name| {
                !matches!(*name, "equals" | "hashCode" | "toString")
                    && !of.concrete.contains(name)
                    && !above.iter().any(|t| t.concrete.contains(name))
                    && seen.insert(*name)
            })
            .collect()
    }

    /// The types `found` and those of the file that `parents` name, and all above them, the
    /// nearest first, and whether that is all there are.
    fn above(&self, mut found: Vec<usize>, parents: &[String]) -> (Vec<usize>, bool) {
        let (mut known, mut looked, mut next) = (true, 0, 0);
        let mut names = parents;
        loop {
            for name in names {
                looked += 1;
                if looked > MOST_ABOVE {
                    return (found, false);
                }
                match self.by_name.get(name.as_str()) {
                    Some(Some(i)) if !found.contains(i) => found.push(*i),
                    Some(Some(_)) => {}
                    _ => known &= matches!(name.as_str(), "Object" | "java.lang.Object"),
                }
            }
            let Some(i) = found.get(next) else {
                return (found, known);
            };
            names = &self.all[*i].parents;
            next += 1;
        }
    }
}

/// UnsafeImplementationAsMap, on a cast.
fn as_map<'t>(cx: &Cx<'t, '_>, s: &State<'t>, n: Node<'t>, v: &mut Vec<Violation>) {
    /// How many methods a message names.
    const SHOWN: usize = 3;
    let map = n
        .child_by_field_name("value")
        .map(unparen)
        .filter(|x| x.kind() == "map_literal");
    let (Some(map), Some(t)) = (map, n.child_by_field_name("type")) else {
        return;
    };
    let types = s.types(cx);
    let name = type_name(cx.src, t);
    let Some(of) = types
        .find(&name)
        .filter(|t| matches!(t.node.kind(), "interface_declaration" | "trait_declaration"))
        .filter(|_| !cx.in_test_file())
    else {
        return;
    };
    let mut keys = HashSet::new();
    let mut c = map.walk();
    for e in map.named_children(&mut c).filter(|e| !is_comment(*e)) {
        let key = e.child_by_field_name("key");
        match key.map(|k| (k.kind(), k)) {
            Some(("identifier", k)) => keys.insert(text(k, cx.src)),
            Some(("string_literal", k)) if !super::has_interpolation(k) => {
                keys.insert(text(k, cx.src).trim_matches(['\'', '"', '/']))
            }
            // what the code works out can be any
            _ => return,
        };
    }
    // each one passed over is a key of this map
    let needed = of.needed.get_or_init(|| types.needed(of));
    let missing = needed.iter().filter(|name| !keys.contains(*name));
    let mut missing: Vec<_> = missing.take(SHOWN + 1).map(|name| quoted(name)).collect();
    if missing.is_empty() {
        return;
    }
    let more = if missing.len() > SHOWN { ", ..." } else { "" };
    missing.truncate(SHOWN);
    v.push(at(
        n,
        "UnsafeImplementationAsMap",
        format!(
            "The map has no key for these methods of {}: {}{more}",
            quoted(&name),
            quoted(&missing.join(", "))
        ),
    ));
}

#[cfg(test)]
mod tests {
    use crate::lint::options::tests::lines as with;
    use crate::lint::themes::tests::{lines, lines_in, walk};

    fn found(rule: &str, src: &str) -> Vec<usize> {
        lines(src, rule)
    }

    /// Each line of `src` that ends in `//!` has a report, and no other has.
    fn marked(rule: &str, src: &str) {
        let wanted: Vec<usize> = src
            .lines()
            .enumerate()
            .filter(|(_, l)| l.ends_with("//!"))
            .map(|(i, _)| i + 1)
            .collect();
        assert!(!wanted.is_empty(), "{rule}: {src}");
        assert_eq!(found(rule, src), wanted, "{rule}: {src}");
    }

    #[test]
    fn abstract_classes() {
        marked(
            "AbstractClassWithPublicConstructor",
            "abstract class A {
  A() { } //!
  public A(int a) { } //!
  protected A(a, b) { }
  private A(a, b, c) { }
  @PackageScope A(a, b, c, d) { }
  def f() { }
  class B { B() { } }
}
class C { C() { } }
",
        );
        let rule = "AbstractClassWithoutAbstractMethod";
        let src = "abstract class A { def f() { } } //!
abstract class B { abstract f() }
abstract class C { abstract void f(); def g() { } }
abstract class D implements Runnable { } //!
abstract class E extends AbstractF { }
abstract class F extends a.BaseF { }
abstract class G extends A { } //!
abstract class H extends I { } //!
class J { }
interface K { }
";
        marked(rule, src);
        assert_eq!(
            with("A.groovy", src, rule, "{ enhancedMode = true }"),
            [1, 4, 8]
        );
        marked(
            "EmptyMethodInAbstractClass",
            "abstract class A {
  void a() { } //!
  void b() { /* later */ } //!
  protected c() { null } //!
  def d() { return null } //!
  def e() { return } //!
  @Override void f() { } //!
  void g() { return }
  def h() { }
  def i() { 1 }
  def j() { a(); null }
  private void k() { }
  static void l() { }
  abstract void m()
  A() { }
  def n = new B() { void o() { } }
}
class C { void a() { } }
interface D { default void a() { } }
",
        );
    }

    #[test]
    fn members_of_a_class() {
        marked(
            "FinalClassWithProtectedMember",
            "final class A {
  protected a //!
  protected int b = 1 //!
  protected A() { } //!
  protected c() { } //!
  @Override protected d() { }
  private e
  class B { protected a }
}
class C { protected a }
enum D { E; protected int f } //!
enum G { H { }; protected int f }
",
        );
        let rule = "FinalClassWithProtectedMember";
        assert_eq!(
            found(rule, "final class A { protected int a, b }\n"),
            [1, 1]
        );
        let rule = "PublicInstanceField";
        let src = "class A {\n  public a\n  public int b, c = 1\n  public final d = 1\n  public static e\n  def f\n  protected g\n  public h() { }\n}\ninterface B { public int C = 1 }\n";
        assert_eq!(found(rule, src), [2, 3, 3, 4]);
        marked(
            "ConstantsOnlyInterface",
            "interface A { int B = 1 } //!
interface C { int D = 1; def e() }
interface F { }
interface G extends A { int H = 1 } //!
@interface I { int J = 1 } //!
@interface K { int l() }
class M { static final int N = 1 }
",
        );
        marked(
            "VolatileLongOrDoubleField",
            "class A {
  volatile long a //!
  private volatile Double b = 1 //!
  volatile java.lang.Long c //!
  volatile int d
  volatile e = 1L
  long f
  volatile long[] g
}
",
        );
    }

    #[test]
    fn public_methods_first() {
        let rule = "PublicMethodsBeforeNonPublicMethods";
        let src = "class A {
  A() { }
  private a() { }
  def b() { } //!
  protected c() { }
  public static d() { } //!
  @PackageScope e() { }
  public A(f) { }
  class B { def a() { } }
}
class C { def a() { }; private b() { } }
";
        marked(rule, src);
        marked(rule, "private a() { }\ndef b() { } //!\n");
        assert_eq!(
            with("A.groovy", src, rule, "{ ignoreMethodNames = 'b' }"),
            [6]
        );
        assert!(with("A.groovy", src, rule, "{ ignoreMethodNames = 'a,c' }").is_empty());
    }

    #[test]
    fn singletons() {
        let rule = "StatelessSingleton";
        let src = "@Singleton class A { def f() { } } //!
@groovy.lang.Singleton class B { } //!
@Singleton class C { int a }
@Singleton class D extends E { }
class F { static F a } //!
class G { private static final G a = new G(); def f() { } } //!
class H { static final instance = new H() } //!
class I { static def _instance } //!
class J { static def other }
class K { static K instance; int a }
class L { static L a, b }
class M { }
class N { N a }
interface O { O a = null }
";
        marked(rule, src);
        assert!(
            found(
                rule,
                "import javax.inject.Singleton\n@Singleton class A { }\n"
            )
            .is_empty()
        );
        assert!(found(rule, "import javax.inject.*\n@Singleton class A { }\n").is_empty());
        let src = "class A { static def it }\nclass B { static def instance }\n";
        assert_eq!(with("A.groovy", src, rule, "{ instanceRegex = 'it' }"), [1]);
    }

    #[test]
    fn optionals() {
        let src = "class A {
  Optional a
  java.util.Optional<List> b
  Optional<List<String>> c(Optional d, Optional<X>... e) { Optional f = null }
  A(Optional<X> g) { }
  java.util.Optional<java.util.Map> h() { { Optional i -> 1 } }
  Optional<String> j() { }
  Optional<List[]> k() { }
  List<Optional> l(List<Optional> m) { }
}
";
        assert_eq!(found("OptionalField", src), [2, 3]);
        // `e` is an array
        assert_eq!(found("OptionalMethodParameter", src), [4, 5]);
        assert_eq!(found("OptionalCollectionReturnType", src), [4, 6]);
        let other = format!("import com.google.common.base.Optional\n{src}");
        assert_eq!(found("OptionalField", &other), [4]);
    }

    #[test]
    fn lists_with_two_names() {
        let rule = "AssignCollectionSort";
        let src = "def a = b.sort() //!
List c = b.sort { it } //!
final d = (b?.sort(true, y)) //!
def e = b*.sort() //!
def f = b.sort().first() //!
def g = b.sort(true) { it } //!
def (h, i) = b.sort() //!
for (def j = b.sort(); j; ) { } //!
int k = 1, l = b.sort() //!
def m = b.sort(false)
def n = b.sort(Boolean.FALSE) { it }
def o = b.sort(false).first()
def p = b.sort().c().d()
def q = b.c.sort()
def r = [1].sort()
def s = sort()
def t = this.sort()
def u = Collections.sort(b)
def v = b.sort(1, 2, 3)
def y = service.sort(b, 'name')
def z = b.sort('name')
def aa = sorter.sort(b)
def ab = nameSorter.sort(b)
b.sort()
v = b.sort()
def w = b.toSorted()
def x = [b.sort()]
";
        marked(rule, src);
        assert_eq!(found(rule, "def a = b.sort(), c = d.sort()\n"), [1, 1]);
        marked(
            "AssignCollectionUnique",
            &src.replace("sort(", "unique(")
                .replace("sort {", "unique {"),
        );
        assert_eq!(found(rule, "class A { def a = b.sort() }\n"), []);
    }

    #[test]
    fn calls_of_the_jdk() {
        marked(
            "DirectConnectionManagement",
            "DriverManager.getConnection() //!
a(java.sql.DriverManager.getConnection('b')) //!
a.DriverManager.getConnection()
Sql.getConnection()
getConnection()
",
        );
        let src = "import a.DriverManager\nDriverManager.getConnection()\n";
        assert!(found("DirectConnectionManagement", src).is_empty());
        marked(
            "SystemRunFinalizersOnExit",
            "System.runFinalizersOnExit(true) //!
java.lang.System.runFinalizersOnExit(a) //!
System.runFinalizersOnExit()
a.runFinalizersOnExit(true)
",
        );
        let rule = "NoJavaUtilDate";
        let src = "new Date() //!
new java.util.Date(1) //!
a.each { b(new Date()) } //!
Date.parse('a') //!
Date.UTC(1, 2, 3, 4, 5, 6) //!
Date.parse('a', 'b')
new java.sql.Date(1)
new Date[1]
Date a
";
        marked(rule, src);
        marked(rule, &format!("import java.util.Date\n{src}"));
        assert_eq!(found(rule, &format!("import java.sql.Date\n{src}")), [3]);
        assert_eq!(found(rule, &format!("import java.sql.*\n{src}")), [3]);
    }

    #[test]
    fn jdbc() {
        let src = "import java.sql.Connection
import java.sql.*
import static java.sql.ResultSet.*
class A {
  Connection a
  java.sql.Connection b(java.sql.Statement c) { }
  java.sql.PreparedStatement d
  java.sql.CallableStatement e
  a.java.sql.Connection f
  java.sql.ResultSetMetaData g
  def h() { x as java.sql.ResultSet }
}
";
        assert_eq!(found("JdbcConnectionReference", src), [1, 6]);
        assert_eq!(found("JdbcResultSetReference", src), [3, 11]);
        assert_eq!(found("JdbcStatementReference", src), [6, 7, 8]);
    }

    #[test]
    fn thread_deaths() {
        marked(
            "SwallowThreadDeath",
            "try { } catch (ThreadDeath e) { } //!
try { } catch (java.lang.ThreadDeath e) { throw f } //!
try { } catch (IOException | ThreadDeath e) { } //!
try { } catch (ThreadDeath e) { throw e }
try { } catch (ThreadDeath e) { if (a) { throw (Error) e } }
try { } catch (ThreadDeath e) { throw new ThreadDeath() }
try { } catch (ThreadDeath e) { throw new Error(e) } //!
try { } catch (ThreadDeath e) { //!
  try { } catch (ThreadDeath f) { throw f }
}
throw e
try { } catch (Throwable e) { }
",
        );
    }

    #[test]
    fn permissions() {
        let rule = "NonFinalSubclassOfSensitiveInterface";
        marked(
            rule,
            "import java.security.Permission
import java.security.PrivilegedAction as Act
class A extends Permission { } //!
class B extends java.security.BasicPermission { } //!
class C implements Runnable, Act<String> { } //!
final class D extends Permission { }
abstract class E extends Permission { }
interface F extends Act { }
class G extends BasicPermission { }
class H extends java.security.Other { }
",
        );
        let src = "class A extends PrivilegedActionException { }\n";
        assert!(found(rule, src).is_empty());
        assert_eq!(found(rule, &format!("import java.security.*\n{src}")), [2]);
    }

    #[test]
    fn clones() {
        marked(
            "CloneWithoutCloneable",
            "class A { def clone() { } } //!
class B extends A { A clone() { } } //!
class C implements Cloneable { def clone() { } }
class D extends C { def clone() { } }
class E extends Other { def clone() { } }
class F implements java.lang.Cloneable { def clone() { } }
@AutoClone class G { def clone() { } }
class H { def clone(a) { } }
class I { static clone() { } }
class J { private K clone() { } } //!
",
        );
        assert!(found("CloneWithoutCloneable", "def clone() { }\n").is_empty());
    }

    #[test]
    fn overrides() {
        let rule = "MissingOverrideAnnotation";
        marked(
            rule,
            "interface A { void a(); int b(String s, x); void c(List<String> l) }
abstract class B implements A {
  def d(int i) { }
  private e() { }
  static f() { }
  abstract g(String... x)
}
class C extends B {
  void a() { } //!
  int b(java.lang.String t, Object x) { } //!
  void c(List l) { } //!
  def d(int j) { } //!
  def d(long j) { }
  def e() { }
  static f() { }
  def g(String[] x) { } //!
  @Override String toString() { '' }
  int hashCode() { 1 } //!
  boolean equals(o) { true } //!
  boolean equals(C o) { true }
  C() { }
  private h() { }
}
class D extends C {
  int b(String s, x = 1) { }
  def i = new A() {
    void a() { } //!
    void z() { }
  }
  class E { void a() { } }
}
enum F {
  X { void a() { } } //!
  abstract void a()
}
class G<K> { void a(K k) { } }
class H<K> extends G<K> { void a(K k) { } } //!
class I extends G<String> { void a(String k) { } }
class J implements Runnable { void run() { } }
",
        );
        // a method per default: all of them override one
        let src = "class A { def a(b, c) { }; def a(b) { } }\nclass B extends A { def a(b, c = 1) { } }\n";
        assert_eq!(found(rule, src), [2]);
        let src = "class ASpec extends Specification { def setup() { }; def a() { } }\nclass B extends ASpec {\n def setup() { }\n def a() { }\n}\n";
        assert_eq!(found(rule, src), [4]);
        // which `A` it extends isn't known
        let src = "class A { def a() { } }\nclass C { class A { def a() { } } }\nclass B extends A { def a() { } }\n";
        assert!(found(rule, src).is_empty());
    }

    #[test]
    fn maps_as_interfaces() {
        let rule = "UnsafeImplementationAsMap";
        let src = "interface A { void a(); int b(x); int b(x, y); String toString(); default void d() { } }
interface B extends A { void c() }
interface C extends A { default void a() { } }
trait D { abstract e(); def f() { } }
class E { }
[a: { }] as A //!
(A) [b: { }] //!
([:]) as B //!
[c: 1, 'a': 1] as B //!
[f: 1] as D //!
[a: 1, \"b\": 1] as A
[a: 1, b: 1, c: 1] as B
[b: 1] as C
[(a): 1] as A
[*: a] as A
[\"$a\": 1] as A
[:] as E
[:] as Runnable
[:] as A[]
{ } as A
";
        marked(rule, src);
        assert!(lines_in("ATest.groovy", src, rule).is_empty());
    }

    #[test]
    fn collects() {
        marked(
            "UseCollectMany",
            "a.collect { it }.flatten() //!
a?.collect(b)?.flatten().c() //!
collect { it }.flatten() //!
a.collect().flatten()
a.collect([]) { it }.flatten()
a*.collect { it }.flatten()
a.collect { it }.flatten { it }
a.each { it }.flatten()
a.collect { it }
  .flatten() //!
a.collect { it.split(',') }.flatten()
a.collect { it?.split() }.flatten()
a.collect { it.split ',' }.flatten()
a.collect { b -> c(); return (b.split(',')) /* d */ }.flatten()
a.collect { b -> return /* c */ b.split(',') }.flatten()
a.collect(b -> b.split(',')).flatten()
a.collect(b -> { b.split(',') }).flatten()
a.collect { it.b.toArray() }.flatten()
a.collect { it.bytes; it.getBytes('UTF-8') }.flatten()
a.collect { it.listFiles() }.flatten()
a.collect { it.split(',').toList() }.flatten() //!
a.collect { it.split(',')*.trim() }.flatten() //!
a.collect { it.split(','); b }.flatten() //!
a.collect { it.split { c } }.flatten() //!
a.collect { split(it) }.flatten() //!
a.collect { it.tokenize(',') }.flatten() //!
a.collect { }.flatten() //!
",
        );
        marked(
            "UseCollectNested",
            "a.collect { it.collect { b } } //!
a.collect { b -> b.collect { it } } //!
a.collect { b -> c(); b?.collect([]) { it } } //!
a.collect { b -> c { b.collect { d } } } //!
a.collect(b -> b.collect { it }) //!
a.collect { b -> if (c) { b.collect { d } } } //!
a.collect { c { it.collect { b } } }
a.collect { b -> b.collect(c) }
a.collect { b -> def c = b.collect { d } }
a.collect { b -> c(b.collect { d }) }
a.collect { b -> b.collect { d }.flatten() }
a.collect { b, c -> b.collect { d } }
a.collect { b -> c.collect { d -> b.collect { e } } }
a.collect { b -> c.each { d -> d.collect { e } } }
a.each { b -> b.collect { c } }
a.collect { b -> new C() { def f() { b.collect { c } } } }
",
        );
    }

    #[test]
    fn these_rules_are_linear() {
        for (what, open, close) in [
            (
                "collects",
                "a.collect { b -> b.collect {\n",
                "}.flatten() }\n",
            ),
            (
                "classes",
                "abstract class A extends A { def a\n def a(b = 1) { }\n",
                "}\n",
            ),
            (
                "catches",
                "try { } catch (ThreadDeath e) {\n",
                "throw e }\n",
            ),
            ("casts", "((A) [a: {\n", "}] as A)\n"),
        ] {
            let run = |n: usize| {
                std::hint::black_box(walk(&format!(
                    "interface A {{ def a(); def b() }}\n{}def c\n{}",
                    open.repeat(n),
                    close.repeat(n)
                )));
            };
            crate::scaling::assert_scales_up_to(what, run, 25, 400, 4, 8);
        }
        for (what, start, one, end) in [
            (
                "members",
                "class A<T> {\n",
                "protected a = 1\nprivate b(c = 1) { }\ndef d(T t) { }\nstatic A instance\n",
                "}\n",
            ),
            (
                "statements",
                "",
                "def a = b.sort().c(), d = b.unique()\ntry { } catch (ThreadDeath e) { throw e }\n",
                "",
            ),
            (
                "imports",
                "",
                "import a.*\nnew Date()\nclass B extends Permission { }\n",
                "",
            ),
            ("a cast", "interface A {\n", "def a()\n", "}\n[b: 1] as A\n"),
            ("variables", "int a = 1", ", b = c.sort()", "\n"),
            ("fields", "class A { volatile long a", ", b", " }\n"),
            ("a chain", "a", ".collect { it }.flatten()", "\n"),
        ] {
            let run = |n: usize| {
                std::hint::black_box(walk(&format!("{start}{}{end}", one.repeat(n))));
            };
            crate::scaling::assert_scales_up_to(what, run, 50, 800, 4, 8);
        }
        // what a class says is looked at once, not for each member
        let list = |n: usize, f: &dyn Fn(usize) -> String, by: &str| {
            (0..n).map(f).collect::<Vec<_>>().join(by)
        };
        let types = |n| list(n, &|i| format!("T{i}"), ", ");
        let interfaces = |n| list(n, &|i| format!("I{i}"), ", ");
        let open = |n| list(n, &|i| format!("def m{i}()\n"), "");
        let bodies = |n| list(n, &|i| format!("def m{i}() {{ }}\n"), "");
        let sources: [(&str, &dyn Fn(usize) -> String); 8] = [
            ("type parameters", &|n| {
                let methods = list(n, &|i| format!("def m{i}(T{i} a) {{ }}\n"), "");
                format!("class A<{}> {{\n{methods}}}\n", types(n))
            }),
            ("parents of a setup", &|n| {
                let methods = list(n, &|i| format!("def setup(B{i} a) {{ }}\n"), "");
                format!("class A implements {} {{\n{methods}}}\n", interfaces(n))
            }),
            ("parents of a clone", &|n| {
                let methods = "def clone() { }\n".repeat(n);
                format!("class A implements {} {{\n{methods}}}\n", interfaces(n))
            }),
            ("casts to one interface", &|n| {
                let casts = "x = [a: 1] as J\n".repeat(n);
                let (p, j) = (bodies(n), open(n));
                format!("trait P {{\n{p}}}\ninterface J extends P {{\n{j}}}\n{casts}")
            }),
            ("casts to many interfaces", &|n| {
                let casts = |i| format!("interface J{i} extends P {{ }}\nx = [a: 1] as J{i}\n");
                format!(
                    "trait Q {{\n{}}}\ninterface P extends Q {{\n{}}}\n{}",
                    bodies(n),
                    open(n),
                    list(n, &casts, "")
                )
            }),
            ("fields of an enum", &|n| {
                format!("enum A {{\nB;\n{}}}\n", "protected int a\n".repeat(n))
            }),
            ("constants of an enum", &|n| {
                let constants = list(n, &|i| format!("B{i} {{ def a() {{ }} }}"), ",\n");
                format!("enum A {{\n{constants}\n}}\n")
            }),
            ("star imports", &|n| {
                let imports = list(n, &|i| format!("import a{i}.*\n"), "");
                let uses = "new Date()\n@Singleton class A extends Permission { }\n".repeat(n);
                format!("{imports}{uses}")
            }),
        ];
        for (what, source) in sources {
            let run = |n: usize| {
                std::hint::black_box(walk(&source(n)));
            };
            crate::scaling::assert_scales_up_to(what, run, 125, 2_000, 4, 8);
        }
        // a line of classes, each below all before it, and casts to the last
        let run = |n: usize| {
            let mut src = String::from("interface A0 { void a0() }\n");
            for i in 1..n {
                let before = i - 1;
                src += &format!("interface A{i} extends A{before} {{ void a{i}() }}\n");
                src += &format!("class B{i} implements A{i} {{ void a0(b = 1) {{ }} }}\n");
                src += &format!("def b{i} = [:] as A{i}\n");
            }
            std::hint::black_box(walk(&src));
        };
        crate::scaling::assert_scales_up_to("ancestors", run, 100, 1600, 4, 8);
    }
}
