//! The walk shared by the CodeNarc rules that are grouped by theme (`exceptions`,
//! `concurrency`, ...): one pass over the nodes any of them asks for, which keeps the
//! declarations, closures and loops around the current node on a stack. A rule reads that
//! stack instead of climbing parents, which costs tree-sitter a walk from the root each time.

use super::ast::{Head, Lazy, annotations, has_modifier, is_comment, named, operator, variables};
use super::options::Options;
use super::{
    Rule, Violation, avoided, braces, calls, classes, concurrency, conventions, design, duplicates,
    exceptions, explicit, generic, grails, import_has, import_name, javadoc, junit, layout,
    logging, naming, security, serialization, shorter, simplify, sizes, style, unit_tests,
    unnecessary,
};
use crate::text;
use std::cell::{OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::rc::Rc;
use tree_sitter::Node;

/// Every theme's rules.
pub(super) const PARTS: &[&[Rule]] = &[
    exceptions::RULES,
    concurrency::RULES,
    security::RULES,
    serialization::RULES,
    logging::RULES,
    design::RULES,
    calls::RULES,
    junit::RULES,
    naming::RULES,
    sizes::RULES,
    generic::RULES,
    layout::RULES,
    braces::RULES,
    unnecessary::RULES,
    conventions::RULES,
    duplicates::RULES,
    shorter::RULES,
    simplify::RULES,
    explicit::RULES,
    avoided::RULES,
    style::RULES,
    classes::RULES,
    javadoc::RULES,
    grails::RULES,
    unit_tests::RULES,
];

/// Whether `rule` is one of `PARTS`, for the tests that list all that other rules report.
#[cfg(test)]
pub(super) fn themed(rule: &str) -> bool {
    place(rule).is_some()
}

/// The place of a rule in `PARTS`, which is its bit in `On`.
fn place(rule: &str) -> Option<usize> {
    PARTS.iter().copied().flatten().position(|r| r.name == rule)
}

/// The rules of `PARTS` that are on, a bit for each in order. What only rules that are off
/// need isn't worked out: a rule that is off can be reported or not.
#[derive(Clone, Copy)]
pub(super) struct On([u64; WORDS]);

const WORDS: usize = super::count(PARTS).div_ceil(64);

impl On {
    pub const ALL: On = On([u64::MAX; WORDS]);
    const NONE: On = On([0; WORDS]);

    pub fn new(on: impl Fn(&Rule) -> bool) -> On {
        let rules = PARTS.iter().copied().flatten();
        rules.enumerate().fold(On::NONE, |mut m, (i, r)| {
            m.0[i / 64] |= u64::from(on(r)) << (i % 64);
            m
        })
    }

    /// The rules with these names. A name that isn't in `PARTS` fails to compile.
    pub const fn of(names: &[&str]) -> On {
        let mut on = On::NONE;
        let mut n = 0;
        while n < names.len() {
            let (mut part, mut i, mut bit) = (0, 0, 0);
            loop {
                if i == PARTS[part].len() {
                    part += 1;
                    i = 0;
                } else if same(PARTS[part][i].name, names[n]) {
                    on.0[bit / 64] |= 1 << (bit % 64);
                    break;
                } else {
                    i += 1;
                    bit += 1;
                }
            }
            n += 1;
        }
        on
    }

    /// Every rule of one theme.
    const fn theme(rules: &[Rule]) -> On {
        let mut on = On::NONE;
        let mut i = 0;
        while i < rules.len() {
            on = on.and(On::of(&[rules[i].name]));
            i += 1;
        }
        on
    }

    /// These rules and those of `more`.
    const fn and(mut self, more: On) -> On {
        let mut i = 0;
        while i < WORDS {
            self.0[i] |= more.0[i];
            i += 1;
        }
        self
    }

    /// Whether one of `rules` is on.
    pub fn any(self, rules: On) -> bool {
        (0..WORDS).any(|i| self.0[i] & rules.0[i] != 0)
    }

    /// Whether `rule` is one of `PARTS` that is off, whose reports say nothing.
    pub fn is_off(self, rule: &str) -> bool {
        place(rule).is_some_and(|i| self.0[i / 64] >> (i % 64) & 1 == 0)
    }

    /// Whether a rule is on that needs the nodes of `MORE_KINDS` in the file `src`.
    pub fn needs_more_in(self, src: &str) -> bool {
        self.any(NEED_MORE) || (self.any(WEEK_YEAR) && src.contains("YY"))
    }
}

const fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let mut i = 0;
    while i < a.len() && i < b.len() && a[i] == b[i] {
        i += 1;
    }
    i == a.len() && i == b.len()
}

// the rules that each handler or pass of `check` works for, where it can be left out
const EXCEPTIONS: On = On::theme(exceptions::RULES);
const SECURITY: On = On::theme(security::RULES);
const LOGGING: On = On::theme(logging::RULES);
const NEW_THREADS: On = On::of(&["ThreadGroup", "ThisReferenceEscapesConstructor"]);
const SCRIPT_BINDINGS: On = On::of(&["NoScriptBindings"]);
const LOCKED_METHODS: On = On::of(&["SynchronizedMethod", "SynchronizedReadObjectMethod"]);
/// The rules on fields that aren't static.
pub(super) const OBJECT_FIELDS: On = On::of(&["VolatileArrayField", "ThreadLocalNotStaticFinal"]);
pub(super) const ASSIGNMENTS: On = On::of(&["UnnecessarySelfAssignment", "LocaleSetDefault"]);
const BUSY_WAIT: On = On::of(&["BusyWait"]);
const SERIAL_CLASS: On = On::of(&["SerializableClassMustDefineSerialVersionUID"]);
pub(super) const CLASS_SHAPE: On = On::of(&[
    "InterfaceNameSameAsSuperInterface",
    "ClassNameSameAsSuperclass",
    "CloneableWithoutClone",
    "EmptyClass",
]);
pub(super) const CONFUSING_NAMES: On = On::of(&["ConfusingMethodName"]);
const METHOD_SHAPE: On = On::of(&["BuilderMethodWithSideEffects", "EmptyMethod"]);
const PARAMETERS: On = On::of(&["UnusedMethodParameter", "UnusedPrivateMethodParameter"]);
const STATIC_ASSIGNMENT: On = On::of(&["AssignmentToStaticFieldFromInstanceMethod"]);
const RETURNS: On = On::of(&[
    "BooleanMethodReturnsNull",
    "ReturnsNullInsteadOfEmptyArray",
    "ReturnsNullInsteadOfEmptyCollection",
]);
const NEW_OBJECTS: On = On::of(&[
    "UnusedObject",
    "SimpleDateFormatMissingLocale",
    "HardCodedWindowsFileSeparator",
    "HardCodedWindowsRootDirectory",
]);
const BOOLEANS: On = On::of(&["UnnecessaryBooleanExpression"]);
const DISCARDED: On = On::of(&["UnusedArray", "UnusedObject"]);
/// The rules on calls besides those that `may_call` knows the names for.
const ANY_CALL: On = SECURITY.and(LOGGING).and(NEW_THREADS).and(On::of(&[
    "ThreadYield",
    "UseOfNotifyMethod",
    "BooleanGetBoolean",
    "ClassForName",
    "ExplicitGarbageCollection",
    "LocaleSetDefault",
]));
/// The rules that `naming::check` runs.
pub(super) const NAMING: On = On::theme(naming::RULES);
/// Those that `sizes::check` and `generic::check` run.
pub(super) const SIZES: On = On::theme(sizes::RULES);
pub(super) const GENERIC: On = On::theme(generic::RULES);
const DECLARATIONS: On = On::of(&["ConfusingMultipleReturns"]);
const UNNECESSARY: On = On::theme(unnecessary::RULES);
const SHORTER: On = On::theme(shorter::RULES);
const SIMPLIFY: On = On::theme(simplify::RULES);
const EXPLICIT: On = On::theme(explicit::RULES);
const AVOIDED: On = On::theme(avoided::RULES);
const UNIT_TESTS: On = On::theme(unit_tests::RULES);
/// The rules of `style`, which have a pass of their own.
const STYLE: On = On::theme(style::RULES).and(On::of(&["NoFloat"]));
/// Those of `classes`, which have one too.
const CLASSES: On = On::theme(classes::RULES);
/// The rules of `javadoc`, which have a pass of their own.
pub(super) const JAVADOC: On = On::theme(javadoc::RULES);
const GRAILS: On = On::theme(grails::RULES);
const IMPORTS: On = On::of(&["ImportFromSunPackages"]);
const OBSOLETE: On = On::of(&["HashtableIsObsolete", "VectorIsObsolete"]);
/// The rules of `layout`, which have a pass of their own, and those of them that look at more
/// than the file's first lines.
pub(super) const LAYOUT: On = On::theme(layout::RULES);
pub(super) const BRACES: On = On::theme(braces::RULES);
/// The rules of `conventions`, which have a pass of their own too.
pub(super) const CONVENTIONS: On = On::theme(conventions::RULES);
pub(super) const DUPLICATES: On = On::theme(duplicates::RULES);
pub(super) const COMMENTS: On =
    On::of(&["SpaceAfterCommentDelimiter", "SpaceBeforeCommentDelimiter"]);
