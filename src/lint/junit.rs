//! CodeNarc's JUnitLostTest, the one rule of its `junit` ruleset that is on by default. The
//! others are in `unit_tests`, `avoided` and `style`.

use super::ast::{annotations, has_modifier, params};
use super::themes::{Cx, members, name_of, named_types};
use super::{Rule, Violation, at, quoted};
use crate::text;
use tree_sitter::Node;

pub(super) const RULES: &[Rule] = &[
    // Tests (src/lint/junit.rs)
    Rule {
        name: "JUnitLostTest",
        default: true,
        description: "a public `void test...()` without an annotation that the file doesn't call, in a test class: one with a JUnit annotation on a member, or named `...Test`, `...Tests` or `...TestCase`. Not in a class that is abstract or has a parent or an annotation, nor in a file that imports nothing from `org.junit`, nor below a comment with the annotation, as in `// @Test`",
        why: "JUnit 4 and later run only the methods marked `@Test` or the like, so the test never runs and nothing says so.",
        bad: "import org.junit.Test\n\nclass CartTest {\n    void testTotal() {\n        assert new Cart().total == 0\n    }\n}",
        good: "import org.junit.Test\n\nclass CartTest {\n    @Test\n    void testTotal() {\n        assert new Cart().total == 0\n    }\n}",
        fixable: false,
    },
];

/// The annotations JUnit 4 and 5 have for the members of a test class.
const JUNIT: &[&str] = &[
    "Test",
    "Before",
    "After",
    "BeforeClass",
    "AfterClass",
    "Rule",
    "ClassRule",
    "BeforeEach",
    "AfterEach",
    "BeforeAll",
    "AfterAll",
    "ParameterizedTest",
    "RepeatedTest",
    "TestFactory",
    "TestTemplate",
    "Nested",
];

/// JUnitLostTest. CodeNarc looks only at files named `*Test.groovy` and `*Tests.groovy`, and
/// also reports a class that extends another, which may be a JUnit 3 TestCase, one marked
/// `@Ignore`, and a method marked `@RepeatedTest` or the like.
pub(super) fn class(cx: &Cx, n: Node, v: &mut Vec<Violation>) {
    let parent = |clause| !named_types(cx.src, n, clause).is_empty();
    if !cx.uses_junit()
        || parent("superclass")
        || parent("super_interfaces")
        || has_modifier(n, "abstract")
        || !annotations(cx.src, n).is_empty()
    {
        return;
    }
    let all = members(n);
    let class = name_of(cx.src, n);
    let is_test = ["Test", "Tests", "TestCase"]
        .iter()
        .any(|e| class.ends_with(e))
        || all.iter().any(|m| {
            let marks = annotations(cx.src, *m);
            marks.iter().any(|a| JUNIT.contains(a))
        });
    if !is_test {
        return;
    }
    for m in all {
        let name = name_of(cx.src, m).trim_matches(['\'', '"']);
        if m.kind() == "method_declaration"
            && name.starts_with("test")
            && m.child_by_field_name("return_type")
                .is_some_and(|t| text(t, cx.src) == "void")
            && m.child_by_field_name("body").is_some()
            && params(m).is_empty()
            && annotations(cx.src, m).is_empty()
            && !["private", "protected", "static"]
                .iter()
                .any(|x| has_modifier(m, x))
            && !cx.is_called(name)
            && !turned_off(cx.src, m)
        {
            v.push(at(
                m.child_by_field_name("name").unwrap_or(m),
                "JUnitLostTest",
                format!(
                    "JUnit doesn't run {name}, which isn't marked @Test",
                    name = quoted(name)
                ),
            ));
        }
    }
}

/// Whether the comments right before the method have its annotation, as in `// @Test`: someone
/// turned the test off.
fn turned_off(src: &str, method: Node) -> bool {
    std::iter::successors(method.prev_sibling(), Node::prev_sibling)
        .take_while(|n| n.kind().contains("comment"))
        .any(|n| {
            text(n, src)
                .trim_start_matches(|c: char| c.is_whitespace() || c == '/' || c == '*')
                .strip_prefix('@')
                .is_some_and(|a| {
                    let end = a
                        .find(|c: char| !c.is_alphanumeric())
                        .unwrap_or(a.len());
                    JUNIT.contains(&&a[..end])
                })
        })
}

#[cfg(test)]
mod tests {
    use crate::lint::themes::tests::lines;

    #[test]
    fn lost_tests() {
        let class = "class A {\n  @Test void testA() { }\n  void testB() { }\n  public void 'test c'() { }\n  def testD() { }\n  void testE(x) { }\n  private void testF() { }\n  static void testG() { }\n  @RepeatedTest(2) void testH() { }\n  void other() { }\n}\n";
        let found = |src: &str| lines(src, "JUnitLostTest");
        assert_eq!(found(&format!("import org.junit.Test\n{class}")), [4, 5]);
        assert_eq!(
            found(&format!("import org.junit.jupiter.api.*\n{class}")),
            [4, 5]
        );
        assert_eq!(
            found(&format!("import static org.junit.Assert.*\n{class}")),
            [4, 5]
        );
        assert_eq!(found(&format!("import org . junit.Test\n{class}")), [4, 5]);
        // a class that only looks like a test, and one that is by its name
        let f = |class: &str| found(&format!("import org.junit.Test\n{class}\n")).len();
        assert_eq!(f("class Server { void testConnection() { } }"), 0);
        assert_eq!(f("class ServerTest { void testConnection() { } }"), 1);
        assert_eq!(
            f("class Server { @Before void a() { }\nvoid testB() { } }"),
            1
        );
        assert_eq!(f("abstract class ATest { void testA() { } }"), 0);
        assert_eq!(f("class ATest implements B { void testA() { } }"), 0);
        // what the file calls
        for call in [
            "testA()",
            "this.testA()",
            "xs.each this.&testA",
            "xs.each(this::testA)",
        ] {
            let class =
                format!("class ATest {{ @Test void a() {{ {call} }}\nvoid testA() {{ }} }}");
            assert_eq!(f(&class), 0, "{call}");
        }
        assert_eq!(
            f("class ATest { @Test void a() { 'test b'() }\nvoid 'test b'() { } }"),
            0
        );
        // a test someone turned off
        for off in [
            "// @Test\n",
            "//@Test(timeout = 5)\n",
            "/* @Test */ ",
            "// @Test\n// too slow\n",
        ] {
            let class = format!("class ATest {{\n@Test void a() {{ }}\n{off}void testB() {{ }}\n}}");
            assert_eq!(f(&class), 0, "{off}");
        }
        for on in ["// @Testing\n", "// needs @Test\n", "// @Test\nint x\n"] {
            let class = format!("class ATest {{\n{on}void testB() {{ }}\n}}");
            assert_eq!(f(&class), 1, "{on}");
        }
        // no JUnit 4 or later, a class that may be a TestCase, and one that is turned off
        assert_eq!(found(class), []);
        assert_eq!(found(&format!("import junit.framework.*\n{class}")), []);
        let extends = class.replace("class A", "class A extends B");
        assert_eq!(found(&format!("import org.junit.Test\n{extends}")), []);
        assert_eq!(found(&format!("import org.junit.*\n@Ignore {class}")), []);
    }
}
