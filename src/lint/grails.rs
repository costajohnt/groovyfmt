//! The rules on Grails: domain classes, controllers and services.
//!
//! Which a file is, Grails tells by its directory, `grails-app/domain` and the like, and so
//! do these rules, unless the option `applyToFilesMatching` names other files.

use super::ast::{annotations, has_modifier, params, plain_quoted, unparen};
use super::options::{Opt, Preset, RuleOptions, whole_path};
use super::themes::{Cx, arguments, called, is_type, members, name_of, named_types, type_name};
use super::{Rule, Violation, at, quoted};
use crate::text;
use std::borrow::Cow;
use std::cell::OnceCell;
use std::collections::HashSet;
use tree_sitter::Node;

pub(super) const RULES: &[Rule] = &[
    // Grails (src/lint/grails.rs)
    Rule {
        name: GORM,
        default: false,
        description: "a call of a GORM method such as `save()` or `list()` on a class of the file that implements `GormEntity`, or on one of its objects",
        why: "A GORM Data Service keeps queries and transactions in one place, and can be replaced in a test.",
        bad: "import org.grails.datastore.gorm.GormEntity\n\nclass Book implements GormEntity<Book> {\n    static Book add(String title) {\n        new Book(title: title).save()\n    }\n}",
        good: "@Service(Book)\ninterface BookService {\n    Book save(String title)\n}",
        fixable: false,
    },
    Rule {
        name: EQUALS,
        default: false,
        description: "a domain class without `equals(Object)`, `@EqualsAndHashCode` or `@Canonical`",
        why: "Hibernate can load one row as two objects, which are only equal if the class says so.",
        bad: "class Book {\n    String isbn\n}",
        good: "@EqualsAndHashCode(includes = 'isbn')\nclass Book {\n    String isbn\n}",
        fixable: false,
    },
    Rule {
        name: TO_STRING,
        default: false,
        description: "a domain class without `toString()`, `@ToString` or `@Canonical`",
        why: "Logs and scaffolded pages show an object as its `toString()`, which is `Book : 1` without one.",
        bad: "class Book {\n    String title\n}",
        good: "class Book {\n    String title\n\n    String toString() {\n        title\n    }\n}",
        fixable: false,
    },
    Rule {
        name: KEYWORD,
        default: false,
        description: "a domain class, or a field of one that gets a column, named as a reserved word of SQL; a class only where the file has no `package`",
        why: "The table or column gets the name, and the database refuses it, or needs it quoted.",
        bad: "class Book {\n    Integer order\n}",
        good: "class Book {\n    Integer rank\n}",
        fixable: false,
    },
    Rule {
        name: SIZE,
        default: false,
        description: "a String property of a domain class without `maxSize` or `size` in `constraints` and without `type` in `mapping`",
        why: "The column gets the default of the database, often 255 characters, and a longer text fails only when it is saved.",
        bad: "class Book {\n    String title\n    static constraints = {\n        title nullable: true\n    }\n}",
        good: "class Book {\n    String title\n    static constraints = {\n        title nullable: true, maxSize: 200\n    }\n}",
        fixable: false,
    },
    Rule {
        name: SERVICE_IN_DOMAIN,
        default: false,
        description: "a field of a domain class whose name ends in `Service`",
        why: "A domain object with a service in it is hard to test, and each object that is loaded has to get it.",
        bad: "class Book {\n    def priceService\n    def price() {\n        priceService.of(this)\n    }\n}",
        good: "class Book {\n    BigDecimal cost\n}",
        fixable: false,
    },
    Rule {
        name: CONSTRAINT,
        default: false,
        description: "a second entry for the same property in the `constraints` of a domain class",
        why: "One of the two is easily missed when the other changes.",
        bad: "class Book {\n    static constraints = {\n        title nullable: true\n        title maxSize: 200\n    }\n}",
        good: "class Book {\n    static constraints = {\n        title nullable: true, maxSize: 200\n    }\n}",
        fixable: false,
    },
    Rule {
        name: MAPPING,
        default: false,
        description: "a second entry of the same name in the `mapping` of a domain class, its `columns` included",
        why: "One of the two is easily missed when the other changes.",
        bad: "class Book {\n    static mapping = {\n        title column: 'name'\n        title type: 'text'\n    }\n}",
        good: "class Book {\n    static mapping = {\n        title column: 'name', type: 'text'\n    }\n}",
        fixable: false,
    },
    Rule {
        name: PUBLIC,
        default: false,
        description: "a public method of a controller, but for a static one",
        why: "Grails makes an action of it, which a URL reaches. From Grails 2 on that is how actions are written, so the rule is for projects whose actions are closures.",
        bad: "class BookController {\n    def priceOf(book) {\n        book.price\n    }\n}",
        good: "class BookController {\n    private priceOf(book) {\n        book.price\n    }\n}",
        fixable: false,
    },
    Rule {
        name: CONTEXT,
        default: false,
        description: "`servletContext` in a controller or tag library, unless only asked for a file or path of the application",
        why: "What is kept there is in the memory of one server, so a second server doesn't have it.",
        bad: "class BookController {\n    def index() {\n        servletContext.books = Book.list()\n    }\n}",
        good: "class BookController {\n    def bookCache\n    def index() {\n        bookCache.books()\n    }\n}",
        fixable: false,
    },
    Rule {
        name: STATELESS,
        default: false,
        description: "a field of a service that isn't final; not a property declared with `def`, nor what the options leave out",
        why: "All requests share one object of the service, so what one puts in the field another reads.",
        bad: "class BookService {\n    int sold\n}",
        good: "class BookService {\n    static final int LIMIT = 10\n    def bookCache\n}",
        fixable: false,
    },
];

const GORM: &str = "GrailsDomainGormMethods";
const EQUALS: &str = "GrailsDomainHasEquals";
const TO_STRING: &str = "GrailsDomainHasToString";
const KEYWORD: &str = "GrailsDomainReservedSqlKeywordName";
const SIZE: &str = "GrailsDomainStringPropertyMaxSize";
const SERVICE_IN_DOMAIN: &str = "GrailsDomainWithServiceReference";
const CONSTRAINT: &str = "GrailsDuplicateConstraint";
const MAPPING: &str = "GrailsDuplicateMapping";
const PUBLIC: &str = "GrailsPublicControllerMethod";
const CONTEXT: &str = "GrailsServletContextReference";
const STATELESS: &str = "GrailsStatelessService";

const GORM_METHODS: &str = "gormStaticMethodsNames";
const MORE_WORDS: &str = "additionalReservedSqlKeywords";
const MORE_TYPES: &str = "additionalHibernateBasicTypes";