pub(super) const LAYOUT_NODES: On = On::of(&[
    "BlockEndsWithBlankLine",
    "BlockStartsWithBlankLine",
    "ClassEndsWithBlankLine",
    "ClassStartsWithBlankLine",
    "ClosureStatementOnOpeningLineOfMultipleLineClosure",
    "MissingBlankLineBeforeAnnotatedField",
    "TrailingComma",
]);
/// On by default, and needs the strings of a file that has `YY`.
const WEEK_YEAR: On = On::of(&["DateFormatWeekYear"]);
/// The other rules for which `check` looks at `MORE_KINDS`.
const NEED_MORE: On = RETURNS
    .and(BOOLEANS)
    .and(DECLARATIONS)
    .and(UNNECESSARY)
    .and(SHORTER)
    .and(SIMPLIFY)
    .and(EXPLICIT)
    .and(AVOIDED)
    .and(On::of(&[
        "MultipleUnaryOperators",
        "GStringAsMapKey",
        "GStringExpressionWithinString",
        "LongLiteralWithLowerCaseL",
        "UseAssertTrueInsteadOfAssertEquals",
    ]));

/// Whether the file is one CodeNarc takes for a test by its name.
pub(super) fn is_test_file(path: &Path) -> bool {
    path.file_name()
        .and_then(|f| f.to_str())
        .and_then(|f| f.strip_suffix(".groovy"))
        .is_some_and(|f| {
            ["Spec", "Test", "Tests", "TestCase"]
                .iter()
                .any(|e| f.ends_with(e))
        })
}

/// Rules that leave out `*Test.groovy`, `*Spec.groovy` and the like: the ones CodeNarc
/// doesn't run there, and those whose code is right in a test.
#[cfg(test)]
pub(super) const NOT_IN_TESTS: &[&str] = &[
    "Instanceof",
    "JavaIoPackageAccess",
    "FileCreateTempFile",
    "InsecureRandom",
    "UnsafeImplementationAsMap",
    "UnusedObject",
    "StaticDateFormatField",
    "StaticSimpleDateFormatField",
    "UnnecessaryCollectionCall",
    "DuplicateListLiteral",
    "DuplicateMapLiteral",
    "DuplicateNumberLiteral",
    "DuplicateStringLiteral",
];

/// The node kinds `check` looks at.
pub(super) const KINDS: &[&str] = &[
    "class_declaration",
    "interface_declaration",
    "trait_declaration",
    "enum_declaration",
    "record_declaration",
    "method_declaration",
    "constructor_declaration",
    "field_declaration",
    "closure",
    "lambda_expression",
    "while_statement",
    "do_while_statement",
    "for_statement",
    "synchronized_statement",
    "catch_clause",
    "throw_statement",
    "if_statement",
    "method_invocation",
    "command_chain",
    "object_creation_expression",
    "import_declaration",
    "expression_statement",
    "assignment_expression",
    "array_creation_expression",
];

/// Those it looks at only for some rules, most of them off by default (`On::needs_more_in`).
pub(super) const MORE_KINDS: &[&str] = &[
    "instanceof_expression",
    "annotation",
    "return_statement",
    "binary_expression",
    "unary_expression",
    "local_variable_declaration",
    "map_entry",
    "named_argument",
    "number_literal",
    "string_literal",
    "assert_statement",
    "block",
    "ternary_expression",
    "try_statement",
    "cast_expression",
    "field_access",
    "gstring_brace_interpolation",
    "parenthesized_type_cast",
    "qualified_type",
    "safe_navigation_expression",
    "source_file",
    "subscript_expression",
];

/// What the rules know about the node they look at besides the node.
pub(super) struct Cx<'t, 'c> {
    pub src: &'t str,
    /// The rules that are on.
    pub on: On,
    /// What the config tells them.
    pub options: &'c Options,
    /// The scopes around it, outermost first.
    around: &'c [Scope<'t>],
    nodes: &'c [Node<'t>],
    /// Where the node is in `nodes`.
    at: usize,
    path: &'c Path,
    file: &'c File<'t>,
    tree: &'c Lazy<'t>,
}

/// A node that opens a scope (`opens_scope`), with what the rules ask of the scopes around
/// it. Each is worked out from the scope around it, so that no rule goes over the stack for
/// every node.
#[derive(Clone, Copy)]
struct Scope<'t> {
    node: Node<'t>,
    /// The innermost class, an anonymous one included: its place on the stack.
    class: Option<usize>,
    /// The innermost declaration.
    declaration: Option<Node<'t>>,
    /// The closure, lambda, method or class whose code this runs with.
    frame: Option<Node<'t>>,
    /// Whether that code is here in a `synchronized` block, and in a loop.
    locked: bool,
    looped: bool,
    /// Whether this is in a constructor of the innermost class.
    constructor: bool,
    annotation: bool,
}

impl<'t> Scope<'t> {
    fn new(src: &str, node: Node<'t>, stack: &[Scope<'t>]) -> Scope<'t> {
        let kind = node.kind();
        let mut s = stack.last().copied().unwrap_or(Scope {
            node,
            class: None,
            declaration: None,
            frame: None,
            locked: false,
            looped: false,
            constructor: false,
            annotation: false,
        });
        s.node = node;
        let anonymous =
            kind == "object_creation_expression" && node.child_by_field_name("body").is_some();
        if is_function(kind) && !s.constructor {
            s.constructor = s.class.is_some_and(|c| {
                is_type(stack[c].node.kind()) && name_of(src, stack[c].node) == name_of(src, node)
            });
        }
        if is_type(kind) || anonymous {
            s.class = Some(stack.len());
            s.constructor = false;
        }
        if is_type(kind) || is_function(kind) {
            s.declaration = Some(node);
        }
        if is_type(kind) || returns(kind) {
            s.frame = Some(node);
            s.locked = false;
            s.looped = false;
        }
        s.locked |= kind == "synchronized_statement";
        s.looped |= matches!(
            kind,
            "while_statement" | "do_while_statement" | "for_statement"
        );
        s.annotation |= kind == "annotation";
        s
    }
}

/// What the rules look up more than once in a file, worked out the first time.
#[derive(Default)]
struct File<'t> {
    imported: OnceCell<HashMap<&'t str, String>>,
    /// Where each `throw` starts, in order.
    throws: OnceCell<Vec<usize>>,
    /// Each class asked about, by its node id, and the script.
    types: RefCell<HashMap<usize, Type<'t>>>,
    script: OnceCell<Type<'t>>,
    /// What each class or method asked about says before its body, by its node id, and which
    /// classes are `Serializable`.
    heads: RefCell<HashMap<usize, Rc<Head<'t>>>>,
    serializable: RefCell<HashMap<usize, bool>>,
    /// The field declarations asked about, by their node ids, and which declare a logger.
    loggers: RefCell<HashMap<usize, bool>>,
    /// What the file calls `lock()` or the like on.
    locks: OnceCell<HashSet<&'t str>>,
    /// The names in the file's `synchronized` blocks and methods.
    guarded: OnceCell<HashSet<&'t str>>,
    /// The methods the file declares, and those it calls, by name.
    methods: OnceCell<HashSet<&'t str>>,
    called: OnceCell<HashSet<&'t str>>,
    /// The parameters and variables of each method or other member asked about, by its node
    /// id.
    locals: RefCell<HashMap<usize, HashSet<&'t str>>>,
    /// The closures seen so far that a filtering method such as `findAll` calls, each with
    /// its parameters.
    filters: RefCell<HashMap<usize, HashSet<&'t str>>>,
    /// Nodes that a node before them has something to say about, by id (`Cx::mark`).
    marked: RefCell<HashSet<usize>>,
    /// The classes a rule has seen something in, by the rule (`Cx::first`).
    seen: RefCell<HashSet<(usize, &'static str)>>,
    /// Whether the file imports something of JUnit 4 or later, and an `Immutable`.
    junit: OnceCell<bool>,
    pipeline: OnceCell<bool>,
    immutable: OnceCell<bool>,
    /// Where each comment starts, in order.
    comments: OnceCell<Vec<std::ops::Range<usize>>>,
    /// The statements that always end in a `return` (`Cx::always_returns`), by id.
    returning: OnceCell<HashSet<usize>>,
    /// The variables of a script's own code, that of its closures included.
    script_names: OnceCell<HashSet<&'t str>>,
    /// What declares each name in the file (`Cx::is_local`).
    declarations: OnceCell<HashMap<&'t str, Declarations>>,
    /// The `expect:` and `then:` blocks of Spock features, in order and apart.
    conditions: OnceCell<Vec<std::ops::Range<usize>>>,
    shorter: shorter::Facts<'t>,
    avoided: avoided::Facts,
    grails: grails::Facts<'t>,
    unit_tests: unit_tests::Facts,
}

type Bytes = std::ops::Range<usize>;

/// All that declares one name in a file: variables, parameters, fields and enum constants.
#[derive(Default)]
struct Declarations {
    /// From the start of the first to the end of the last.
    all: std::ops::Range<usize>,
    /// The nodes whose code sees one of them as a variable or parameter, by id, with the byte
    /// from which it does.
    scopes: HashMap<usize, usize>,
}

/// A field, with what the rules ask of it: worked out once, as one declaration can be of
/// many fields.
#[derive(Clone, Copy)]
pub(super) struct Field<'t> {
    pub declaration: Node<'t>,
    pub of_type: Option<Node<'t>>,
    pub value: Option<Node<'t>>,
    pub is_static: bool,
    pub is_final: bool,
    pub is_volatile: bool,
}

