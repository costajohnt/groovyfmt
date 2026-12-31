//! CodeNarc's `security` rules, but for JavaIoPackageAccess (`style`) and
//! NonFinalSubclassOfSensitiveInterface and SystemRunFinalizersOnExit (`classes`).

use super::ast::{has_modifier, params};
use super::themes::{Cx, arguments, name_of, type_name};
use super::{Rule, Violation, at};
use crate::text;
use tree_sitter::Node;

pub(super) const RULES: &[Rule] = &[
    // Security (src/lint/security.rs)
    Rule {
        name: "FileCreateTempFile",
        default: false,
        description: "`File.createTempFile(...)`, outside test files",
        why: "Every user of the machine can read the file with the usual permissions, and `File.createTempFile` leaves them as they are. `Files.createTempFile` makes a file only its owner can read. Harmless for data that isn't secret, so the rule is off by default.",
        bad: "def key = File.createTempFile('key', '.pem')",
        good: "def key = Files.createTempFile('key', '.pem')",
        fixable: false,
    },
    Rule {
        name: "GrailsMassAssignment",
        default: false,
        description: "a Grails object filled from a request: `new Book(params)` or `book.properties = params`",
        why: "The request can set any property that binds, such as `admin` or an id of another object. Name the ones it may set. Constraints with `bindable: false` protect a class too, and its file isn't this one, so the rule is off by default.",
        bad: "def save() {\n    new Book(params).save()\n}",
        good: "def save() {\n    def book = new Book()\n    bindData(book, params, [include: ['title', 'author']])\n    book.save()\n}",
        fixable: false,
    },
    Rule {
        name: "InsecureRandom",
        default: false,
        description: "`new Random()` or `Math.random()`, outside test files",
        why: "Someone who sees a few of its numbers can work out the next ones, so a token, password or key made from it can be guessed. Fine for a delay or a sample, so the rule is off by default.",
        bad: "def token = new Random().nextInt()",
        good: "def token = new SecureRandom().nextInt()",
        fixable: false,
    },
    Rule {
        name: "NonFinalPublicField",
        default: false,
        description: "a field declared `public` and not `final`",
        why: "Any code can change it, and the class can't check or notice. Without `public`, Groovy makes it a property with a getter and a setter that can be replaced later.",
        bad: "class Account {\n    public int balance\n}",
        good: "class Account {\n    int balance\n}",
        fixable: false,
    },
    Rule {
        name: "ObjectFinalize",
        default: false,
        description: "a call to `finalize()` (not `super.finalize()`)",
        why: "The JVM calls it once the object is garbage. Called by hand it runs the cleanup on an object still in use, and then a second time. A class may have a `finalize()` that means something else, so the rule is off by default.",
        bad: "stream.finalize()",
        good: "stream.close()",
        fixable: false,
    },
    Rule {
        name: "PublicFinalizeMethod",
        default: false,
        description: "a `finalize()` method that isn't `protected`",
        why: "Any code can then call it and run the cleanup on an object still in use. `Closeable` or a `Cleaner` is the better way to clean up: Java has deprecated `finalize`. Nothing breaks until someone calls it, so the rule is off by default.",
        bad: "class Handle {\n    void finalize() { close() }\n}",
        good: "class Handle implements Closeable {\n    void close() { release() }\n}",
        fixable: false,
    },
    Rule {
        name: "SystemExit",
        default: false,
        description: "`System.exit(...)`",
        why: "It stops the whole JVM: the server, the Gradle daemon or the Jenkins controller the code runs in, not just this code. Right in a command line program, so the rule is off by default.",
        bad: "if (failed) {\n    System.exit(1)\n}",
        good: "if (failed) {\n    throw new IllegalStateException('failed')\n}",
        fixable: false,
    },
    Rule {
        name: "UnsafeArrayDeclaration",
        default: false,
        description: "a `public static final` array field",
        why: "`final` covers the field, not the elements: any code can change what the constant holds.",
        bad: "class Roles {\n    public static final String[] ALL = ['admin', 'user']\n}",
        good: "class Roles {\n    public static final List<String> ALL = ['admin', 'user'].asImmutable()\n}",
        fixable: false,
    },
];