pub(super) const OPTIONS: &[RuleOptions] = &[
    RuleOptions {
        rule: GORM,
        options: &[Opt {
            name: GORM_METHODS,
            default: Preset::Names(
                "attach,count,create,createCriteria,createQueryMapForExample,delete,deleteAll,discard,eachTenant,execute,executeQuery,executeUpdate,exists,finalize,find,findAll,findAllWhere,findOrCreateWhere,findOrSaveWhere,findWhere,first,get,getAll,ident,insert,instanceOf,isAttached,last,list,load,lock,merge,mutex,proxy,read,refresh,save,saveAll,unsupported,where,whereAny,whereLazy,withCriteria,withDatastoreSession,withNewSession,withNewTransaction,withSession,withStatelessSession,withTenant,withTransaction",
            ),
            about: "methods to report besides those that `GormEntity` declares",
        }],
    },
    RuleOptions {
        rule: KEYWORD,
        options: &[
            Opt {
                name: MORE_TYPES,
                default: Preset::List(""),
                about: "more types whose fields get a column of their own, separated by commas",
            },
            Opt {
                name: MORE_WORDS,
                default: Preset::List(""),
                about: "more words to report, separated by commas",
            },
        ],
    },
    RuleOptions {
        rule: PUBLIC,
        options: &[Opt {
            name: "ignoreMethodNames",
            default: Preset::Names(""),
            about: "methods to leave alone",
        }],
    },
    RuleOptions {
        rule: STATELESS,
        options: &[
            Opt {
                name: "ignoreFieldNames",
                default: Preset::Names(
                    "dataSource,scope,sessionFactory,transactional,*Service,grailsApplication,messageSource,lazyInit",
                ),
                about: "fields to leave alone",
            },
            Opt {
                name: "addToIgnoreFieldNames",
                default: Preset::Names(""),
                about: "more fields to leave alone",
            },
            Opt {
                name: "ignoreFieldTypes",
                default: Preset::Names(""),
                about: "types of fields to leave alone",
            },
        ],
    },
];

/// The trait that GORM adds to each domain class.
const ENTITY_PACKAGE: &str = "org.grails.datastore.gorm";
const ENTITY: &str = "GormEntity";
/// What it declares besides the methods in the default of the option.
const ENTITY_METHODS: &[&str] = &[
    "addTo",
    "getAssociationId",
    "getCount",
    "getDirtyPropertyNames",
    "getGormDynamicFinders",
    "getGormPersistentEntity",
    "getPersistentValue",
    "isDirty",
    "propertyMissing",
    "removeFrom",
    "staticMethodMissing",
    "staticPropertyMissing",
];

/// The reserved words of the SQL standards.
const SQL: &str = "\
ABSOLUTE ACTION ADD AFTER ALL ALLOCATE ALTER AND ANY ARE ARRAY AS ASC ASENSITIVE ASSERTION \
ASYMMETRIC AT ATOMIC AUTHORIZATION AVG BEFORE BEGIN BETWEEN BIGINT BINARY BIT BIT_LENGTH \
BLOB BOOLEAN BOTH BREADTH BY CALL CALLED CASCADE CASCADED CASE CAST CATALOG CHAR CHARACTER \
CHARACTER_LENGTH CHAR_LENGTH CHECK CLOB CLOSE COALESCE COLLATE COLLATION COLUMN COMMIT \
CONDITION CONNECT CONNECTION CONSTRAINT CONSTRAINTS CONSTRUCTOR CONTAINS CONTINUE CONVERT \
CORRESPONDING COUNT CREATE CROSS CUBE CURRENT CURRENT_DATE CURRENT_DEFAULT_TRANSFORM_GROUP \
CURRENT_PATH CURRENT_ROLE CURRENT_TIME CURRENT_TIMESTAMP CURRENT_TRANSFORM_GROUP_FOR_TYPE \
CURRENT_USER CURSOR CYCLE DATA DATE DAY DEALLOCATE DEC DECIMAL DECLARE DEFAULT DEFERRABLE \
DEFERRED DELETE DEPTH DEREF DESC DESCRIBE DESCRIPTOR DETERMINISTIC DIAGNOSTICS DISCONNECT \
DISTINCT DO DOMAIN DOUBLE DROP DYNAMIC EACH ELEMENT ELSE ELSEIF END EQUALS ESCAPE EXCEPT \
EXCEPTION EXEC EXECUTE EXISTS EXIT EXTERNAL EXTRACT FALSE FETCH FILTER FIRST FLOAT FOR \
FOREIGN FOUND FREE FROM FULL FUNCTION GENERAL GET GLOBAL GO GOTO GRANT GROUP GROUPING \
HANDLER HAVING HOLD HOUR IDENTITY IF IMMEDIATE IN INDICATOR INITIALLY INNER INOUT INPUT \
INSENSITIVE INSERT INT INTEGER INTERSECT INTERVAL INTO IS ISOLATION ITERATE JOIN KEY \
LANGUAGE LARGE LAST LATERAL LEADING LEAVE LEFT LEVEL LIKE LOCAL LOCALTIME LOCALTIMESTAMP \
LOCATOR LOOP LOWER MAP MATCH MAX MEMBER MERGE METHOD MIN MINUTE MODIFIES MODULE MONTH \
MULTISET NAMES NATIONAL NATURAL NCHAR NCLOB NEW NEXT NO NONE NOT NULL NULLIF NUMERIC OBJECT \
OCTET_LENGTH OF OLD ON ONLY OPEN OPTION OR ORDER ORDINALITY OUT OUTER OUTPUT OVER OVERLAPS \
PAD PARAMETER PARTIAL PARTITION PATH POSITION PRECISION PREPARE PRESERVE PRIMARY PRIOR \
PRIVILEGES PROCEDURE PUBLIC RANGE READ READS REAL RECURSIVE REF REFERENCES REFERENCING \
RELATIVE RELEASE REPEAT RESIGNAL RESTRICT RESULT RETURN RETURNS REVOKE RIGHT ROLE ROLLBACK \
ROLLUP ROUTINE ROW ROWS SAVEPOINT SCHEMA SCOPE SCROLL SEARCH SECOND SECTION SELECT SENSITIVE \
SESSION SESSION_USER SET SETS SIGNAL SIMILAR SIZE SMALLINT SOME SPACE SPECIFIC SPECIFICTYPE \
SQL SQLCODE SQLERROR SQLEXCEPTION SQLSTATE SQLWARNING START STATE STATIC SUBMULTISET \
SUBSTRING SUM SYMMETRIC SYSTEM SYSTEM_USER TABLE TABLESAMPLE TEMPORARY THEN TIME TIMESTAMP \
TIMEZONE_HOUR TIMEZONE_MINUTE TO TRAILING TRANSACTION TRANSLATE TRANSLATION TREAT TRIGGER \
TRIM TRUE UNDER UNDO UNION UNIQUE UNKNOWN UNNEST UNTIL UPDATE UPPER USAGE USER USING VALUE \
VALUES VARCHAR VARYING VIEW WHEN WHENEVER WHERE WHILE WINDOW WITH WITHIN WITHOUT WORK WRITE \
YEAR ZONE";

/// The types whose fields Hibernate gives a column of their own.
const BASIC_TYPES: &str = "BigDecimal BigInteger Blob Boolean Byte Byte[] Calendar Character \
Character[] Class Clob Currency Date Double Float Integer Locale Long Serializable Short String \
Time TimeZone Timestamp URL UUID boolean byte byte[] char[] double float int long short";