/// What `Cx::field` asks of a class, or of a script's own code.
struct Type<'t> {
    /// In order.
    members: Vec<Node<'t>>,
    fields: HashMap<&'t str, Field<'t>>,
    /// The names of its static methods.
    static_methods: OnceCell<HashSet<&'t str>>,
    /// Whether it extends or implements something, as an anonymous class always does.
    has_parent: bool,
}

impl<'t> Type<'t> {
    fn new(src: &'t str, n: Node<'t>) -> Type<'t> {
        let mut c = n.walk();
        let has_parent = !is_type(n.kind())
            || n.children(&mut c).any(|k| {
                matches!(
                    k.kind(),
                    "superclass" | "super_interfaces" | "extends_interfaces"
                )
            });
        Type::of(src, members(n), has_parent, |m| {
            m.kind() == "field_declaration"
        })
    }

    /// The script with the root node `root`, whose fields are the variables marked `@Field`.
    fn script(src: &'t str, root: Node<'t>) -> Type<'t> {
        let mut c = root.walk();
        let members = root.named_children(&mut c).collect();
        Type::of(src, members, false, |m| {
            m.kind().ends_with("_declaration") && annotations(src, *m).contains(&"Field")
        })
    }

    fn of(
        src: &'t str,
        members: Vec<Node<'t>>,
        has_parent: bool,
        is_field: impl Fn(&Node<'t>) -> bool,
    ) -> Type<'t> {
        let mut fields = HashMap::new();
        for m in members.iter().copied().filter(is_field) {
            let field = Field {
                declaration: m,
                of_type: m.child_by_field_name("type"),
                value: m.child_by_field_name("value"),
                is_static: is_static(m),
                is_final: has_modifier(m, "final"),
                is_volatile: has_modifier(m, "volatile"),
            };
            if matches!(m.kind(), "field_declaration" | "local_variable_declaration") {
                for (name, value) in variables(m) {
                    fields.insert(text(name, src), Field { value, ..field });
                }
            }
        }
        Type {
            members,
            fields,
            static_methods: OnceCell::new(),
            has_parent,
        }
    }

    /// The member that `n` is in.
    fn member_at(&self, n: Node) -> Option<Node<'t>> {
        let next = self
            .members
            .partition_point(|m| m.start_byte() <= n.start_byte());
        let m = *self.members[..next].last()?;
        (n.end_byte() <= m.end_byte()).then_some(m)
    }
}

/// Adds the names of the variables and parameters that `n` itself declares.
fn declared<'s>(src: &'s str, n: Node<'s>, names: &mut HashSet<&'s str>) {
    match n.kind() {
        "local_variable_declaration" | "multi_assignment_declaration" => {
            let all = super::unused::declarators(src, n);
            names.extend(all.into_iter().map(|(name, _)| name));
        }
        "formal_parameter"
        | "closure_parameter"
        | "catch_formal_parameter"
        | "resource"
        | "type_pattern"
        | "instanceof_expression" => {
            names.insert(name_of(src, n));
        }
        "for_in_statement" => {
            let all = ["variable", "index"].map(|f| n.child_by_field_name(f));
            names.extend(all.into_iter().flatten().map(|v| text(v, src)));
        }
        _ => {}
    }
}

/// The names of a closure's parameters, `it` when it lists none.
pub(super) fn closure_parameters<'t>(src: &'t str, closure: Node<'t>) -> Vec<&'t str> {
    let mut c = closure.walk();
    let list = closure
        .named_children(&mut c)
        .find(|k| k.kind() == "closure_parameters");
    let Some(ps) = list else { return vec!["it"] };
    named(ps).into_iter().map(|p| name_of(src, p)).collect()
}

pub(super) fn is_type(kind: &str) -> bool {
    matches!(
        kind,
        "class_declaration"
            | "interface_declaration"
            | "trait_declaration"
            | "enum_declaration"
            | "record_declaration"
    )
}

pub(super) fn is_function(kind: &str) -> bool {
    matches!(kind, "method_declaration" | "constructor_declaration")
}

/// The kinds that `Cx::around` holds.
fn opens_scope(kind: &str) -> bool {
    is_type(kind)
        || is_function(kind)
        || matches!(
            kind,
            "closure"
                | "lambda_expression"
                | "while_statement"
                | "do_while_statement"
                | "for_statement"
                | "synchronized_statement"
                | "object_creation_expression"
                | "annotation"
        )
}

/// The kinds whose code a `return` leaves.
fn returns(kind: &str) -> bool {
    is_function(kind) || matches!(kind, "closure" | "lambda_expression")
}