/// The rules on what a method call calls.
pub(super) fn call(cx: &Cx, n: Node, object: Option<Node>, name: &str, v: &mut Vec<Violation>) {
    let on = |class: &str| object.is_some_and(|o| cx.is_jdk(text(o, cx.src), "java.lang", class));
    match name {
        "createTempFile"
            if !cx.in_test_file()
                && object.is_some_and(|o| cx.is_jdk(text(o, cx.src), "java.io", "File"))
                && (2..=3).contains(&arguments(n).len()) =>
        {
            v.push(at(
                n,
                "FileCreateTempFile",
                "Other users of the machine can read this file; use Files.createTempFile".into(),
            ));
        }
        "random" if !cx.in_test_file() && on("Math") && arguments(n).is_empty() => {
            random(n, "Math.random()", v)
        }
        "exit" if on("System") && arguments(n).len() == 1 => v.push(at(
            n,
            "SystemExit",
            "System.exit() stops the whole JVM, not just this code; throw an exception".into(),
        )),
        "finalize"
            if arguments(n).is_empty() && object.is_none_or(|o| text(o, cx.src) != "super") =>
        {
            v.push(at(
                n,
                "ObjectFinalize",
                "finalize() is for the garbage collector to call; use close() or the like".into(),
            ));
        }
        _ => {}
    }
}

fn random(n: Node, what: &str, v: &mut Vec<Violation>) {
    v.push(at(
        n,
        "InsecureRandom",
        format!(
            "The numbers of {what} can be guessed; use SecureRandom for a token, password or key"
        ),
    ));
}

/// InsecureRandom's `new Random()`.
pub(super) fn new(cx: &Cx, n: Node, v: &mut Vec<Violation>) {
    let copy = n.child_by_field_name("type").is_some_and(|t| {
        let t = t.child_by_field_name("base").unwrap_or(t);
        MAPS.contains(&text(t, cx.src).rsplit('.').next().unwrap_or_default())
    });
    if !copy && arguments(n).first().is_some_and(|a| is_params(cx, *a)) {
        v.push(at(n, "GrailsMassAssignment", MASS.into()));
    }
    if !cx.in_test_file()
        && n.child_by_field_name("type")
            .is_some_and(|t| cx.is_jdk(text(t, cx.src), "java.util", "Random"))
    {
        random(n, "Random", v);
    }
}

/// What copies a map and binds nothing.
const MAPS: &[&str] = &["HashMap", "LinkedHashMap", "TreeMap", "ConcurrentHashMap"];

const MASS: &str = "The request can set any property that binds; name those it may set, as in bindData(x, params, [include: [...]])";

/// Whether `x` is the `params` of a Grails controller.
fn is_params(cx: &Cx, x: Node) -> bool {
    x.kind() == "identifier" && text(x, cx.src) == "params"
}

/// GrailsMassAssignment on `x.properties = params`.
pub(super) fn assignment(cx: &Cx, n: Node, v: &mut Vec<Violation>) {
    let properties = n.child_by_field_name("left").is_some_and(|l| {
        l.kind() == "field_access"
            && l.child_by_field_name("field")
                .is_some_and(|f| text(f, cx.src) == "properties")
    });
    if properties
        && n.child_by_field_name("right")
            .is_some_and(|r| is_params(cx, r))
    {
        v.push(at(n, "GrailsMassAssignment", MASS.into()));
    }
}

/// NonFinalPublicField and UnsafeArrayDeclaration.
pub(super) fn field(cx: &Cx, n: Node, v: &mut Vec<Violation>) {
    if !has_modifier(n, "public") {
        return;
    }
    if !has_modifier(n, "final") {
        v.push(at(
            n,
            "NonFinalPublicField",
            "Any code can change this field; make it a property (without `public`), or final"
                .into(),
        ));
    } else if has_modifier(n, "static") && holds_array(cx, n) {
        v.push(at(
            n,
            "UnsafeArrayDeclaration",
            "Any code can change the elements of this constant; use an immutable list".into(),
        ));
    }
}