/// What the rules here know about the file.
#[derive(Default)]
pub(super) struct Facts<'t> {
    /// Its whole path.
    path: OnceCell<String>,
    has_package: OnceCell<bool>,
    /// `SQL` and `BASIC_TYPES`, with what the options add.
    words: OnceCell<HashSet<String>>,
    types: OnceCell<HashSet<String>>,
    /// The classes that implement `GormEntity`.
    entities: OnceCell<HashSet<&'t str>>,
}

/// Whether `rule`, which is for the files in one of `dirs`, looks at this one.
fn is_for(cx: &Cx, rule: &'static str, dirs: &[&str]) -> bool {
    let path = cx.grails().path.get_or_init(|| {
        let path = whole_path(cx.path());
        path.unwrap_or_default()
    });
    // what the option says is asked for each report
    !cx.on.is_off(rule)
        && (cx.options.is_set(rule, "applyToFilesMatching")
            || dirs
                .iter()
                .any(|dir| path.contains(&format!("grails-app/{dir}/"))))
}

/// Whether `rule`, which is for the classes whose names end in `end`, looks at this one.
fn is_named(cx: &Cx, rule: &'static str, class: Node, end: &str) -> bool {
    cx.options.is_set(rule, "applyToClassNames") || name_of(cx.src, class).ends_with(end)
}

/// Every rule here, on one node.
pub(super) fn node<'t>(cx: &Cx<'t, '_>, kind: &str, n: Node<'t>, v: &mut Vec<Violation>) {
    match kind {
        "method_invocation" | "command_chain" => gorm_call(cx, n, v),
        k if is_type(k) => class(cx, k, n, v),
        _ => {}
    }
}

fn class<'t>(cx: &Cx<'t, '_>, kind: &str, n: Node<'t>, v: &mut Vec<Violation>) {
    let all = members(n);
    let of_name = n.child_by_field_name("name").unwrap_or(n);
    let name = quoted(name_of(cx.src, n));
    let nested = cx.classes().next().is_some();
    let is_enum = kind == "enum_declaration";
    let domain = |rule| is_for(cx, rule, &["domain"]);

    // an enum can't have an `equals` of its own, a record has both, and an interface has
    // no code
    let without = |method: &str, count: usize, marks: &[&str]| {
        !matches!(kind, "interface_declaration" | "record_declaration")
            && !annotations(cx.src, n).iter().any(|a| marks.contains(a))
            && !all.iter().any(|m| {
                m.kind() == "method_declaration"
                    && name_of(cx.src, *m) == method
                    && params(*m).len() == count
            })
    };
    if domain(EQUALS) && !is_enum && without("equals", 1, &["EqualsAndHashCode", "Canonical"]) {
        let message = format!("The domain class {name} has no equals(Object)");
        v.push(at(of_name, EQUALS, message));
    }
    if domain(TO_STRING)
        && !(is_enum && nested)
        && without("toString", 0, &["ToString", "Canonical"])
    {
        let message = format!("The domain class {name} has no toString()");
        v.push(at(of_name, TO_STRING, message));
    }
    if domain(KEYWORD) {
        keywords(cx, n, &all, nested, v);
    }
    if domain(SIZE) && kind != "interface_declaration" {
        sizes(cx, &all, v);
    }
    if domain(SERVICE_IN_DOMAIN) {
        for f in fields(cx.src, &all, |_| true) {
            if f.name.ends_with("Service") {
                let message = format!(
                    "The domain class {name} has a service in it, {}",
                    quoted(f.name)
                );
                v.push(at(f.place, SERVICE_IN_DOMAIN, message));
            }
        }
    }
    for (rule, closure) in [(CONSTRAINT, "constraints"), (MAPPING, "mapping")] {
        if domain(rule) {
            let mut seen = HashSet::new();
            for f in fields(cx.src, &all, |_| true).filter(|f| f.name == closure) {
                if let Some(value) = f.value {
                    duplicates(cx, rule, value, &name, &mut seen, v);
                }
            }
        }
    }
    if is_for(cx, PUBLIC, &["controllers"]) && is_named(cx, PUBLIC, n, "Controller") {
        for m in all.iter().filter(|m| is_action(cx, n, **m)) {
            let name = name_of(cx.src, *m);
            if !cx.options.names(PUBLIC, "ignoreMethodNames", name) {
                v.push(at(
                    m.child_by_field_name("name").unwrap_or(*m),
                    PUBLIC,
                    format!("The controller's method {} is public", quoted(name)),
                ));
            }
        }
    }
    // the fields of an interface are constants
    if is_for(cx, STATELESS, &["services"])
        && is_named(cx, STATELESS, n, "Service")
        && kind != "interface_declaration"
    {
        let looked_at: Vec<Node> = all
            .iter()
            .copied()
            .filter(|f| has_type(cx.src, *f) || has_modifier(*f, "static") || !is_property(*f))
            .collect();
        let ignored = |name: &str| cx.options.names(STATELESS, "addToIgnoreFieldNames", name);
        super::avoided::state(
            cx,
            STATELESS,
            n,
            &looked_at,
            ignored,
            |name| format!("Requests share the service's field {name}, which isn't final"),
            v,
        );
    }
}

/// A name that a field declaration has, `b` in `int a, b = 1`.
struct Field<'t> {
    name: &'t str,
    place: Node<'t>,
    value: Option<Node<'t>>,
}

/// The fields among `members` whose declaration is `wanted`, which is asked once for each
/// declaration, however many names it has.
fn fields<'t>(
    src: &'t str,
    members: &[Node<'t>],
    wanted: impl Fn(Node<'t>) -> bool,
) -> impl Iterator<Item = Field<'t>> {
    let of = move |n: Node<'t>| {
        let place = n.child_by_field_name("name")?;
        Some(Field {
            name: text(place, src),
            place,
            value: n.child_by_field_name("value"),
        })
    };
    members
        .iter()
        .filter(move |m| m.kind() == "field_declaration" && wanted(**m))
        .flat_map(move |f| {
            if let Some(only) = of(*f) {
                return vec![only];
            }
            let mut c = f.walk();
            f.named_children(&mut c)
                .filter(|d| d.kind() == "variable_declarator")
                .filter_map(of)
                .collect()
        })
}

fn has_type(src: &str, field: Node) -> bool {
    field
        .child_by_field_name("type")
        .is_some_and(|t| text(t, src) != "def")
}

/// Whether a field has no `private` or the like, so that Groovy makes a property of it.
fn is_property(field: Node) -> bool {
    !["private", "protected", "public"]
        .iter()
        .any(|m| has_modifier(field, m))
}