impl<'t> Cx<'t, '_> {
    /// The innermost type declaration around the node, unless an anonymous class is closer.
    pub fn class(&self) -> Option<Node<'t>> {
        self.classes().next().filter(|n| is_type(n.kind()))
    }

    /// The classes around the node, anonymous ones included, innermost first.
    pub fn classes(&self) -> impl Iterator<Item = Node<'t>> + '_ {
        let of = |i: usize| self.around[..i].last().and_then(|s| s.class);
        std::iter::successors(of(self.around.len()), move |&c| of(c)).map(|c| self.around[c].node)
    }

    /// What `n`, a class or method around the node, says before its body.
    pub fn head(&self, n: Node<'t>) -> Rc<Head<'t>> {
        let mut all = self.file.heads.borrow_mut();
        let head = all.entry(n.id());
        head.or_insert_with(|| Rc::new(Head::new(self.src, n)))
            .clone()
    }

    /// Whether `class` says itself that it is `Serializable`.
    pub fn is_serializable(&self, class: Node) -> bool {
        let mut all = self.file.serializable.borrow_mut();
        *all.entry(class.id()).or_insert_with(|| {
            named_types(self.src, class, "super_interfaces")
                .iter()
                .any(|t| self.is_jdk(t, "java.io", "Serializable"))
        })
    }

    /// Whether the field declaration `f`, which can be of many names, declares a logger, as
    /// `look` says.
    pub fn is_logger(&self, f: Node<'t>, look: impl FnOnce(Node<'t>) -> bool) -> bool {
        let mut all = self.file.loggers.borrow_mut();
        *all.entry(f.id()).or_insert_with(|| look(f))
    }

    /// Whether any scope is around the node.
    pub fn nested(&self) -> bool {
        !self.around.is_empty()
    }

    /// The innermost type, method or constructor declaration around the node.
    pub fn declaration(&self) -> Option<Node<'t>> {
        self.around.last()?.declaration
    }

    /// The closure, lambda, method or class that the node runs with.
    pub fn frame(&self) -> Option<Node<'t>> {
        self.around.last()?.frame
    }

    /// Whether the node is in a `synchronized` block of its frame.
    pub fn locked(&self) -> bool {
        self.around.last().is_some_and(|s| s.locked)
    }

    /// Whether the node is in a loop of its frame.
    pub fn looped(&self) -> bool {
        self.around.last().is_some_and(|s| s.looped)
    }

    /// Whether the node is in a constructor of the class it is in.
    pub fn in_constructor(&self) -> bool {
        self.around.last().is_some_and(|s| s.constructor)
    }

    /// Whether the node is in an annotation.
    pub fn in_annotation(&self) -> bool {
        self.around.last().is_some_and(|s| s.annotation)
    }

    /// The statement that `n`, the node looked at, is all of.
    pub fn statement(&self, n: Node) -> Option<Node<'t>> {
        let s = *self.nodes[..self.at].last()?;
        (s.kind() == "expression_statement"
            && s.start_byte() == n.start_byte()
            && matches!(self.src[n.end_byte()..s.end_byte()].trim(), "" | ";"))
        .then_some(s)
    }

    /// The first of `nodes` after the one looked at that starts at `from` or later.
    pub fn node_after(&self, from: usize) -> Option<Node<'t>> {
        let rest = &self.nodes[self.at + 1..];
        rest.get(rest.partition_point(|n| n.start_byte() < from))
            .copied()
    }

    /// What the rules of `shorter` know about the file.
    pub fn shorter(&self) -> &shorter::Facts<'t> {
        &self.file.shorter
    }

    /// What the rules of `avoided` know about the file.
    pub fn avoided(&self) -> &avoided::Facts {
        &self.file.avoided
    }

    /// What the rules of `grails` know about the file.
    pub fn grails(&self) -> &grails::Facts<'t> {
        &self.file.grails
    }

    pub fn path(&self) -> &Path {
        self.path
    }

    /// What the rules of `unit_tests` know about the file.
    pub fn unit_tests(&self) -> &unit_tests::Facts {
        &self.file.unit_tests
    }

    /// Every node of the kinds the walk looks at, in order.
    pub fn all(&self) -> impl Iterator<Item = Node<'t>> + '_ {
        self.nodes.iter().copied()
    }

    pub fn root(&self) -> Node<'t> {
        self.tree.root()
    }

    /// Whether Jenkins runs the file as a pipeline (`jenkins::is_pipeline`).
    pub fn is_pipeline(&self) -> bool {
        let look = || super::jenkins::is_pipeline(self.path, self.tree);
        *self.file.pipeline.get_or_init(look)
    }

    pub fn is_gradle(&self) -> bool {
        self.path.extension().is_some_and(|e| e == "gradle")
    }

    /// Whether the innermost class has a field or property `name` of its own.
    pub fn own_field(&self, name: &str) -> bool {
        self.class().is_some_and(|c| {
            let mut all = self.file.types.borrow_mut();
            let class = all.entry(c.id()).or_insert_with(|| Type::new(self.src, c));
            class.fields.contains_key(name)
        })
    }

    /// Whether the innermost class has a static method `name`.
    pub fn has_static_method(&self, name: &str) -> bool {
        // few classes have one, and the few calls that ask are of a setter
        self.has_method(name)
            && self.class().is_some_and(|c| {
                let mut all = self.file.types.borrow_mut();
                let class = all.entry(c.id()).or_insert_with(|| Type::new(self.src, c));
                let methods = class.static_methods.get_or_init(|| {
                    let members = class.members.iter();
                    members
                        .filter(|m| is_function(m.kind()) && has_modifier(**m, "static"))
                        .map(|m| name_of(self.src, *m))
                        .collect()
                });
                methods.contains(name)
            })
    }

    /// Whether `name` is declared where the node can see it: in a method or closure around
    /// it, as a field of a class around it, or in the script's own code.
    pub fn sees_declaration(&self, name: &str) -> bool {
        let mut in_method = false;
        for scope in self.around.iter().rev().map(|s| s.node) {
            let kind = scope.kind();
            if is_function(kind) {
                in_method |= kind.ends_with("_declaration");
                if self.declares(scope, name) {
                    return true;
                }
            } else if is_type(kind) {
                let mut all = self.file.types.borrow_mut();
                let class = all
                    .entry(scope.id())
                    .or_insert_with(|| Type::new(self.src, scope));
                if class.fields.contains_key(name) {
                    return true;
                }
            }
        }
        if in_method || self.classes().next().is_some() {
            return false;
        }
        let names = self.file.script_names.get_or_init(|| {
            let mut names = HashSet::new();
            crate::preorder(self.tree.root(), |x| {
                declared(self.src, x, &mut names);
                !is_type(x.kind()) && x.kind() != "method_declaration"
            });
            names
        });
        names.contains(name)
    }

    /// Whether `name` is surely a variable or parameter where `n` is: declared before it in a
    /// block, loop, `catch`, closure or method around it, and nowhere else in the file. Another
    /// name can be a property, whose getter may do something each time.
    pub fn is_local(&self, n: Node, name: &str) -> bool {
        let known = self.scope(n, name);
        known.is_some_and(|(p, all)| p.start <= all.start && all.end <= p.end)
    }

    /// The same, where the file can declare the name elsewhere too.
    pub fn is_variable(&self, n: Node, name: &str) -> bool {
        self.scope(n, name).is_some()
    }

    /// The bytes of what `n` sees the variable `name` in, and of all declarations of the name.
    fn scope(&self, n: Node, name: &str) -> Option<(Bytes, &Bytes)> {
        let all = self.file.declarations.get_or_init(|| self.declarations());
        let known = all.get(name).filter(|d| !d.scopes.is_empty())?;
        let mut at = n;
        // deeper code isn't looked at, so that each name in it doesn't go through all around it
        for _ in 0..100 {
            let p = self.parent(at)?;
            if known
                .scopes
                .get(&p.id())
                .is_some_and(|from| *from <= n.start_byte())
            {
                return Some((p.byte_range(), &known.all));
            }
            if p.kind().ends_with("_declaration") && p.kind() != "local_variable_declaration"
                || p.kind() == "class_body"
            {
                return None;
            }
            at = p;
        }
        None
    }

    fn declarations(&self) -> HashMap<&'t str, Declarations> {
        let mut all: HashMap<&'t str, Declarations> = HashMap::new();
        crate::preorder(self.tree.root(), |n| {
            let mut names = HashSet::new();
            declared(self.src, n, &mut names);
            match n.kind() {
                "field_declaration" => {
                    let fields = super::unused::declarators(self.src, n);
                    names.extend(fields.into_iter().map(|(name, _)| name));
                }
                "enum_constant" | "record_component" => {
                    names.insert(name_of(self.src, n));
                }
                _ => {}
            }
            if !names.is_empty() {
                let scope = self.scope_of(n);
                for name in names {
                    let of_name = all.entry(name).or_insert_with(|| Declarations {
                        all: n.byte_range(),
                        scopes: HashMap::new(),
                    });
                    of_name.all.end = of_name.all.end.max(n.end_byte());
                    if let Some((scope, from)) = scope {
                        of_name.scopes.entry(scope).or_insert(from);
                    }
                }
            }
            true
        });
        all
    }

    /// The node in which the variable or parameter that `n` declares can be read, by its id, and
    /// from where. `None` when that isn't sure, and for what is no variable.
    fn scope_of(&self, n: Node) -> Option<(usize, usize)> {
        let mut p = self.parent(n)?;
        match n.kind() {
            "local_variable_declaration" | "multi_assignment_declaration" => {
                if annotations(self.src, n).contains(&"Field") {
                    return None;
                }
                while p.kind() == "labeled_statement" {
                    p = self.parent(p)?;
                }
                matches!(
                    p.kind(),
                    "block"
                        | "closure"
                        | "source_file"
                        | "switch_case"
                        | "switch_default"
                        | "for_statement"
                )
                .then(|| (p.id(), n.end_byte()))
            }
            "for_in_statement" => Some((n.id(), n.child_by_field_name("body")?.start_byte())),
            "formal_parameter" | "closure_parameter" => {
                if p.kind().ends_with("_parameters") {
                    p = self.parent(p)?;
                }
                returns(p.kind()).then(|| (p.id(), n.end_byte()))
            }
            "catch_formal_parameter" => {
                (p.kind() == "catch_clause").then(|| (p.id(), n.end_byte()))
            }
            _ => None,
        }
    }

    /// Whether `n` is in the `expect:` or `then:` block of a Spock feature, where an assignment
    /// among the conditions doesn't compile.
    pub fn in_conditions(&self, n: Node) -> bool {
        let look = || {
            let mut nodes = Vec::new();
            crate::preorder(self.tree.root(), |n| {
                nodes.extend(matches!(n.kind(), "block" | "closure").then_some(n));
                true
            });
            conditions(self.src, nodes)
        };
        let all = self.file.conditions.get_or_init(look);
        let i = all.partition_point(|r| r.end <= n.start_byte());
        all.get(i).is_some_and(|r| r.start <= n.start_byte())
    }

    /// `is_dropped`, for the node looked at.
    pub fn is_dropped(&self, s: Node) -> bool {
        is_dropped(self.tree, s)
    }

    /// The node around `n`. Asking builds an index of the whole tree, once per file.
    pub fn parent(&self, n: Node) -> Option<Node<'t>> {
        self.tree.parent(n)
    }

    /// The named node after `n` in its parent.
    pub fn after(&self, n: Node) -> Option<Node<'t>> {
        self.tree.after(n)
    }

    /// Whether there is a comment in these bytes.
    pub fn has_comment(&self, range: std::ops::Range<usize>) -> bool {
        let all = self.comments();
        let next = all.partition_point(|c| c.start < range.start);
        all.get(next).is_some_and(|c| c.start < range.end)
    }

    /// Where the file's comments are, in order.
    pub fn comments(&self) -> &[std::ops::Range<usize>] {
        self.file.comments.get_or_init(|| {
            let mut all = Vec::new();
            crate::preorder(self.tree.root(), |n| {
                let comment = is_comment(n);
                if comment {
                    all.push(n.byte_range());
                }
                !comment
            });
            all
        })
    }

    /// Whether every way through the statement `s` comes to a `return` in it: an `if` with a
    /// `return` in each branch, or a block with such a statement.
    pub fn always_returns(&self, s: Node) -> bool {
        let all = self.file.returning.get_or_init(|| {
            let mut all = HashSet::new();
            // what is in a node comes after it
            for n in self.nodes.iter().rev() {
                let has = |field| {
                    n.child_by_field_name(field)
                        .is_some_and(|b| all.contains(&b.id()))
                };
                let returns = match n.kind() {
                    "return_statement" => true,
                    "if_statement" => has("consequence") && has("alternative"),
                    "block" => {
                        let mut c = n.walk();
                        n.named_children(&mut c).any(|s| all.contains(&s.id()))
                    }
                    _ => false,
                };
                if returns {
                    all.insert(n.id());
                }
            }
            all
        });
        all.contains(&s.id())
    }

    /// Leaves a mark on a node that comes later.
    pub fn mark(&self, n: Node) {
        self.file.marked.borrow_mut().insert(n.id());
    }

    pub fn is_marked(&self, n: Node) -> bool {
        self.file.marked.borrow().contains(&n.id())
    }

    /// Whether `n` has a `throw` in it.
    pub fn throws(&self, n: Node) -> bool {
        let all = self.file.throws.get_or_init(|| {
            let throws = self.nodes.iter().filter(|n| n.kind() == "throw_statement");
            throws.map(|n| n.start_byte()).collect()
        });
        let next = all.partition_point(|&t| t < n.start_byte());
        all.get(next).is_some_and(|&t| t < n.end_byte())
    }

    /// Whether this is the first time `rule` asks about `class`.
    pub fn first(&self, class: Node, rule: &'static str) -> bool {
        self.file.seen.borrow_mut().insert((class.id(), rule))
    }

    /// Notes that the class around the node has a logger; whether it had one before.
    pub fn another_logger(&self) -> bool {
        let class = self.classes().next().map_or(0, |c| c.id());
        !self
            .file
            .seen
            .borrow_mut()
            .insert((class, "MultipleLoggers"))
    }

    /// Whether an import mentions `Immutable`, of any package.
    pub fn imports_immutable(&self) -> bool {
        *self.file.immutable.get_or_init(|| {
            self.nodes.iter().any(|n| {
                n.kind() == "import_declaration" && text(*n, self.src).contains("Immutable")
            })
        })
    }

    /// Whether the file imports something of JUnit 4 or later.
    pub fn uses_junit(&self) -> bool {
        // few files do, so the names are read only where the text has it
        *self.file.junit.get_or_init(|| {
            self.nodes.iter().any(|n| {
                n.kind() == "import_declaration"
                    && text(*n, self.src).contains("junit")
                    && import_name(*n, self.src).0.starts_with("org.junit.")
            })
        })
    }

    pub fn in_test_file(&self) -> bool {
        is_test_file(self.path)
    }

    /// Whether `t`, a type as written, is the JDK class `package.name`: by its full name, or
    /// by its simple name when the file neither imports nor declares another class of that name.
    pub fn is_jdk(&self, t: &str, package: &str, name: &str) -> bool {
        if t == name {
            let other = self.imported().get(name);
            return other.is_none_or(|full| full.rsplit_once('.') == Some((package, name)))
                && !self.shorter().classes(self).contains(name);
        }
        // `t` can be a long expression, so no search in it
        t.strip_suffix(name).and_then(|p| p.strip_suffix('.')) == Some(package)
    }

    /// The declaration of the field or property that `name` means where the node is: of the
    /// class it is in, of one around that, or a script's `@Field`. `None` also when that
    /// can't be told from the file: when the method or closure declares the name anywhere,
    /// or a class on the way has a parent, which may have a field of that name. So `None`
    /// doesn't mean that there is no such field.
    pub fn field(&self, name: &str) -> Option<Field<'t>> {
        let at = self.nodes[self.at];
        for scope in self.around.iter().rev().map(|s| s.node) {
            let kind = scope.kind();
            if is_function(kind) && self.declares(scope, name) {
                return None;
            }
            let anonymous =
                kind == "object_creation_expression" && scope.child_by_field_name("body").is_some();
            if !is_type(kind) && !anonymous {
                continue;
            }
            let mut all = self.file.types.borrow_mut();
            let class = all
                .entry(scope.id())
                .or_insert_with(|| Type::new(self.src, scope));
            // a closure that a field is set to, or an initializer; of a class in this one
            // the scopes were looked at above
            let member = class.member_at(at).filter(|m| !is_type(m.kind()));
            if member.is_some_and(|m| self.declares(m, name)) {
                return None;
            }
            if let Some(f) = class.fields.get(name) {
                return Some(*f);
            }
            if class.has_parent {
                return None;
            }
        }
        if self.classes().next().is_some() {
            return None; // a class doesn't see the variables of the script it is in
        }
        let script = self
            .file
            .script
            .get_or_init(|| Type::script(self.src, self.root()));
        if script.member_at(at).is_some_and(|m| self.declares(m, name)) {
            return None;
        }
        script.fields.get(name).copied()
    }

    /// Whether `n` declares a parameter or variable `name` anywhere in it, the methods in it
    /// left out.
    fn declares(&self, n: Node<'t>, name: &str) -> bool {
        let mut all = self.file.locals.borrow_mut();
        let names = all.entry(n.id()).or_insert_with(|| {
            let mut names = HashSet::new();
            crate::preorder(n, |x| {
                if x.kind() == "method_declaration" && x != n {
                    return false; // has its own
                }
                declared(self.src, x, &mut names);
                true
            });
            names
        });
        names.contains(name)
    }

    /// Notes that a filtering method such as `findAll` calls `closure`.
    pub fn mark_filter(&self, closure: Node<'t>) {
        let parameters = closure_parameters(self.src, closure);
        let mut all = self.file.filters.borrow_mut();
        all.insert(closure.id(), parameters.into_iter().collect());
    }

    /// Whether the node runs in a closure that `mark_filter` was told of.
    pub fn in_filter(&self) -> bool {
        let all = self.file.filters.borrow();
        !all.is_empty() && self.frame().is_some_and(|f| all.contains_key(&f.id()))
    }

    /// Whether `name` is a parameter of that closure.
    pub fn filter_parameter(&self, name: &str) -> bool {
        let all = self.file.filters.borrow();
        self.frame()
            .and_then(|f| all.get(&f.id()))
            .is_some_and(|ps| ps.contains(name))
    }

    /// Whether the file calls `name.lock()`, `name.tryLock()` or the like.
    pub fn taken_as_lock(&self, name: &str) -> bool {
        let all = self.file.locks.get_or_init(|| {
            self.calls()
                .filter(|(_, f)| f.to_ascii_lowercase().contains("lock"))
                .filter_map(|(o, _)| o.map(|o| text(o, self.src).trim_start_matches("this.")))
                .collect()
        });
        all.contains(name)
    }

    /// Whether the file calls a method `name` on anything, or refers to one (`x.&name`).
    pub fn is_called(&self, name: &str) -> bool {
        let all = self.file.called.get_or_init(|| {
            let mut all: HashSet<&str> = self.calls().map(|(_, name)| name).collect();
            // `'a name'()`
            for n in self
                .nodes
                .iter()
                .filter(|n| n.kind() == "method_invocation")
            {
                let f = n.child(0).map_or("", |f| text(f, self.src));
                if let Some(q) = f.chars().next_back().filter(|c| matches!(c, '\'' | '"')) {
                    all.extend(f[..f.len() - 1].rsplit(q).next());
                }
            }
            for mark in [".&", "::"] {
                all.extend(self.src.split(mark).skip(1).filter_map(|s| {
                    let s = s.trim_start();
                    s.split(|c: char| !c.is_alphanumeric() && c != '_').next()
                }));
            }
            all
        });
        all.contains(name)
    }

    /// Whether `name` is in a `synchronized` block or method of the file, or in
    /// `name.clone()`.
    pub fn is_guarded(&self, name: &str) -> bool {
        let all = self.file.guarded.get_or_init(|| {
            let mut all: HashSet<&str> = self
                .calls()
                .filter(|(_, f)| *f == "clone")
                .filter_map(|(o, _)| o.map(|o| text(o, self.src)))
                .collect();
            let mut end = 0;
            for n in self.nodes {
                let guards = match n.kind() {
                    "synchronized_statement" => true,
                    // a method without a type looks like a constructor
                    "method_declaration" | "constructor_declaration" => {
                        has_modifier(*n, "synchronized")
                            || annotations(self.src, *n).iter().any(|a| {
                                matches!(*a, "Synchronized" | "WithReadLock" | "WithWriteLock")
                            })
                    }
                    _ => false,
                };
                // one in another adds nothing
                if guards && n.end_byte() > end {
                    end = n.end_byte();
                    let words = text(*n, self.src);
                    all.extend(words.split(|c: char| !c.is_alphanumeric() && c != '_'));
                }
            }
            all
        });
        all.contains(name)
    }

    /// Whether the file declares a method `name`.
    pub fn has_method(&self, name: &str) -> bool {
        let all = self.file.methods.get_or_init(|| {
            let methods = self.nodes.iter().filter(|n| is_function(n.kind()));
            methods.map(|n| name_of(self.src, *n)).collect()
        });
        all.contains(name)
    }

    /// The method calls of the whole file.
    fn calls(&self) -> impl Iterator<Item = (Option<Node<'t>>, &'t str)> + '_ {
        let calls = self
            .nodes
            .iter()
            .filter(|n| matches!(n.kind(), "method_invocation" | "command_chain"));
        calls.filter_map(|n| called(self.src, *n))
    }

    /// The full name of the class the file imports as `name`.
    pub fn imported_as(&self, name: &str) -> Option<&str> {
        self.imported().get(name).map(String::as_str)
    }

    /// The class each simple name means by a single-class import.
    fn imported(&self) -> &HashMap<&'t str, String> {
        self.file.imported.get_or_init(|| {
            self.nodes
                .iter()
                .filter(|n| n.kind() == "import_declaration")
                .filter(|n| !import_has(**n, "static") && !import_has(**n, ".*"))
                .map(|n| {
                    let (full, simple) = import_name(*n, self.src);
                    (simple, full)
                })
                .collect()
        })
    }
}