/// Whether a field is declared as an array, or without a type and set from one.
fn holds_array(cx: &Cx, n: Node) -> bool {
    if let Some(t) = n
        .child_by_field_name("type")
        .filter(|t| text(*t, cx.src) != "def")
    {
        return t.kind() == "array_type";
    }
    let mut c = n.walk();
    n.named_children(&mut c)
        .filter_map(|d| d.child_by_field_name("value"))
        .any(|x| {
            x.kind() == "array_creation_expression"
                || (x.kind() == "cast_expression"
                    && x.child_by_field_name("type")
                        .is_some_and(|t| t.kind() == "array_type"))
        })
}

/// PublicFinalizeMethod.
pub(super) fn method(cx: &Cx, n: Node, v: &mut Vec<Violation>) {
    if name_of(cx.src, n) == "finalize"
        && params(n).is_empty()
        && !has_modifier(n, "protected")
        && n.child_by_field_name("return_type")
            .is_none_or(|t| matches!(type_name(cx.src, t).as_str(), "void" | "def" | "Object"))
    {
        v.push(at(
            n.child_by_field_name("name").unwrap_or(n),
            "PublicFinalizeMethod",
            "finalize() should be protected, so that only the garbage collector calls it".into(),
        ));
    }
}

#[cfg(test)]
mod tests {
    use crate::lint::themes::tests::{lines, lines_in};

    #[test]
    fn calls() {
        let src = "File.createTempFile('a', 'b')\njava.io.File.createTempFile('a', 'b', d)\nFiles.createTempFile('a', 'b')\nMath.random()\njava.lang.Math.random()\nnew Random(1)\nnew java.util.Random()\nx.random()\nSystem.exit(1)\nSystem.exit 1\nexit(1)\nx.finalize()\nsuper.finalize()\nfinalize()\nfinalize(1)\n";
        for (rule, at) in [
            ("FileCreateTempFile", vec![1, 2]),
            ("InsecureRandom", vec![4, 5, 6, 7]),
            ("SystemExit", vec![9, 10]),
            ("ObjectFinalize", vec![12, 14]),
        ] {
            assert_eq!(lines(src, rule), at, "{rule}");
        }
        for name in [
            "ATest.groovy",
            "ATests.groovy",
            "ASpec.groovy",
            "ATestCase.groovy",
        ] {
            assert_eq!(lines_in(name, src, "FileCreateTempFile"), vec![], "{name}");
            assert_eq!(lines_in(name, src, "InsecureRandom"), vec![], "{name}");
            assert_eq!(lines_in(name, src, "SystemExit"), vec![9, 10], "{name}");
        }
        // another class of the name
        let src = "import org.apache.commons.lang.math.Random\nnew Random()\n";
        assert_eq!(lines(src, "InsecureRandom"), vec![]);
    }

    #[test]
    fn members() {
        let src = "class A {\n  public a\n  def b\n  public final c = 1\n  private d\n  public static final int[] e = [1]\n  public static final f = [1] as int[]\n  static final int[] g = [1]\n  public static final int h = 1\n  public static final i = new int[2]\n  protected void finalize() { }\n}\nclass B {\n  void finalize() { }\n}\nclass C {\n  void finalize(x) { }\n  public def finalize() { }\n}\n";
        for (rule, at) in [
            ("NonFinalPublicField", vec![2]),
            ("UnsafeArrayDeclaration", vec![6, 7, 10]),
            ("PublicFinalizeMethod", vec![14, 18]),
        ] {
            assert_eq!(lines(src, rule), at, "{rule}");
        }
    }

    #[test]
    fn request_parameters() {
        let src = "new A(params)\nnew A(params, 1)\na.properties = params\na.properties = params.b\na.properties = b\nnew A(b, params)\nnew A(params.b)\na.b = params\nproperties = params\n";
        assert_eq!(lines(src, "GrailsMassAssignment"), vec![1, 2, 3]);
        // a copy of the map
        let src = "new LinkedHashMap(params)\nnew HashMap<String, Object>(params)\nnew java.util.TreeMap(params)\nnew SiteMap(params)\n";
        assert_eq!(lines(src, "GrailsMassAssignment"), vec![4]);
    }
}