fn keywords(cx: &Cx, n: Node, all: &[Node], nested: bool, v: &mut Vec<Violation>) {
    let list = |given: &str, option| {
        let more = cx.options.text(KEYWORD, option).unwrap_or_default();
        let more = more.split(',').map(str::trim).filter(|w| !w.is_empty());
        let given = given.split_whitespace();
        given
            .chain(more)
            .map(str::to_string)
            .collect::<HashSet<_>>()
    };
    let words = cx.grails().words.get_or_init(|| {
        let words = list(SQL, MORE_WORDS);
        words.iter().map(|w| w.to_uppercase()).collect()
    });
    let types = cx
        .grails()
        .types
        .get_or_init(|| list(BASIC_TYPES, MORE_TYPES));
    let is_word = |name: &str| words.contains(&name.to_uppercase());
    let mut report = |place: Node, name: &str, what: &str| {
        let message = format!(
            "{} is a reserved word of SQL, and the name of a {what}",
            quoted(name)
        );
        v.push(at(place, KEYWORD, message));
    };
    let has_package = || {
        *cx.grails().has_package.get_or_init(|| {
            let mut c = cx.root().walk();
            cx.root()
                .named_children(&mut c)
                .any(|k| k.kind() == "package_declaration")
        })
    };
    let name = name_of(cx.src, n);
    if !nested && is_word(name) && !has_package() {
        report(
            n.child_by_field_name("name").unwrap_or(n),
            name,
            "domain class",
        );
    }
    let transient: HashSet<String> = fields(cx.src, all, |f| has_modifier(f, "static"))
        .filter(|f| f.name == "transients")
        .filter_map(|f| strings(cx, f.value?))
        .flatten()
        .collect();
    let is_constant = |f: Node| n.kind() == "interface_declaration" || has_modifier(f, "static");
    let has_column = |f: Node| {
        !is_constant(f)
            && f.child_by_field_name("type")
                .is_some_and(|t| types.contains(&type_name(cx.src, t)))
    };
    for f in fields(cx.src, all, has_column) {
        if is_word(f.name) && !transient.contains(f.name) {
            report(f.place, f.name, "field of a domain class");
        }
    }
}

/// The strings in a list of nothing else.
fn strings(cx: &Cx, list: Node) -> Option<Vec<String>> {
    if list.kind() != "list_literal" {
        return None;
    }
    let mut c = list.walk();
    list.named_children(&mut c)
        .filter(|x| !x.kind().contains("comment"))
        .map(|x| plain_quoted(cx.src, x))
        .collect()
}

/// GrailsDomainStringPropertyMaxSize, on the members of a class.
fn sizes(cx: &Cx, all: &[Node], v: &mut Vec<Violation>) {
    let is_text = |f: Node| {
        is_property(f)
            && !has_modifier(f, "static")
            && !has_modifier(f, "transient")
            && f.child_by_field_name("type")
                .is_some_and(|t| text(t, cx.src) == "String")
    };
    let mut properties = fields(cx.src, all, is_text).peekable();
    if properties.peek().is_none() {
        return;
    }
    let mut sized: HashSet<Cow<str>> = HashSet::new();
    for (closure, keys) in [
        ("constraints", &["maxSize", "size"][..]),
        ("mapping", &["type"]),
    ] {
        for f in fields(cx.src, all, |_| true).filter(|f| f.name == closure) {
            let Some(value) = f.value.filter(|x| x.kind() == "closure") else {
                continue;
            };
            let mut c = value.walk();
            for s in value.named_children(&mut c) {
                let call = if s.kind() == "expression_statement" {
                    s.named_child(0).unwrap_or(s)
                } else {
                    s
                };
                let Some(name) = call_name(cx.src, call) else {
                    continue;
                };
                let given = arguments(call);
                if name == "importFrom" {
                    if closure == "constraints" {
                        // the other class says how long they are
                        sized.extend(included(cx, &given).into_iter().map(Cow::Owned));
                    }
                } else if given.iter().all(|a| a.kind() == "named_argument")
                    && given
                        .iter()
                        .filter_map(|a| key(cx.src, *a))
                        .any(|k| keys.contains(&&*k))
                {
                    sized.insert(name);
                }
            }
        }
    }
    for f in properties {
        if !sized.contains(f.name) {
            let message = format!(
                "The property {} says nothing of its longest text",
                quoted(f.name)
            );
            v.push(at(f.place, SIZE, message));
        }
    }
}

/// The key of a named argument or the entry of a map: a word or a plain string.
fn key<'s>(src: &'s str, entry: Node) -> Option<Cow<'s, str>> {
    word(src, entry.child_by_field_name("key")?)
}

fn word<'s>(src: &'s str, n: Node) -> Option<Cow<'s, str>> {
    match n.kind() {
        "identifier" => Some(text(n, src).into()),
        "string_literal" => plain_quoted(src, n).map(Cow::Owned),
        _ => None,
    }
}

/// The name of the method a call is of, `'a name' b: 1` included.
fn call_name<'s>(src: &'s str, n: Node) -> Option<Cow<'s, str>> {
    if let Some((_, name)) = called(src, n) {
        return Some(name.into());
    }
    let of = match n.kind() {
        "method_invocation" => "function",
        "command_chain" => "receiver",
        _ => return None,
    };
    word(src, n.child_by_field_name(of)?)
}

/// The names in `include: ['a', 'b']` among the arguments of `importFrom`.
fn included(cx: &Cx, arguments: &[Node]) -> Vec<String> {
    let mut entries = Vec::new();
    for a in arguments {
        match a.kind() {
            "named_argument" => entries.push(*a),
            "map_literal" => {
                let mut c = a.walk();
                entries.extend(a.named_children(&mut c).filter(|e| e.kind() == "map_entry"));
            }
            _ => {}
        }
    }
    entries
        .into_iter()
        .filter(|e| key(cx.src, *e).is_some_and(|k| k == "include"))
        .filter_map(|e| strings(cx, e.child_by_field_name("value")?))
        .flatten()
        .collect()
}

/// The calls in `value`, of `constraints` or `mapping`, whose name is in `seen` already. The
/// calls in another are something else, but for those in `columns`.
fn duplicates(
    cx: &Cx,
    rule: &'static str,
    value: Node,
    class: &str,
    seen: &mut HashSet<String>,
    v: &mut Vec<Violation>,
) {
    crate::preorder(value, |n| {
        if !matches!(n.kind(), "method_invocation" | "command_chain") {
            return n.kind() != "class_body";
        }
        let Some(name) = call_name(cx.src, n) else {
            return false;
        };
        let names = if rule == CONSTRAINT && name == "importFrom" {
            included(cx, &arguments(n))
        } else {
            vec![name.to_string()]
        };
        // `include: ['a', 'a']` is one entry
        let again: Vec<&String> = names.iter().filter(|name| seen.contains(*name)).collect();
        for name in again {
            let of = if rule == CONSTRAINT {
                "constraints"
            } else {
                "mapping"
            };
            let message = format!("The {of} of {class} have {} already", quoted(name));
            v.push(at(n, rule, message));
        }
        seen.extend(names);
        rule == MAPPING && name == "columns"
    });
}