/// The `expect:` and `then:` blocks of Spock features, and the others that can hold conditions,
/// in order and apart. `nodes`: in the order of the file, with all blocks and closures.
pub(super) fn conditions<'t>(
    src: &str,
    nodes: impl IntoIterator<Item = Node<'t>>,
) -> Vec<std::ops::Range<usize>> {
    let mut all: Vec<std::ops::Range<usize>> = Vec::new();
    for b in nodes {
        if !matches!(b.kind(), "block" | "closure") {
            continue;
        }
        let mut from = None;
        let mut add = |from: Option<usize>, end| {
            if let Some(from) = from
                && all.last().is_none_or(|last| last.end <= from)
            {
                all.push(from..end);
            }
        };
        for s in b.named_children(&mut b.walk()) {
            if s.kind() != "labeled_statement" {
                continue;
            }
            let label = s.child_by_field_name("label");
            match label.map(|l| text(l, src)) {
                None | Some("and") => {}
                Some(label) => {
                    add(from, s.start_byte());
                    from = matches!(label, "expect" | "then" | "filter").then(|| s.start_byte());
                }
            }
        }
        add(from, b.end_byte());
    }
    all
}

/// Whether the value of the statement `s` is surely not what its method, closure or script
/// returns: another statement of the same block runs after it. Not before the `else` of a
/// branch without braces, nor before a `break`: the value of a `switch` is that of the
/// statement before the `break`.
pub(super) fn is_dropped(tree: &Lazy, s: Node) -> bool {
    let in_block = tree.parent(s).is_some_and(|p| {
        matches!(
            p.kind(),
            "block" | "closure" | "source_file" | "switch_case" | "switch_default"
        )
    });
    in_block && is_dropped_before(std::iter::successors(tree.after(s), |n| tree.after(*n)))
}

/// The same for a statement of a block, with the named nodes `after` it there.
pub(super) fn is_dropped_before<'t>(after: impl IntoIterator<Item = Node<'t>>) -> bool {
    for n in after {
        // a script's methods, classes and imports don't run after it
        let runs = !is_comment(n)
            && (!n.kind().ends_with("_declaration")
                || matches!(
                    n.kind(),
                    "local_variable_declaration" | "multi_assignment_declaration"
                ));
        if runs {
            let mut s = n;
            while s.kind() == "labeled_statement"
                && let Some(inner) = s.child_by_field_name("statement")
            {
                s = inner;
            }
            return s.kind() != "break_statement";
        }
    }
    false
}

/// A type as written, less its type arguments and any spaces: `List` for `List<String>`.
pub(super) fn type_name(src: &str, t: Node) -> String {
    let t = t.child_by_field_name("base").unwrap_or(t);
    text(t, src).split_whitespace().collect()
}

/// The types a declaration names in its `extends` or `implements` clause (`clause` is the
/// grammar's kind for it), as `type_name` gives them.
pub(super) fn named_types(src: &str, decl: Node, clause: &str) -> Vec<String> {
    let mut c = decl.walk();
    let mut out = Vec::new();
    for k in decl.children(&mut c).filter(|k| k.kind() == clause) {
        let mut c = k.walk();
        out.extend(
            k.named_children(&mut c)
                .filter(|t| t.kind().ends_with("type") || t.kind() == "type_identifier")
                .map(|t| type_name(src, t)),
        );
    }
    out
}

pub(super) fn name_of<'t>(src: &'t str, n: Node) -> &'t str {
    n.child_by_field_name("name").map_or("", |x| text(x, src))
}

/// The names of a file's types, each kept once with the type around it. The JVM's name for a
/// nested one, `Outer$Inner`, is only put together when it is asked for: kept for each type,
/// they would take up space quadratic in the file.
#[derive(Default)]
pub(super) struct TypeNames<'t>(Vec<(&'t str, Option<usize>)>);

/// The longest name `TypeNames::full` gives, in bytes: of a longer one, the innermost names
/// that fit. A class file is named after its class, and file systems stop at about this.
pub(super) const LONGEST_NAME: usize = 255;

impl<'t> TypeNames<'t> {
    /// Adds the type `own` in the type `outer`, and says which it is.
    pub fn add(&mut self, own: &'t str, outer: Option<usize>) -> usize {
        self.0.push((own, outer));
        self.0.len() - 1
    }

    pub fn own(&self, of: usize) -> &'t str {
        self.0[of].0
    }

    pub fn full(&self, of: usize) -> String {
        let (own, mut outer) = self.0[of];
        let mut end = own.len().min(LONGEST_NAME);
        while !own.is_char_boundary(end) {
            end -= 1;
        }
        let mut names = vec![&own[..end]];
        let mut length = names[0].len();
        while let Some((name, next)) = outer.map(|o| self.0[o]) {
            length += name.len() + 1;
            if length > LONGEST_NAME {
                break;
            }
            names.push(name);
            outer = next;
        }
        names.reverse();
        names.join("$")
    }
}

/// The members of a type declaration's body.
pub(super) fn members<'t>(decl: Node<'t>) -> Vec<Node<'t>> {
    decl.child_by_field_name("body").map_or_else(Vec::new, |b| {
        let mut c = b.walk();
        b.named_children(&mut c).collect()
    })
}

/// Whether a call can be of a method that a rule on by default looks for, by the last word
/// before its arguments: cheaper than `called`, for the many that can't.
fn may_call(src: &str, n: Node) -> bool {
    let Some(f) = n.child(0) else { return false };
    let t = text(f, src);
    let start = t
        .bytes()
        .rposition(|b| !b.is_ascii_alphanumeric())
        .map_or(0, |i| i + 1);
    let name = &t.as_bytes()[start..];
    matches!(
        name,
        b"wait" | b"collectAll" | b"containsAll" | b"retainAll"
    ) || std::str::from_utf8(name).is_ok_and(calls::filters)
}

/// A method call: what it is called on, and its name. `None` for a call without a plain name.
pub(super) fn called<'s, 't>(src: &'s str, n: Node<'t>) -> Option<(Option<Node<'t>>, &'s str)> {
    let f = match n.kind() {
        "method_invocation" => n.child_by_field_name("function")?,
        "command_chain" => n.child_by_field_name("receiver")?,
        _ => return None,
    };
    let member = |field| {
        let m = f
            .child_by_field_name(field)
            .filter(|m| m.kind() == "identifier")?;
        Some((f.child_by_field_name("object"), text(m, src)))
    };
    match f.kind() {
        "identifier" => Some((None, text(f, src))),
        "field_access" => member("field"),
        "safe_navigation_expression" => member("property"),
        _ => None,
    }
}

/// The arguments of a call or a `new`, a closure after the parentheses included. Named ones
/// are listed one by one.
pub(super) fn arguments<'t>(n: Node<'t>) -> Vec<Node<'t>> {
    let mut c = n.walk();
    if n.kind() == "command_chain" {
        return n.children_by_field_name("argument", &mut c).collect();
    }
    let mut out = Vec::new();
    if let Some(a) = n.child_by_field_name("arguments") {
        let mut c = a.walk();
        out.extend(a.named_children(&mut c).filter(|x| !is_comment(*x)));
    }
    out.extend(n.child_by_field_name("closure"));
    out
}

/// The statements of a block, without comments.
pub(super) fn block_statements<'t>(b: Node<'t>) -> Vec<Node<'t>> {
    named(b)
}

/// Whether a field is a constant or a variable of the class, not of its instances.
pub(super) fn is_static(field: Node) -> bool {
    has_modifier(field, "static")
}