/// Whether `m` is a method that Grails takes for an action.
fn is_action(cx: &Cx, class: Node, m: Node) -> bool {
    // the grammar reads a method without a type as a constructor
    let method = m.kind() == "method_declaration"
        || m.kind() == "constructor_declaration" && name_of(cx.src, m) != name_of(cx.src, class);
    method
        && !["static", "private", "protected"]
            .iter()
            .any(|k| has_modifier(m, k))
        && !annotations(cx.src, m).contains(&"PackageScope")
}

/// The classes of the file that implement `GormEntity`.
fn entities<'t>(cx: &Cx<'t, '_>) -> HashSet<&'t str> {
    if !cx.src.contains(ENTITY) {
        return HashSet::new();
    }
    let full = format!("{ENTITY_PACKAGE}.{ENTITY}");
    let imported = cx.imported_as(ENTITY).map(|i| i == full);
    let known = imported.unwrap_or_else(|| {
        let mut c = cx.root().walk();
        let mut declared = cx.root().named_children(&mut c);
        cx.shorter().stars(cx).contains(&ENTITY_PACKAGE)
            || declared
                .any(|d| d.kind() == "package_declaration" && name_of(cx.src, d) == ENTITY_PACKAGE)
    });
    cx.all()
        .filter(|n| is_type(n.kind()))
        .filter(|n| {
            named_types(cx.src, *n, "super_interfaces")
                .iter()
                .any(|t| *t == full || known && t == ENTITY)
        })
        .map(|n| name_of(cx.src, n))
        .collect()
}

fn gorm_call(cx: &Cx, n: Node, v: &mut Vec<Violation>) {
    if cx.on.is_off(GORM) {
        return;
    }
    let entities = cx.grails().entities.get_or_init(|| entities(cx));
    if entities.is_empty() {
        return;
    }
    let Some((on, name)) = called(cx.src, n) else {
        return;
    };
    if !ENTITY_METHODS.contains(&name) && !cx.options.names(GORM, GORM_METHODS, name) {
        return;
    }
    let on = on.map(unparen).filter(|o| text(*o, cx.src) != "this");
    let of: Option<Cow<str>> = match on {
        None => cx.class().map(|c| name_of(cx.src, c).into()),
        Some(o) => match o.kind() {
            "identifier" => {
                let name = text(o, cx.src);
                match cx.shorter().type_of(cx, name) {
                    Some(t) => Some(t.into()),
                    None => (!cx.sees_declaration(name)).then(|| name.into()),
                }
            }
            "object_creation_expression" | "cast_expression" | "parenthesized_type_cast" => o
                .child_by_field_name("type")
                .map(|t| type_name(cx.src, t).into()),
            _ => None,
        },
    };
    // a name is read again for each call
    let of = of.filter(|of| of.len() <= 200);
    if of.is_some_and(|of| entities.contains(&*of)) {
        let message = format!("Call {} through a GORM Data Service", quoted(name));
        v.push(at(n, GORM, message));
    }
}

/// GrailsServletContextReference, on a file. `leaves` can hold a name.
pub(super) fn servlet_context(cx: &Cx, leaves: &[Node], v: &mut Vec<Violation>) {
    const NAME: &str = "servletContext";
    if !cx.src.contains(NAME) || !is_for(cx, CONTEXT, &["controllers", "taglib"]) {
        return;
    }
    for n in leaves.iter().filter(|n| n.kind() == "identifier") {
        // `"$servletContext.a"` has one identifier, with the `$` and the dots
        let whole = text(*n, cx.src);
        let is_it = whole == NAME
            || whole.contains(NAME)
                && cx
                    .parent(*n)
                    .is_some_and(|p| p.kind() == "gstring_dollar_interpolation")
                && whole.trim_start_matches('$').split('.').next() == Some(NAME);
        if is_it && is_variable(cx, *n) && !reads_no_state(cx, *n) {
            let message = "What is in servletContext is in the memory of one server";
            v.push(at(*n, CONTEXT, message.into()));
        }
    }
}

/// Whether `n`, the servlet context, is only asked for a file or path of the application, the
/// same on every server.
fn reads_no_state(cx: &Cx, n: Node) -> bool {
    let member = match text(n, cx.src).split_once('.') {
        // `"$servletContext.contextPath"` is one identifier
        Some((_, rest)) => rest.split('.').next(),
        None => cx
            .parent(n)
            .filter(|p| p.child_by_field_name("object") == Some(n))
            .and_then(|p| {
                p.child_by_field_name("field")
                    .or_else(|| p.child_by_field_name("property"))
            })
            .map(|f| text(f, cx.src)),
    };
    matches!(
        member,
        Some(
            "contextPath"
                | "getContextPath"
                | "getMimeType"
                | "getRealPath"
                | "getResource"
                | "getResourceAsStream"
                | "getResourcePaths"
        )
    )
}

/// Whether the identifier `n` is a variable, or the declaration of a local one: not a
/// property or key, nor the name of a method, field or parameter.
fn is_variable(cx: &Cx, n: Node) -> bool {
    let Some(p) = cx.parent(n) else { return false };
    let is = |field: &str| p.child_by_field_name(field) == Some(n);
    match p.kind() {
        "local_variable_declaration" => true,
        "variable_declarator" => {
            !is("name")
                || cx
                    .parent(p)
                    .is_some_and(|d| d.kind() != "field_declaration")
        }
        "for_in_statement" => !is("variable") && !is("index"),
        _ => ![
            "name", "field", "property", "key", "function", "receiver", "method", "label",
        ]
        .into_iter()
        .any(is),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lint::options::tests::{found, lines as with};
    use crate::lint::themes::tests::lines_in;

    const DOMAIN: &str = "app/grails-app/domain/a/Book.groovy";
    const CONTROLLER: &str = "app/grails-app/controllers/a/BookController.groovy";
    const TAGLIB: &str = "app/grails-app/taglib/a/BookTagLib.groovy";
    const SERVICE: &str = "app/grails-app/services/a/BookService.groovy";

    #[test]
    fn only_in_their_directory() {
        for r in RULES.iter().filter(|r| r.name != GORM) {
            let own = crate::lint::example_path(r.name, "");
            assert!(own.starts_with("grails-app/"));
            for path in [
                DOMAIN,
                CONTROLLER,
                SERVICE,
                "src/main/groovy/Book.groovy",
                "",
            ] {
                let dir = |p: &str| {
                    let mut all = ["domain", "controllers", "services"].into_iter();
                    all.find(|d| p.contains(&format!("grails-app/{d}/")))
                };
                let expected = usize::from(dir(own) == dir(path));
                assert_eq!(
                    lines_in(path, r.bad, r.name).len(),
                    expected,
                    "{} in {path}",
                    r.name
                );
            }
            // the option says which files instead
            let to = "{ applyToFilesMatching = '.*/other/.*' }";
            assert_eq!(
                with("other/Book.groovy", r.bad, r.name, to).len(),
                1,
                "{}",
                r.name
            );
            assert_eq!(with(own, r.bad, r.name, to), [], "{}", r.name);
        }
    }

    #[test]
    fn equals_and_to_string() {
        let both = |src: &str| {
            (
                lines_in(DOMAIN, src, EQUALS),
                lines_in(DOMAIN, src, TO_STRING),
            )
        };
        assert_eq!(both("class A { }\n"), (vec![1], vec![1]));
        assert_eq!(both("@Canonical class A { }\n"), (vec![], vec![]));
        assert_eq!(
            both("@groovy.transform.ToString class A { }\n"),
            (vec![1], vec![])
        );
        assert_eq!(both("@EqualsAndHashCode\nclass A { }\n"), (vec![], vec![2]));
        assert_eq!(
            both("class A {\n  boolean equals(Object o) { true }\n  String toString() { '' }\n}\n"),
            (vec![], vec![])
        );
        // other parameters
        assert_eq!(
            both("class A {\n  boolean equals() { true }\n  String toString(int a) { '' }\n}\n"),
            (vec![1], vec![1])
        );
        // each class for itself
        assert_eq!(
            both(
                "class A {\n  String toString() { '' }\n  static class B { }\n  enum C { D }\n}\n"
            ),
            (vec![1, 3], vec![3])
        );
        assert_eq!(both("enum A { B }\n"), (vec![], vec![1]));
        assert_eq!(both("interface A { }\n"), (vec![], vec![]));
        assert_eq!(both("def a = new A() { }\n"), (vec![], vec![]));
    }

    #[test]
    fn reserved_words() {
        let of = |src: &str| lines_in(DOMAIN, src, KEYWORD);
        assert_eq!(of("class Order { }\n"), [1]);
        assert_eq!(of("package a\nclass Order { }\n"), []);
        assert_eq!(of("class A {\n  static class Order { }\n}\n"), []);
        assert_eq!(
            of(
                "class A {\n  String where\n  Integer ROWS\n  int column, b, table\n  byte[] user\n  Byte[] first\n  char[] last\n  Character[] order\n  Serializable group\n}\n"
            ),
            [2, 3, 4, 4, 5, 6, 7, 8, 9]
        );
        // no column of their own
        for f in [
            "Place where",
            "List<Row> rows",
            "def where",
            "static String where",
            "int[] rows",
            "String where\n  static transients = ['a', 'where']",
            "String name",
            "final where = 1",
        ] {
            assert_eq!(of(&format!("class A {{\n  {f}\n}}\n")), [], "{f}");
        }
        assert_eq!(
            of("class A {\n  static transients = ['where', B]\n  String where\n}\n"),
            [3]
        );
        // the list of another class
        assert_eq!(
            of("class A {\n  static transients = ['where']\n}\nclass B {\n  String where\n}\n"),
            [5]
        );
        let src = "class A {\n  String mine\n  Place where\n  String b\n}\n";
        let to = "{ additionalReservedSqlKeywords = 'x, mine', additionalHibernateBasicTypes = 'Place,C' }";
        assert_eq!(with(DOMAIN, src, KEYWORD, to), [2, 3]);
        assert_eq!(SQL.split_whitespace().count(), 337);
    }

    #[test]
    fn size_of_strings() {
        let of = |constraints: &str, mapping: &str| {
            let src = format!(
                "class A {{\n  String a\n  String b\n  static constraints = {{\n{constraints}\n  }}\n  static mapping = {{\n{mapping}\n  }}\n}}\n"
            );
            lines_in(DOMAIN, &src, SIZE)
        };
        assert_eq!(of("", ""), [2, 3]);
        assert_eq!(of("a size: 1..5\nb(nullable: true, maxSize: 3)", ""), []);
        assert_eq!(of("a nullable: true\n'b' 'maxSize': 3", ""), [2]);
        assert_eq!(of("this.a maxSize: 1", "b type: 'text'"), []);
        assert_eq!(of("a type: 'text'", "b size: 1, column: 'c'"), [2, 3]);
        assert_eq!(of("importFrom B, include: ['a', 'b']", ""), []);
        assert_eq!(of("importFrom(B, [include: ['a']])", ""), [3]);
        assert_eq!(of("importFrom B", ""), [2, 3]);
        // CodeNarc wants the calls themselves, with nothing but named arguments
        assert_eq!(of("if (c) { a size: 1 }\nb(size: 1) { }", ""), [2, 3]);
        for f in [
            "Long a",
            "static String a",
            "transient String a",
            "private String a",
            "def a",
            "java.lang.String a",
        ] {
            assert_eq!(
                lines_in(DOMAIN, &format!("class A {{\n  {f}\n}}\n"), SIZE),
                [],
                "{f}"
            );
        }
        for f in ["final String a", "@B String a = 'c'", "String a, b"] {
            let src = format!("class A {{\n  static constraints = [a: 1]\n  {f}\n}}\n");
            let count = if f.contains(',') { vec![3, 3] } else { vec![3] };
            assert_eq!(lines_in(DOMAIN, &src, SIZE), count, "{f}");
        }
        // of another class
        let src = "class A {\n  static constraints = { a size: 1 }\n  static class B {\n    String a\n  }\n}\n";
        assert_eq!(lines_in(DOMAIN, src, SIZE), [4]);
    }

    #[test]
    fn services_in_a_domain_class() {
        let src = "class A {\n  def aService\n  static B bService, c\n  private Service dService\n  def e = { fService }\n  def serviceName\n}\n";
        assert_eq!(lines_in(DOMAIN, src, SERVICE_IN_DOMAIN), [2, 3, 4]);
    }

    #[test]
    fn duplicate_constraints() {
        let of = |body: &str| {
            let src = format!("class A {{\n  static constraints = {{\n{body}\n  }}\n}}\n");
            lines_in(DOMAIN, &src, CONSTRAINT)
        };
        assert_eq!(of("a b: 1\nc b: 1"), []);
        assert_eq!(of("a b: 1\nc b: 1\na(c: 1)\n'a' d: 1\nc()"), [5, 6, 7]);
        // what is in a call isn't a constraint, nor is what has no plain name
        assert_eq!(of("a b: f(1)\nc b: f(2)\n\"$x\" b: 1\n\"$x\" b: 1"), []);
        assert_eq!(
            of("importFrom B, include: ['a']\nimportFrom B, include: ['b']"),
            []
        );
        assert_eq!(of("importFrom B, include: ['a', 'b']\nb c: 1"), [4]);
        assert_eq!(of("importFrom B\nimportFrom C"), []);
        assert_eq!(of("a b: 1\nimportFrom B, include: ['a', 'c', 'a']"), [4, 4]);
        // in a condition too
        assert_eq!(of("a b: 1\nif (c) {\na d: 1\n}"), [5]);
        let twice = "a b: 1\na c: 1";
        let src = format!(
            "class A {{\n  def constraints() {{\n{twice}\n}}\n  static mapping = {{\n{twice}\n}}\n}}\n"
        );
        assert_eq!(lines_in(DOMAIN, &src, CONSTRAINT), []);
        // each class has its own
        let one = "  static constraints = { a b: 1 }\n";
        let src =
            format!("class A {{\n{one}  static class B {{\n{one}}}\n}}\nclass C {{\n{one}}}\n");
        assert_eq!(lines_in(DOMAIN, &src, CONSTRAINT), []);
        assert_eq!(
            found(
                DOMAIN,
                &src.replace("b: 1 }", "b: 1; a c: 1 }"),
                CONSTRAINT,
                "true"
            )[0]
            .1,
            "The constraints of A have a already"
        );
    }

    #[test]
    fn duplicate_mappings() {
        let of = |body: &str| {
            let src = format!("class A {{\n  static mapping = {{\n{body}\n  }}\n}}\n");
            lines_in(DOMAIN, &src, MAPPING)
        };
        assert_eq!(of("table 'a'\nversion false\nid column: 'b'"), []);
        assert_eq!(of("table 'a'\ntable 'b'"), [4]);
        assert_eq!(
            of("columns {\na column: 'b'\na type: 'c'\n}\na d: 1"),
            [5, 7]
        );
        // what is in another call isn't a mapping
        assert_eq!(of("a {\nb 1\nb 2\n}\nc f(1)\nd f(2)"), []);
        assert_eq!(of("importFrom B, include: ['a']\na b: 1"), []);
    }

    #[test]
    fn public_methods_of_a_controller() {
        let src = "class AController {\n  def a() { }\n  void b() { }\n  public c() { }\n  private d() { }\n  protected e() { }\n  static f() { }\n  def g = { }\n  AController() { }\n  @PackageScope void h() { }\n  String isJ() { }\n}\nclass B {\n  def k() { }\n}\n";
        assert_eq!(lines_in(CONTROLLER, src, PUBLIC), [2, 3, 4, 11]);
        let to = "{ ignoreMethodNames = 'is*,?' }";
        assert_eq!(with(CONTROLLER, src, PUBLIC, to), []);
        let to = "{ applyToClassNames = 'B' }";
        assert_eq!(with(CONTROLLER, src, PUBLIC, to), [14]);
    }

    #[test]
    fn servlet_context_in_code() {
        for (code, count) in [
            ("servletContext.a = 1", 1),
            ("f(servletContext)", 1),
            ("f servletContext", 1),
            ("def a = servletContext", 1),
            ("def servletContext = 1", 1),
            ("Object servletContext = servletContext", 2),
            (
                "\"$servletContext ${servletContext.a} $servletContext.a\"",
                3,
            ),
            ("[(servletContext): servletContext]", 2),
            ("servletContext[1]", 1),
            (
                "\"$servletContextA $a.servletContext $A.servletContext\"",
                0,
            ),
            ("for (a in servletContext) { }", 1),
            ("this.servletContext", 0),
            ("a = servletContext.contextPath", 0),
            ("servletContext.getResource('/a').b()", 0),
            ("servletContext?.getRealPath('/')", 0),
            ("\"$servletContext.contextPath/a\"", 0),
            ("\"${servletContext.contextPath}/a\"", 0),
            ("servletContext.getAttribute('a')", 1),
            ("a.servletContext.b", 0),
            ("a?.servletContext", 0),
            ("servletContext()", 0),
            ("a.servletContext()", 0),
            ("[servletContext: 1]", 0),
            ("f(servletContext: 1)", 0),
            ("f servletContext: 1", 0),
            ("a.each { servletContext -> 1 }", 0),
            ("for (servletContext in a) { }", 0),
            ("'servletContext'", 0),
        ] {
            let src = format!(
                "class A {{\n  def servletContext\n  ServletContext b\n  def f(servletContext) {{\n    {code}\n  }}\n}}\n"
            );
            for path in [CONTROLLER, TAGLIB] {
                assert_eq!(lines_in(path, &src, CONTEXT), vec![5; count], "{code}");
            }
        }
        let src = "class A {\n  def a = servletContext\n  def f(b = servletContext) { }\n}\n";
        assert_eq!(lines_in(CONTROLLER, src, CONTEXT), [2, 3]);
    }

    #[test]
    fn state_of_a_service() {
        let src = "class AService {\n  int a\n  def b\n  final c = 1\n  private def d\n  public e = 1\n  static f = 1\n  static final G = 1\n  DataSource dataSource\n  BService bService\n  static transactional = false\n  static scope = 'session'\n  @Inject B h\n  def i = [:]\n  List<B> j\n  static lazyInit = false\n  MessageSource messageSource\n}\nclass Other {\n  int a\n}\n";
        assert_eq!(lines_in(SERVICE, src, STATELESS), [2, 5, 6, 7, 15]);
        let to = |to: &str| with(SERVICE, src, STATELESS, to);
        assert_eq!(to("{ ignoreFieldNames = 'a,?' }"), [9, 10, 11, 12, 16, 17]);
        assert_eq!(to("{ addToIgnoreFieldNames = 'a,j' }"), [5, 6, 7]);
        assert_eq!(to("{ ignoreFieldTypes = 'int,java.lang.Object' }"), [15]);
        assert_eq!(to("{ applyToClassNames = 'Other' }"), [20]);
        let src = "@Immutable class AService {\n  int a\n}\ninterface BService {\n  int A = 1\n}\n";
        assert_eq!(lines_in(SERVICE, src, STATELESS), []);
    }

    #[test]
    fn gorm_methods() {
        let of = |start: &str, code: &str| {
            let src = format!(
                "{start}\nclass P implements Serializable, GormEntity<P> {{\n  P a\n  def b() {{ save() }}\n}}\nclass S {{\n  def f(P p, q) {{\n    {code}\n  }}\n}}\n"
            );
            lines_in("A.groovy", &src, GORM)
        };
        let import = "import org.grails.datastore.gorm.GormEntity";
        for code in [
            "P.list()",
            "p.save()",
            "p?.save flush: true",
            "new P().save()",
            "((P) q).delete()",
            "(q as P).delete()",
            "P r = q; r.isDirty()",
            "P.withTransaction { }",
        ] {
            assert_eq!(of(import, code), [4, 8], "{code}");
        }
        for code in [
            "q.save()",
            "save()",
            "p.name()",
            "P.findByName('a')",
            "Q.list()",
            "p.save",
            "p.b().save()",
        ] {
            assert_eq!(of(import, code), [4], "{code}");
        }
        for start in [
            "package org.grails.datastore.gorm",
            "import org.grails.datastore.gorm.*",
        ] {
            assert_eq!(of(start, "P.list()"), [4, 8], "{start}");
        }
        for start in [
            "",
            "import a.GormEntity",
            "import a.GormEntity\nimport org.grails.datastore.gorm.*",
        ] {
            assert_eq!(of(start, "P.list()"), [], "{start}");
        }
        let src = "class P implements org.grails.datastore.gorm.GormEntity<P> { }\nP.mine()\nP.list()\nP.isDirty()\n";
        let to = "{ gormStaticMethodsNames = 'mine,a' }";
        assert_eq!(with("A.groovy", src, GORM, to), [2, 4]);
    }

    /// What the rules here report, and no other's.
    fn lint_here(path: &str, src: &str) -> Vec<Violation> {
        let on: String = RULES
            .iter()
            .map(|r| format!("{} = true\n", r.name))
            .collect();
        let cfg = format!("[lint]\nextends = []\n{on}");
        let cfg = crate::config::Config::parse(&cfg).unwrap();
        let cx = crate::lint::Context::new(|_| None).for_config(&cfg);
        crate::lint::lint_with(std::path::Path::new(path), src, &cx).expect("parses")
    }

    #[test]
    fn long_files_take_linear_time() {
        let long = |what: &str, path: &'static str, make: &dyn Fn(usize) -> String| {
            let run = |n: usize| {
                let vs = lint_here(path, &make(n));
                std::hint::black_box(vs);
            };
            crate::scaling::assert_scales_up_to(what, run, 250, 16_000, 4, 8);
        };
        for (what, member) in [
            ("properties", "  String a#\n"),
            ("words", "  String where\n"),
            ("closures", "  static constraints = { a# size: 1 }\n"),
            ("transients", "  static transients = ['a#']\n"),
            ("classes", "  static class A# { String b }\n"),
            ("services", "  def a#Service\n"),
            (
                "all of them",
                "  String a#, where\n  static transients = ['a#']\n  static constraints = { a# size: 1 }\n  static mapping = { a# type: 'b' }\n  def f#() { }\n",
            ),
        ] {
            long(what, DOMAIN, &|n| {
                let all: String = (0..n)
                    .map(|i| member.replace('#', &i.to_string()))
                    .collect();
                format!("class A {{\n{all}}}\n")
            });
        }
        // many names in one declaration
        for (kind, name) in [
            ("String", "a#"),
            ("String", "where"),
            ("def", "aService"),
            ("static", "transients = ['a#', 'where']"),
            ("static", "constraints = { a# size: 1 }"),
            ("static", "mapping = { a# type: 'b' }"),
        ] {
            long(name, DOMAIN, &|n| {
                let all: Vec<String> = (0..n).map(|i| name.replace('#', &i.to_string())).collect();
                format!("class A {{\n  {kind} {}\n}}\n", all.join(", "))
            });
        }
        // one long list, and the name again after it
        for (value, item) in [
            ("transients = [B#]", "'a', "),
            ("constraints = { # }", "a size: 1; "),
        ] {
            long(value, DOMAIN, &|n| {
                let value = value
                    .replace("B#", &item.repeat(n))
                    .replace('#', &item.repeat(n));
                let name = value.split(' ').next().unwrap();
                format!(
                    "class A {{\n  String where\n  static {value}{}\n}}\n",
                    format!(", {name}").repeat(n)
                )
            });
        }
        long("parents", DOMAIN, &|n| {
            let all: Vec<String> = (0..n).map(|i| format!("P{i}")).collect();
            format!(
                "class A implements {} {{\n{}}}\n",
                all.join(", "),
                "String where\n".repeat(n)
            )
        });
        long("annotations", DOMAIN, &|n| {
            format!(
                "{}class A {{\n{}}}\n",
                "@B\n".repeat(n),
                "def equals() { }\n".repeat(n)
            )
        });
        for name in ["constraints", "mapping"] {
            for call in [
                "a# b: 1\n",
                "a b: 1\n",
                "importFrom B, include: ['a#']\n",
                "columns { a# b: 1 }\n",
            ] {
                long(call, DOMAIN, &|n| {
                    let all: String = (0..n).map(|i| call.replace('#', &i.to_string())).collect();
                    format!("class A {{\nString a\nstatic {name} = {{\n{all}}}\n}}\n")
                });
            }
        }
        long("actions", CONTROLLER, &|n| {
            format!(
                "class AController {{\n{}}}\n",
                "def a() { servletContext.a = servletContext }\n".repeat(n)
            )
        });
        for (code, item) in [
            ("f(#1)", "servletContext, "),
            ("[#1]", "servletContext, "),
            ("f #1", "servletContext, "),
            ("def a#", ", servletContext"),
        ] {
            long(code, CONTROLLER, &|n| {
                format!(
                    "class AController {{ def a() {{\n{}\n}} }}\n",
                    code.replace('#', &item.repeat(n))
                )
            });
        }
        // these are as deep as they are long
        for item in [" + servletContext", "[servletContext]"] {
            let run = |n: usize| {
                let code = item.repeat(n);
                let src = format!("class AController {{ def a() {{\na{code}\n}} }}\n");
                std::hint::black_box(lint_here(CONTROLLER, &src));
            };
            crate::scaling::assert_scales_up_to(item, run, 125, 4_000, 4, 8);
        }
        long("a service's names", SERVICE, &|n| {
            format!("class AService {{\n  int a{}\n}}\n", ", b".repeat(n))
        });
        long("a long name", "A.groovy", &|n| {
            let name = "P".repeat(n);
            format!(
                "class {name} implements org.grails.datastore.gorm.GormEntity<{name}> {{ def f() {{\n{}}} }}\n",
                "save()\n".repeat(n)
            )
        });
        long("parents of an entity", "A.groovy", &|n| {
            let all: String = (0..n).map(|i| format!(", P{i}")).collect();
            format!(
                "class A implements org.grails.datastore.gorm.GormEntity<A>{all} {{ def f(A a) {{\n{}}} }}\n",
                "a.save()\n".repeat(n)
            )
        });
        long("fields", SERVICE, &|n| {
            format!("class AService {{\n{}}}\n", "int a\n".repeat(n))
        });
        long("entities", "A.groovy", &|n| {
            let one = "class P# implements GormEntity<P#> { def f(P# p#) { save(); p#.save(); P#.list() } }\n";
            let all: String = (0..n / 8)
                .map(|i| one.replace('#', &i.to_string()))
                .collect();
            format!("import org.grails.datastore.gorm.GormEntity\n{all}")
        });
    }

    #[test]
    fn nested_code_takes_linear_time() {
        for (open, close) in [
            (
                "class A {\nstatic constraints = {\na b: 1\nnew B() {\nstatic mapping = {\nc 1\nnew C() {\n",
                "}\n}\n}\n}\n}\n",
            ),
            (
                "class A {\nString where\nstatic transients = ['a']\n",
                "}\n",
            ),
        ] {
            let run = |n: usize| {
                let src = format!("{}{}", open.repeat(n), close.repeat(n));
                let vs = lint_here(DOMAIN, &src);
                std::hint::black_box(vs);
            };
            crate::scaling::assert_scales_up_to(open, run, 25, 200, 4, 8);
        }
        let run = |n: usize| {
            let body = format!(
                "{}c 1\n{}",
                "columns {\nif (a) {\n".repeat(n),
                "}\n}\n".repeat(n)
            );
            let src = format!("class A {{\nstatic mapping = {{\n{body}}}\n}}\n");
            let vs = lint_here(DOMAIN, &src);
            std::hint::black_box(vs);
        };
        crate::scaling::assert_scales_up_to("columns", run, 50, 800, 4, 8);
    }
}