/// `nodes`: the nodes of the kinds in `KINDS`, in preorder; `leaves`: those that can hold a
/// name (`unused::LEAVES`). Of `MORE_KINDS` they can be missing if no rule needs those.
#[allow(clippy::too_many_arguments)] // what a file is, and what the config says
pub(super) fn check<'t>(
    path: &Path,
    src: &'t str,
    on: On,
    options: &Options,
    nodes: &[Node<'t>],
    tree: &Lazy<'t>,
    leaves: &[Node],
    v: &mut Vec<Violation>,
) {
    let (unnecessary, shorter) = (on.any(UNNECESSARY), on.any(SHORTER));
    let (simplify, explicit) = (on.any(SIMPLIFY), on.any(EXPLICIT));
    let (avoid, tests) = (on.any(AVOIDED), on.any(UNIT_TESTS));
    let grails = on.any(GRAILS);
    let file = File::default();
    let mut around: Vec<Scope> = Vec::new();
    // the methods and closures that return something, each with its `return`s, and which of
    // them (if it is there yet) each method or closure around the node is
    let mut functions: Vec<(Node, Vec<Node>)> = Vec::new();
    let mut open: Vec<(Node, Option<usize>)> = Vec::new();
    let mut parameters = Vec::new();
    // what the rules on a class find when the walk comes to one of its methods, and where it
    // goes: before what the rules on methods find at the same place
    let mut classes = Vec::new();
    let start = v.len();
    for (at, &n) in nodes.iter().enumerate() {
        let kind = n.kind();
        // only there for `Cx::statement`
        if kind == "expression_statement" {
            continue;
        }
        while let Some(s) = around.pop_if(|s| s.node.end_byte() <= n.start_byte()) {
            if returns(s.node.kind()) {
                open.pop();
            }
        }
        let cx = Cx {
            src,
            on,
            options,
            around: &around,
            nodes,
            at,
            path,
            file: &file,
            tree,
        };
        if unnecessary {
            unnecessary::node(&cx, kind, n, v);
        }
        if shorter {
            shorter::node(&cx, kind, n, v);
        }
        if simplify {
            simplify::node(&cx, kind, n, v);
        }
        if explicit {
            explicit::node(&cx, kind, n, v);
        }
        if avoid {
            avoided::node(&cx, kind, n, v);
        }
        if grails {
            grails::node(&cx, kind, n, v);
        }
        if tests {
            unit_tests::node(&cx, kind, n, v);
        }
        match kind {
            "method_invocation" | "command_chain" => {
                if on.any(BOOLEANS) {
                    calls::arguments_of(&cx, n);
                }
                // most calls are of no interest to the rules on by default
                if (on.any(ANY_CALL) || may_call(src, n))
                    && let Some((object, name)) = called(src, n)
                {
                    concurrency::call(&cx, n, object, name, v);
                    if on.any(SECURITY) {
                        security::call(&cx, n, object, name, v);
                    }
                    if on.any(LOGGING) {
                        logging::call(n, name, v);
                    }
                    calls::call(&cx, n, object, name, v);
                }
            }
            "object_creation_expression" => {
                if on.any(NEW_THREADS) {
                    concurrency::new(&cx, n, v);
                }
                if on.any(SECURITY) {
                    security::new(&cx, n, v);
                }
                if on.any(BOOLEANS) {
                    calls::arguments_of(&cx, n);
                }
                if on.any(NEW_OBJECTS) {
                    calls::new(&cx, n, v);
                }
            }
            "interface_declaration"
            | "trait_declaration"
            | "enum_declaration"
            | "record_declaration" => design::types(&cx, n, v),
            "class_declaration" => {
                design::types(&cx, n, v);
                junit::class(&cx, n, v);
                if on.any(EXCEPTIONS) {
                    exceptions::class(&cx, n, v);
                }
                if on.any(SERIAL_CLASS) {
                    serialization::class(&cx, n, v);
                }
            }
            "catch_clause" => {
                if on.any(EXCEPTIONS) {
                    exceptions::catch(&cx, n, v);
                }
                if on.any(LOGGING) {
                    logging::catch(&cx, n, v);
                }
            }
            "throw_statement" if on.any(EXCEPTIONS) => exceptions::throw(&cx, n, v),
            "field_declaration" => {
                concurrency::field(&cx, n, v);
                if on.any(SECURITY) {
                    security::field(&cx, n, v);
                }
                serialization::field(&cx, n, v);
                if on.any(LOGGING) {
                    logging::field(&cx, n, v);
                }
                if on.any(DECLARATIONS) {
                    calls::declaration(&cx, n, v);
                }
            }
            "method_declaration" | "constructor_declaration" => {
                if on.any(LOCKED_METHODS) {
                    concurrency::method(&cx, n, v);
                }
                if on.any(SECURITY) {
                    security::method(&cx, n, v);
                }
                serialization::method(&cx, n, v);
                let name = name_of(src, n);
                if name == "compareTo" {
                    design::compare_to(&cx, n, &mut classes);
                } else if concurrency::guarded_property(&cx, name, n)
                    && let Some(class) = cx.classes().next()
                    && class.kind() == "class_declaration"
                    && cx.first(class, "InconsistentPropertyLocking")
                {
                    concurrency::properties(&cx, class, &mut classes);
                }
                if on.any(METHOD_SHAPE) {
                    design::method(&cx, n, v);
                }
                if on.any(PARAMETERS) {
                    design::parameters(&cx, n, &mut parameters);
                }
            }
            "synchronized_statement" => concurrency::synchronized(&cx, n, v),
            "while_statement" | "for_statement" if on.any(BUSY_WAIT) => {
                concurrency::busy_wait(&cx, n, v)
            }
            "if_statement" => {
                concurrency::waits(&cx, n);
                concurrency::double_checked(&cx, n, v);
            }
            "import_declaration" if on.any(IMPORTS) => calls::import(&cx, n, v),
            "local_variable_declaration" => calls::declaration(&cx, n, v),
            "assignment_expression" if operator(n) == "=" => {
                if on.any(SECURITY) {
                    security::assignment(&cx, n, v);
                }
                if on.any(STATIC_ASSIGNMENT) {
                    design::assignment(&cx, n, v);
                }
                calls::assignment(&cx, n, v);
            }
            "binary_expression" => calls::binary(&cx, n, v),
            "unary_expression" => calls::unary(&cx, n, v),
            "array_creation_expression" => calls::array(&cx, n, v),
            "map_entry" | "named_argument" => calls::entry(n, v),
            "number_literal" => calls::number(&cx, n, v),
            "string_literal" => {
                calls::string(&cx, n, v);
                if on.any(WEEK_YEAR) {
                    calls::week_year(&cx, n, v);
                }
            }
            "return_statement" if on.any(RETURNS) => {
                if let Some((f, at)) = open.last_mut() {
                    let at = *at.get_or_insert_with(|| {
                        functions.push((*f, Vec::new()));
                        functions.len() - 1
                    });
                    functions[at].1.push(n);
                }
            }
            _ => {}
        }
        if on.any(DISCARDED)
            && matches!(
                kind,
                "if_statement" | "while_statement" | "do_while_statement" | "for_statement"
            )
        {
            calls::bodies(&cx, n);
        }
        if opens_scope(kind) {
            around.push(Scope::new(src, n, &around));
            if returns(kind) {
                open.push((n, None));
            }
        }
    }
    let cx = Cx {
        src,
        on,
        options,
        around: &[],
        nodes,
        at: 0,
        path,
        file: &file,
        tree,
    };
    v.splice(start..start, classes);
    for (f, returned) in &functions {
        design::returns(&cx, *f, returned, v);
    }
    if on.any(STYLE) {
        style::file(&cx, v);
    }
    if on.any(SCRIPT_BINDINGS) {
        concurrency::bindings(&cx, v);
    }
    if on.any(CLASSES) {
        classes::file(&cx, v);
    }
    if grails {
        grails::servlet_context(&cx, leaves, v);
    }
    if on.any(OBSOLETE) {
        calls::obsolete(&cx, leaves, v);
    }
    if on.any(PARAMETERS) {
        design::unused_parameters(src, &parameters, leaves, v);
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::lint::options;

    /// The lines `rule` reports in `src`.
    pub fn lines(src: &str, rule: &str) -> Vec<usize> {
        lines_in("", src, rule)
    }

    /// The lines `rule` reports in `src` as the file `name`.
    pub fn lines_in(name: &str, src: &str, rule: &str) -> Vec<usize> {
        crate::lint::lint_file(Path::new(name), src)
            .expect("parses")
            .into_iter()
            .filter(|v| v.rule == rule)
            .map(|v| v.line)
            .collect()
    }

    /// What the walk of these rules alone finds in `src`, for measuring it: some of the
    /// other rules are slow on code nested hundreds deep.
    pub fn walk(src: &str) -> Vec<Violation> {
        crate::work::count();
        let mut p = tree_sitter::Parser::new();
        p.set_language(&crate::GROOVY.into()).unwrap();
        let tree = p.parse(src, None).unwrap();
        assert!(!tree.root_node().has_error(), "parses");
        let mut nodes = Vec::new();
        crate::preorder(tree.root_node(), |n| {
            if KINDS.contains(&n.kind()) || MORE_KINDS.contains(&n.kind()) {
                nodes.push(n);
            }
            true
        });
        let mut v = Vec::new();
        check(
            Path::new("A.groovy"),
            src,
            On::ALL,
            &options::Options::default(),
            &nodes,
            &crate::lint::ast::lazy(src, tree.root_node()),
            &[],
            &mut v,
        );
        v
    }

    /// What the rules that aren't in `PARTS` report in `src`.
    pub fn unthemed(src: &str) -> Vec<Violation> {
        let mut vs = crate::lint::lint(src).expect("parses");
        vs.retain(|v| !themed(v.rule));
        vs
    }

    #[test]
    fn each_rule_has_a_bit_of_its_own() {
        let rules: Vec<&Rule> = PARTS.iter().copied().flatten().collect();
        for r in &rules {
            let one = On::new(|x| x.name == r.name);
            let bits: u32 = one.0.iter().map(|w| w.count_ones()).sum();
            assert_eq!(bits, 1, "{}", r.name);
            assert!(On::ALL.any(one) && !On::NONE.any(one), "{}", r.name);
            let others = On::new(|x| x.name != r.name);
            assert!(!others.any(one), "{}", r.name);
        }
    }

    #[test]
    fn a_rule_on_alone_reports_what_it_does_among_all() {
        // what is left out for the rules that are off must be what no rule that is on needs
        let sources: Vec<&str> = crate::lint::RULES
            .iter()
            .flat_map(|r| [r.bad, r.good])
            .collect();
        let run = |src: &str, on: On, rule: &str| -> Vec<Violation> {
            let with = if rule.is_empty() {
                Options::default()
            } else {
                options::with_example(rule)
            };
            let mut cx = crate::lint::Context::new(|_| None).with_options(&with);
            cx.themes = on;
            let path = crate::lint::example_path(rule, "Example.groovy");
            crate::lint::lint_with(Path::new(path), src, &cx).unwrap_or_default()
        };
        let of = |vs: &[Violation], rule: &str| -> Vec<(usize, usize, String)> {
            let vs = vs.iter().filter(|v| v.rule == rule);
            vs.map(|v| (v.line, v.col, v.message.clone())).collect()
        };
        let among_all: Vec<_> = sources.iter().map(|src| run(src, On::ALL, "")).collect();
        for rule in PARTS.iter().copied().flatten() {
            let alone = On::new(|r| r.name == rule.name);
            // the code that it reports, and its own example, which may need an option
            for (src, all) in sources.iter().zip(&among_all) {
                let own = *src == rule.bad;
                let all = if own {
                    of(&run(src, On::ALL, rule.name), rule.name)
                } else {
                    of(all, rule.name)
                };
                if own || !all.is_empty() {
                    let with = if own { rule.name } else { "" };
                    assert_eq!(
                        of(&run(src, alone, with), rule.name),
                        all,
                        "{} in {src}",
                        rule.name
                    );
                }
            }
        }
    }

    #[test]
    fn themed_rules_are_linear_in_file_size() {
        // each scope reads the stack around it, and each class its members
        let run = |n: usize| {
            let m = "  static DateFormat f = null\n  synchronized void m() { if (x == null) { synchronized (a) { while (b) { sleep 1 } } } }\n  int getA() { try { g(this) } catch (Exception e) { return null } }\n";
            let src = format!("class A {{\n{}}}\n", m.repeat(n));
            std::hint::black_box(crate::lint::lint(&src).expect("parses"));
        };
        crate::scaling::assert_scales_up_to("members of a class", run, 250, 16_000, 4, 8);
    }

    #[test]
    fn themed_rules_are_linear_in_one_expression_or_block() {
        // these rules alone: others climb from each operand of a chain
        let lint = |src: &str| {
            let tree = crate::parse(src);
            let (mut nodes, mut leaves) = (Vec::new(), Vec::new());
            crate::preorder(tree.root_node(), |n| {
                if KINDS.contains(&n.kind()) || MORE_KINDS.contains(&n.kind()) {
                    nodes.push(n);
                }
                if crate::lint::unused::LEAVES.contains(&n.kind()) {
                    leaves.push(n);
                }
                true
            });
            let mut v = Vec::new();
            check(
                Path::new("A.groovy"),
                src,
                On::ALL,
                &options::NONE,
                &nodes,
                &crate::lint::ast::lazy(src, tree.root_node()),
                &leaves,
                &mut v,
            );
            std::hint::black_box(v);
        };
        // each `||` of a chain is a node inside the one before, up to `lint::MAX_DEPTH`
        let chain = |n: usize| lint(&format!("x = a{}\n", " || 1".repeat(n)));
        crate::scaling::assert_scales_up_to("a chain of ||", chain, 250, 4_800, 4, 8);
        // the same as a statement, which is a row of a Spock table
        let row = |n: usize| lint(&format!("a{}\nb\n", " || 1".repeat(n)));
        crate::scaling::assert_scales_up_to("a row of ||", row, 250, 4_800, 4, 8);
        let closures = |n: usize| {
            let (open, close) = (
                "a { synchronized (b) { c = d(this)\n".repeat(n),
                "} }".repeat(n),
            );
            lint(&format!("class A {{\nA() {{\n{open}{close}\n}}\n}}\n"));
        };
        crate::scaling::assert_scales_up_to("closures in closures", closures, 50, 800, 4, 8);
        let arrays = |n: usize| lint(&format!("def f() {{\n{}}}\n", "  new int[1]\n".repeat(n)));
        crate::scaling::assert_scales_up_to("arrays in a block", arrays, 250, 16_000, 4, 8);
        let signs = |n: usize| lint(&format!("f({}1)\n", "- -1, ".repeat(n)));
        crate::scaling::assert_scales_up_to("signs in a call", signs, 250, 16_000, 4, 8);
        let loggers = |n: usize| {
            let f = "  private static final Logger a = LoggerFactory.getLogger(A)\n";
            lint(&format!("class A {{\n{}}}\n", f.repeat(n)));
        };
        crate::scaling::assert_scales_up_to("loggers in a class", loggers, 250, 16_000, 4, 8);
        for one in [
            "  a = 1\n",
            "  return a = 1\n",
            "  it.b = 1\n",
            "  return it.b = 1\n",
        ] {
            let filter = |n: usize| lint(&format!("xs.find {{\n{}}}\n", one.repeat(n)));
            crate::scaling::assert_scales_up_to(one, filter, 250, 16_000, 4, 8);
        }
        let parameters = |n: usize| {
            let names: Vec<String> = (0..n).map(|i| format!("a{i}")).collect();
            let sets: String = names
                .iter()
                .map(|a| format!("  return {a}.b = 1\n"))
                .collect();
            lint(&format!("xs.find {{ {} ->\n{sets}}}\n", names.join(", ")));
        };
        crate::scaling::assert_scales_up_to("parameters", parameters, 250, 8_000, 4, 8);
    }

    #[test]
    fn what_a_declaration_says_is_read_once() {
        // the annotations and modifiers of a class are its children: with as many annotations
        // as members, no rule can look through them for each member
        for (class, member) in [
            ("class A {", "void a() { }"),
            ("enum A { X;", "void a() { }"),
            ("class A {", "int compareTo(o) { 1 }"),
            ("class A {", "public a() { 1 }"),
            ("class A extends B {", "def serialVersionUID = 1"),
            (
                "class A implements Serializable {",
                "private void readObject(ObjectInputStream a) { synchronized (b) { } }",
            ),
        ] {
            let run = |n: usize| {
                let (marks, members) = ("@B\n".repeat(n), format!("{member}\n").repeat(n));
                std::hint::black_box(walk(&format!("{marks}{class}\n{members}}}\n")));
            };
            crate::scaling::assert_scales_up_to(member, run, 125, 2_000, 4, 8);
        }
        // nor for each statement of a method
        for statement in ["a = 1", "if (b) { wait() }"] {
            let run = |n: usize| {
                let (marks, all) = ("@B\n".repeat(n), format!("{statement}\n").repeat(n));
                let src = format!("class A {{\n{marks}def m() {{\n{all}}}\n}}\n");
                std::hint::black_box(walk(&src));
            };
            crate::scaling::assert_scales_up_to(statement, run, 125, 2_000, 4, 8);
        }
    }

    #[test]
    fn the_parents_and_methods_of_a_class_are_read_once() {
        // SerialPersistentFields, in a class with many interfaces
        let run = |n: usize| {
            let parents: Vec<String> = (0..n).map(|i| format!("I{i}")).collect();
            let fields = "def serialPersistentFields = 1\n".repeat(n);
            let src = format!("class A implements {} {{\n{fields}}}\n", parents.join(", "));
            std::hint::black_box(walk(&src));
        };
        crate::scaling::assert_scales_up_to("interfaces", run, 125, 2_000, 4, 8);
        // UnnecessarySetter, which leaves the static methods of the class alone
        let run = |n: usize| {
            let methods = "static setA(b) { }\n".repeat(n);
            let calls = "setB(1)\n".repeat(n);
            let src =
                format!("class A {{\n{methods}def setB(b) {{ }}\ndef m() {{\n{calls}}}\n}}\n");
            std::hint::black_box(walk(&src));
        };
        crate::scaling::assert_scales_up_to("static methods", run, 125, 2_000, 4, 8);
    }

    #[test]
    fn one_declaration_of_many_names_is_read_once() {
        let names = |n: usize| -> Vec<String> { (0..n).map(|i| format!("a{i}")).collect() };
        // StaticFieldsBeforeInstanceFields and the other rules of `style`
        let fields = |n: usize| {
            let src = format!("class A {{\nstatic def {}\n}}\n", names(n).join(", "));
            std::hint::black_box(walk(&src));
        };
        crate::scaling::assert_scales_up_to("static fields", fields, 125, 2_000, 4, 8);
        // SerialVersionUID
        let versions = |n: usize| {
            let all = vec!["serialVersionUID"; n].join(", ");
            std::hint::black_box(walk(&format!("class A extends B {{\ndef {all}\n}}\n")));
        };
        crate::scaling::assert_scales_up_to("versions", versions, 125, 2_000, 4, 8);
        // LoggingSwallowsStacktrace
        let logs = |n: usize| {
            let (all, calls) = (names(n), names(n).join(".error(e)\n"));
            let src = format!(
                "class A {{\ndef {}\ndef m() {{\ntry {{ }} catch (e) {{\n{calls}\n}}\n}}\n}}\n",
                all.join(", ")
            );
            std::hint::black_box(walk(&src));
        };
        crate::scaling::assert_scales_up_to("logs", logs, 125, 2_000, 4, 8);
    }

    #[test]
    fn looking_up_a_name_is_linear() {
        let lint = |src: String| {
            std::hint::black_box(crate::lint::lint(&src).expect("parses"));
        };
        let lock = "if (a == null) { synchronized (a) { if (a == null) { a = f() } } }\n";
        // in one method, in a method each, and in a script
        let one = |n: usize| {
            lint(format!(
                "class A {{\n  def a\n  def f() {{\n{}}}\n}}\n",
                lock.repeat(n)
            ))
        };
        crate::scaling::assert_scales_up_to("locks in a method", one, 250, 8_000, 4, 8);
        let each = |n: usize| {
            let methods = format!("  def f() {{ {lock} }}\n").repeat(n);
            lint(format!("class A {{\n  def a\n{methods}}}\n"))
        };
        crate::scaling::assert_scales_up_to("methods with a lock", each, 250, 8_000, 4, 8);
        let script = |n: usize| lint(format!("@Field def a\n{}", lock.repeat(n)));
        crate::scaling::assert_scales_up_to("locks in a script", script, 250, 8_000, 4, 8);
        // fields of one declaration
        let fields = |n: usize| {
            let names: Vec<String> = (0..n).map(|i| format!("a{i}")).collect();
            let locks: String = names
                .iter()
                .map(|a| format!("synchronized ({a}) {{ }}\n"))
                .collect();
            lint(format!(
                "class A {{\n  def {}\n  def f() {{\n{locks}}}\n}}\n",
                names.join(", ")
            ))
        };
        crate::scaling::assert_scales_up_to("fields", fields, 250, 8_000, 4, 8);
        // tests that nothing calls
        let tests = |n: usize| {
            let methods: String = (0..n)
                .map(|i| format!("  void testA{i}() {{ f{i}() }}\n"))
                .collect();
            lint(format!(
                "import org.junit.Test\nclass ATest {{\n{methods}}}\n"
            ))
        };
        crate::scaling::assert_scales_up_to("lost tests", tests, 250, 8_000, 4, 8);
        // classes in classes, none of which has the field
        let nested = |n: usize| {
            let (open, close) = ("class A {\n".repeat(n), "}\n".repeat(n));
            lint(format!("{open}def f = {{ {lock} }}\n{close}"))
        };
        crate::scaling::assert_scales_up_to("classes in classes", nested, 50, 800, 4, 8);
    }
}
