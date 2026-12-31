//! End-to-end tests against the built binary.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const UGLY: &str = "class A {\ndef f() {\nprintln 'x'   \n}\n}\n";
const PRETTY: &str = "class A {\n    def f() {\n        println 'x'\n    }\n}\n";

/// The groovyfmt binary: GROOVYFMT_TEST_BIN when set (test binaries copied to another
/// machine, such as a Windows one, where the build's path doesn't exist), else cargo's.
fn bin() -> String {
    std::env::var("GROOVYFMT_TEST_BIN").unwrap_or_else(|_| env!("CARGO_BIN_EXE_groovyfmt").into())
}

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let p = std::env::temp_dir().join(format!("groovyfmt-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        // a repository of its own: project-root discovery stops here, never reaching
        // another test's files through whatever is above the temp dir
        std::fs::create_dir_all(p.join(".git")).unwrap();
        Dir(p)
    }
    fn write(&self, rel: &str, text: &str) -> PathBuf {
        let p = self.0.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, text).unwrap();
        p
    }
    fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.0.join(rel)).unwrap()
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(dir: &Path, args: &[&str], stdin: Option<&str>) -> Output {
    let mut cmd = Command::new(bin());
    cmd.args(args)
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().unwrap();
    // A child that exits early (a bad argument) closes its stdin before the write
    // finishes; that's fine, its exit status and stderr are what the tests check.
    if let Err(e) = child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.unwrap_or("").as_bytes())
        && e.kind() != std::io::ErrorKind::BrokenPipe
    {
        panic!("writing the child's stdin: {e}");
    }
    child.wait_with_output().unwrap()
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

#[test]
fn version_and_help() {
    let d = Dir::new("version");
    let v = run(&d.0, &["--version"], None);
    assert!(v.status.success());
    assert_eq!(
        stdout(&v),
        format!("groovyfmt {}\n", env!("CARGO_PKG_VERSION"))
    );
    let h = run(&d.0, &["--help"], None);
    assert!(h.status.success() && stdout(&h).contains("Usage: groovyfmt"));
}

#[test]
fn check_then_write_then_check() {
    let d = Dir::new("write");
    d.write("src/A.groovy", UGLY);
    d.write("build.gradle", "plugins {\n  id 'java'\n}\n");
    let c = run(&d.0, &["--check"], None);
    assert_eq!(c.status.code(), Some(1));
    assert_eq!(
        stdout(&c),
        "build.gradle\nsrc/A.groovy\n",
        "sorted, no ./ prefix"
    );
    assert_eq!(d.read("src/A.groovy"), UGLY, "--check must not write");

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let p = d.0.join("src/A.groovy");
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o640)).unwrap();
    }
    let w = run(&d.0, &[], None);
    assert_eq!(w.status.code(), Some(0), "{}", stderr(&w));
    assert_eq!(d.read("src/A.groovy"), PRETTY);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(d.0.join("src/A.groovy"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(
            mode & 0o777,
            0o640,
            "permissions kept across the atomic rewrite"
        );
    }
    let leftovers: Vec<_> = std::fs::read_dir(d.0.join("src"))
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains(".groovyfmt-"))
        .collect();
    assert!(leftovers.is_empty(), "no temp files left behind");
    assert_eq!(d.read("build.gradle"), "plugins {\n    id 'java'\n}\n");
    assert_eq!(run(&d.0, &["--check"], None).status.code(), Some(0));
}

#[test]
fn skips_build_and_hidden_dirs_but_not_explicit_files() {
    let d = Dir::new("skip");
    // a Gradle project, where `build` is output (`Dir` makes every test dir a repository)
    d.write("build.gradle", "plugins {\n    id 'java'\n}\n");
    d.write("build/gen/G.groovy", UGLY);
    d.write(".hidden/H.groovy", UGLY);
    d.write("node_modules/x/N.groovy", UGLY);
    d.write("notes.txt", "not groovy");
    assert_eq!(run(&d.0, &["--check"], None).status.code(), Some(0));
    let explicit = run(&d.0, &["--check", "build/gen/G.groovy"], None);
    assert_eq!(explicit.status.code(), Some(1));
}

/// #202: pipelines in hidden CI directories are walked; VCS, tool and cache dirs are not.
#[test]
fn walks_hidden_ci_dirs_but_not_tool_dirs() {
    let d = Dir::new("cidirs");
    for f in [
        ".jenkins/ci.jenkins",
        ".ci/jenkins/Pipeline.groovy",
        ".github/scripts/release.groovy",
        ".git/hooks/H.groovy",
        ".gradle/8.5/init.gradle",
        ".idea/X.groovy",
        ".m2/repository/Y.groovy",
    ] {
        d.write(f, UGLY);
    }
    let o = run(&d.0, &["--check", "-v"], None);
    assert_eq!(
        stdout(&o),
        ".ci/jenkins/Pipeline.groovy\n.github/scripts/release.groovy\n.jenkins/ci.jenkins\n"
    );
    for skipped in [".git", ".gradle", ".idea", ".m2"] {
        assert!(
            stderr(&o).contains(&format!("skipped dir {skipped}: hidden\n")),
            "{}",
            stderr(&o)
        );
    }
}

/// #202: --strict fails when nothing was checked, so a CI job can't pass on no files.
#[test]
fn strict_fails_when_no_groovy_file_is_found() {
    let d = Dir::new("strict-none");
    d.write(".idea/X.groovy", UGLY);
    d.write("notes.txt", "x");
    for mode in [&["--check"][..], &["--lint"], &["--syntax"], &[]] {
        let plain = run(&d.0, mode, None);
        assert_eq!(plain.status.code(), Some(0), "{mode:?}");
        let args: Vec<&str> = mode.iter().copied().chain(["--strict"]).collect();
        let strict = run(&d.0, &args, None);
        assert_eq!(strict.status.code(), Some(1), "{mode:?}");
        assert!(
            stderr(&strict).contains("no Groovy files found"),
            "{mode:?}: {}",
            stderr(&strict)
        );
    }
    d.write("A.groovy", PRETTY);
    assert_eq!(
        run(&d.0, &["--check", "--strict"], None).status.code(),
        Some(0)
    );
}

#[test]
fn named_files_that_are_not_groovy_are_skipped() {
    let d = Dir::new("named");
    // parses as nested labels: formatting would take the Makefile's tab away
    let (make, yml) = ("build:\n\tcargo build\n", "a:\n  b: 1\n");
    d.write("Makefile", make);
    d.write("x.yml", yml);
    d.write("A.groovy", UGLY);
    d.write("Jenkinsfile.release", UGLY);
    d.write("deploy.jenkinsfile", UGLY);
    d.write("tool", &format!("#!/usr/bin/env groovy\n{UGLY}"));
    let all = [
        "Makefile",
        "x.yml",
        "A.groovy",
        "Jenkinsfile.release",
        "deploy.jenkinsfile",
        "tool",
    ];
    let json: Vec<&str> = ["--check", "--output-format", "json"]
        .into_iter()
        .chain(all)
        .collect();
    let s = stdout(&run(&d.0, &json, None));
    for f in ["Makefile", "x.yml"] {
        let skip = format!(
            r#"{{"path":"{f}","status":"skipped","skip_reason":"not a Groovy file","diagnostics":[]}}"#
        );
        assert!(s.contains(&skip), "{s}");
    }
    assert!(s.contains(r#""would_reformat":4,"#), "{s}");

    let w = run(&d.0, &all, None);
    assert_eq!(w.status.code(), Some(0));
    assert!(
        stderr(&w).contains("reformatted 4 of 6 files, 2 skipped"),
        "{}",
        stderr(&w)
    );
    assert_eq!(
        (d.read("Makefile"), d.read("x.yml")),
        (make.into(), yml.into())
    );
    for f in ["A.groovy", "Jenkinsfile.release", "deploy.jenkinsfile"] {
        assert_eq!(d.read(f), PRETTY, "{f}");
    }
    assert_eq!(d.read("tool"), format!("#!/usr/bin/env groovy\n{PRETTY}"));
    let v = run(&d.0, &["-v", "Makefile"], None);
    assert!(
        stderr(&v).contains("skipped Makefile: not a Groovy file"),
        "{}",
        stderr(&v)
    );
    let strict = run(&d.0, &["--check", "--strict", "x.yml"], None);
    assert_eq!(strict.status.code(), Some(1));

    // opted in, as before
    assert_eq!(
        run(&d.0, &["--force", "Makefile"], None).status.code(),
        Some(0)
    );
    assert_eq!(d.read("Makefile"), "build:\ncargo build\n");
}

/// Patterns that take all the work there is for a file must not cost it a fix, although the
/// rule with the fix has a filter that is then too much to ask in the first lint.
#[test]
fn a_pattern_that_is_cut_costs_no_fix() {
    let d = Dir::new("cutfix");
    let src = format!(
        "class A {{\n  int a = 1;\n  // {}\n  int b = 2;;\n}}\n",
        "y".repeat(60_000)
    );
    // each half as much as the one before: what is left is less than the filter needs
    let halves = [3_000; 4].into_iter().chain((1..12).map(|i| 3_000 >> i));
    let halves: String = halves
        .map(|n| format!("{{ regex = 'x.{{{n}}}z' }}, "))
        .collect();
    let filter = format!(
        "{{ applyToClassNames = '{}A' }}",
        "longname,".repeat(50_000)
    );
    let mut fixed = Vec::new();
    for rule in ["", &format!("IllegalRegex = [{halves}]\n")] {
        let f = d.write("A.groovy", &src);
        d.write(
            ".groovyfmt.toml",
            &format!("[lint]\n{rule}UnnecessarySemicolon = {filter}\n"),
        );
        let o = run(&d.0, &["--lint", "A.groovy"], None);
        let cut = stdout(&o).contains("too much work");
        assert_eq!(cut, !rule.is_empty(), "{}{}", stdout(&o), stderr(&o));
        let filter_cut = stdout(&o).contains("UnnecessarySemicolon: the patterns");
        assert_eq!(filter_cut, !rule.is_empty(), "{}", stdout(&o));
        run(&d.0, &["--lint", "--fix", "A.groovy"], None);
        fixed.push(std::fs::read_to_string(&f).unwrap());
    }
    assert_eq!(fixed[0], src.replace(";;", "").replace(';', ""));
    assert_eq!(fixed[0], fixed[1]);
}

#[test]
fn unparseable_files_are_left_alone() {
    let d = Dir::new("broken");
    d.write("Broken.groovy", "def x = {\n");
    let w = run(&d.0, &["-v"], None);
    assert_eq!(w.status.code(), Some(0));
    assert_eq!(d.read("Broken.groovy"), "def x = {\n");
    assert!(stderr(&w).contains("skipped") && stderr(&w).contains("parse error"));
}

/// (#411) 64 KB of these kept the parser busy for minutes.
#[test]
fn a_file_of_endless_errors_is_skipped_in_every_mode() {
    let d = Dir::new("endless");
    let files = [
        ("Minus.groovy", "}-".repeat(32_768)),
        ("Not.groovy", "{!}".repeat(21_845)),
    ];
    for (name, src) in &files {
        d.write(name, src);
    }
    d.write("Ok.groovy", PRETTY);
    let modes = [
        &["-v"][..],
        &["-v", "--check"],
        &["-v", "--lint"],
        &["-v", "--lint", "--fix"],
        &["--syntax"],
    ];
    for mode in modes {
        let o = run(&d.0, mode, None);
        let said = stdout(&o) + &stderr(&o);
        for (name, src) in &files {
            let at = format!("{name}:1:1: could not parse: too much work for a file of its size");
            assert!(said.contains(&at), "{mode:?}: {said}");
            assert!(d.read(name) == *src, "{mode:?} changed {name}");
        }
        assert!(!said.contains("Ok.groovy"), "{mode:?}: {said}");
    }
    let o = run(&d.0, &["--stdin"], Some(&files[0].1));
    assert_eq!((o.status.code(), stdout(&o)), (Some(2), String::new()));
}

#[test]
fn deeply_nested_gstrings_do_not_overflow_the_stack() {
    // the scanner's `pipeline { … }` lookahead recursed once per `${`
    let d = Dir::new("nested-gstrings");
    d.write(
        "Deep.groovy",
        &format!("pipeline {{ x = \"{}\n", "${\"".repeat(100_000)),
    );
    let o = run(&d.0, &["--check"], None);
    assert!(
        matches!(o.status.code(), Some(0 | 1)),
        "{:?}: {}",
        o.status,
        stderr(&o)
    );
}

#[test]
fn strict_fails_on_skipped_files_and_lists_them() {
    let d = Dir::new("strict");
    d.write("Broken.groovy", "def x = {\n");
    d.write("Ok.groovy", PRETTY);
    for mode in [&["--check"][..], &["--lint"], &[]] {
        let plain = run(&d.0, mode, None);
        assert_eq!(plain.status.code(), Some(0), "{mode:?}");
        assert!(!stderr(&plain).contains("Broken.groovy: parse error"));
        let args: Vec<&str> = mode.iter().copied().chain(["--strict"]).collect();
        let strict = run(&d.0, &args, None);
        assert_eq!(strict.status.code(), Some(1), "{mode:?}");
        assert!(
            stderr(&strict).contains("skipped Broken.groovy: parse error"),
            "{mode:?}: {}",
            stderr(&strict)
        );
    }
    std::fs::remove_file(d.0.join("Broken.groovy")).unwrap();
    assert_eq!(
        run(&d.0, &["--check", "--strict"], None).status.code(),
        Some(0)
    );
}

/// Hubitat `#include ns.Library` lines (expanded by the hub, rejected by Groovy) are kept
/// byte for byte and the rest of the file is formatted and linted (#115).
#[test]
fn hubitat_include_lines_are_kept_as_written() {
    let d = Dir::new("hubitat");
    let src = "#include ShellyUSA.ShellyUSA_Driver_Library\nimport groovy.transform.Field\n#include kurtsanders.AWSLibrary\n@Field int n = 1\nmetadata {\ndefinition(name: 'X', namespace: 'y') {\ncapability 'Switch'\n}\n}\n\ndef on() {\nsendEvent(name: 'switch', value: 'on')\n}\n#include esphome.espHomeApiHelper\n";
    let pretty = "#include ShellyUSA.ShellyUSA_Driver_Library\nimport groovy.transform.Field\n#include kurtsanders.AWSLibrary\n@Field int n = 1\nmetadata {\n    definition(name: 'X', namespace: 'y') {\n        capability 'Switch'\n    }\n}\n\ndef on() {\n    sendEvent(name: 'switch', value: 'on')\n}\n#include esphome.espHomeApiHelper\n";
    d.write("Driver.groovy", src);
    assert_eq!(
        run(&d.0, &["--check", "--strict"], None).status.code(),
        Some(1)
    );
    let w = run(&d.0, &["--strict"], None);
    assert_eq!(w.status.code(), Some(0), "{}", stderr(&w));
    assert_eq!(d.read("Driver.groovy"), pretty);
    assert_eq!(
        run(&d.0, &["--check", "--strict"], None).status.code(),
        Some(0)
    );
    let l = run(&d.0, &["--lint", "--strict"], None);
    assert_eq!(l.status.code(), Some(0), "{}{}", stdout(&l), stderr(&l));
    assert_eq!(stdout(&l), "");
}

#[test]
fn groovy24_empty_elements_are_kept_as_written_and_linted() {
    let d = Dir::new("empty-element");
    let src = "def f() {\nfoo(a,,b)\nfoo(a , , b)\ndef l = [\"off\", \"cool\", , \"heat\"]\ndef m = [a: 1,, b: 2]\nbar(first_argument, second_argument,, third_argument)\n}\n";
    let pretty = "def f() {\n    foo(a,,b)\n    foo(a , , b)\n    def l = [\"off\", \"cool\", , \"heat\"]\n    def m = [a: 1,, b: 2]\n    bar(first_argument, second_argument,, third_argument)\n}\n";
    // `normalize_spacing` and wrapping leave the empty slot alone too
    d.write(
        ".groovyfmt.toml",
        "normalize_spacing = true\nmax_line_length = 40\n",
    );
    d.write("Driver.groovy", src);
    let w = run(&d.0, &["--strict"], None);
    assert_eq!(w.status.code(), Some(0), "{}", stderr(&w));
    let out = d.read("Driver.groovy");
    assert_eq!(out, pretty.replace("foo(a , ,", "foo(a, ,"));
    assert_eq!(
        run(&d.0, &["--check", "--strict"], None).status.code(),
        Some(0)
    );
    d.write(".groovyfmt.toml", "");
    d.write("Driver.groovy", src);
    assert_eq!(run(&d.0, &["--strict"], None).status.code(), Some(0));
    assert_eq!(d.read("Driver.groovy"), pretty);

    let l = run(&d.0, &["--lint"], None);
    assert_eq!(l.status.code(), Some(1));
    let text = stdout(&l);
    let found: Vec<&str> = text
        .lines()
        .filter(|s| s.contains("Groovy24EmptyElement"))
        .map(|s| s.split(": ").next().unwrap_or(""))
        .collect();
    assert_eq!(
        found,
        [
            "Driver.groovy:2:11",
            "Driver.groovy:3:13",
            "Driver.groovy:4:29",
            "Driver.groovy:5:19",
            "Driver.groovy:6:41"
        ],
        "{text}"
    );
    assert!(text.contains("Driver.groovy:2:11: Groovy24EmptyElement: An empty argument"));
    d.write(".groovyfmt.toml", "[lint]\nGroovy24EmptyElement = false\n");
    assert!(!stdout(&run(&d.0, &["--lint"], None)).contains("Groovy24EmptyElement"));
    let e = run(&d.0, &["--explain", "Groovy24EmptyElement"], None);
    assert_eq!(e.status.code(), Some(0), "{}", stderr(&e));
    assert!(stdout(&e).contains("Groovy 2.4"), "{}", stdout(&e));
}

/// #207: a predicate call nested in a then: block is reported like a comparison; calls run
/// for what they do, assertion chains and checks Spock asserts are not.
#[test]
fn spock_unasserted_predicate_calls() {
    let d = Dir::new("spock-predicate");
    d.write(
        "ResultSpec.groovy",
        "class ResultSpec extends Specification {
    def 'parses'() {
        when:
        def r = parse(input)

        then:
        if (valid) {
            r.items.contains(42)
        }
        r.items.each {
            !it.isEmpty()
            seen.add(it)
            cache.put(it, 1)
            assertThat(it).startsWith('a')
        }
        with(r) {
            if (valid) {
                items.contains(42)
            }
        }
        verifyAll {
            if (valid) {
                r.items.contains(42)
            }
        }
    }
}
",
    );
    let l = run(&d.0, &["--lint"], None);
    let text = stdout(&l);
    let found: Vec<&str> = text
        .lines()
        .filter(|s| s.contains("SpockUnassertedCondition"))
        .map(|s| s.split(": ").next().unwrap_or(""))
        .collect();
    assert_eq!(
        found,
        ["ResultSpec.groovy:8:13", "ResultSpec.groovy:11:13"],
        "{text}"
    );
}

/// #212: a nested property read in a then: block, and `<<` on a local String.
#[test]
fn spock_property_read_and_string_left_shift() {
    let d = Dir::new("issue-212");
    d.write(
        "SnapshotSpec.groovy",
        "class SnapshotSpec extends Specification {
    def 'c'() {
        when:
        def snapshots = f()

        then:
        snapshots.size() == 2
        snapshots[0].initial
        [1].each {
            snapshots[0].terminal
            !snapshots[1].initial
            snapshots.last().ok
        }
    }

    void check(names) {
        def notFound = ''
        for (name in names) {
            if (!name) {
                notFound << \"missing: $name\"
            }
        }
        def found = new StringBuilder()
        names.each { found << it }
        if (notFound) {
            throw new IllegalStateException(notFound)
        }
    }
}
",
    );
    let text = stdout(&run(&d.0, &["--lint"], None));
    let found: Vec<String> = text
        .lines()
        .filter(|s| {
            s.contains("SpockUnassertedCondition") || s.contains("StringLeftShiftDiscarded")
        })
        .map(|s| s.split(": ").take(2).collect::<Vec<_>>().join(" "))
        .collect();
    assert_eq!(
        found,
        [
            "SnapshotSpec.groovy:10:13 SpockUnassertedCondition",
            "SnapshotSpec.groovy:11:13 SpockUnassertedCondition",
            "SnapshotSpec.groovy:20:17 StringLeftShiftDiscarded",
        ],
        "{text}"
    );
    let rules = stdout(&run(&d.0, &["--rules"], None));
    assert!(rules.contains("StringLeftShiftDiscarded"), "{rules}");
}

/// #218, as seen with Spock 2.4: what a with { } holds is asserted, but not what a .each { }
/// in it holds; Groovy's `it.with { }` in a .each { } drops its conditions too.
#[test]
fn spock_unasserted_with_and_each() {
    let d = Dir::new("spock-with-each");
    d.write(
        "WithSpec.groovy",
        "class WithSpec extends Specification {
    def 'w'() {
        when:
        def x = f()

        then:
        x.with {
            a == 1
            if (b) {
                a == 2
            }
            items.each {
                it == 5
            }
        }
        x.items.each {
            it.with {
                a == 2
            }
            it.startsWith \"y\"
            with(it) {
                a == 2
            }
        }
    }
}
",
    );
    let text = stdout(&run(&d.0, &["--lint"], None));
    let found: Vec<&str> = text
        .lines()
        .filter(|s| s.contains("SpockUnassertedCondition"))
        .map(|s| s.split(": ").next().unwrap_or(""))
        .collect();
    assert_eq!(
        found,
        [
            "WithSpec.groovy:13:17",
            "WithSpec.groovy:18:17",
            "WithSpec.groovy:20:13"
        ],
        "{text}"
    );
}

/// #218: Gradle 9.0 removed the plugin conventions, so `sourceCompatibility = 11` at the top
/// level fails there; reported only under a wrapper pinning 9 or later.
#[test]
fn gradle_removed_conventions_follow_the_wrapper() {
    let src = "apply plugin: 'application'\nsourceCompatibility = 11\nmainClassName = 'a.B'\njava { targetCompatibility = 11 }\napplication { applicationName = 'x' }\n";
    let wrapper = |v: &str| {
        format!("distributionUrl=https\\://services.gradle.org/distributions/gradle-{v}-bin.zip\n")
    };
    let hits = |v: &str| {
        let d = project(
            &format!("gradle-conventions-{v}"),
            &[
                ("build.gradle", src),
                ("gradle/wrapper/gradle-wrapper.properties", &wrapper(v)),
            ],
        );
        let text = stdout(&run(&d.0, &["--lint"], None));
        text.lines()
            .filter(|l| l.contains("GradleRemovedApi"))
            .map(|l| l.split(": ").next().unwrap_or("").to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(hits("9.0.0"), ["build.gradle:2:1", "build.gradle:3:1"]);
    assert_eq!(hits("8.14.4"), Vec::<String>::new());
}

/// #245: Gradle 9.0's Groovy 4 moved XmlSlurper out of groovy.util; `--fix` adds the import
/// under a 9.x wrapper (a buildSrc script finds the build's), and leaves a 8.x build alone.
#[test]
fn gradle_groovy4_moved_classes_fix_follows_the_wrapper() {
    let src = "plugins { id 'groovy' }\ndef p = new XmlSlurper()\nprintln new XmlSlurper().parseText('<a/>')\n";
    let wrapper = |v: &str| {
        format!("distributionUrl=https\\://services.gradle.org/distributions/gradle-{v}-bin.zip\n")
    };
    let fixed = |v: &str| {
        let d = project(
            &format!("gradle-groovy4-{v}"),
            &[
                ("buildSrc/build.gradle", src),
                ("settings.gradle", "rootProject.name = 'a'\n"),
                ("gradle/wrapper/gradle-wrapper.properties", &wrapper(v)),
            ],
        );
        let o = run(&d.0, &["--lint", "--fix"], None);
        (stdout(&o) + &stderr(&o), d.read("buildSrc/build.gradle"))
    };
    let (out, text) = fixed("9.9.1");
    assert!(out.contains("fixed 2 violations"), "{out}");
    assert_eq!(text, format!("import groovy.xml.XmlSlurper\n{src}"));
    assert_eq!(fixed("8.14.4").1, src);
}

const BROKEN_AT: &str =
    "Broken.groovy:1:10: could not parse: expected `}` to close the `{` on line 1\n";

#[test]
fn syntax_mode_reports_where_parsing_failed() {
    let d = Dir::new("syntax");
    d.write("Ok.groovy", PRETTY);
    let o = run(&d.0, &["--syntax"], None);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert_eq!(
        (stdout(&o), stderr(&o)),
        ("".into(), "could not parse 0 of 1 files\n".into())
    );

    d.write("Broken.groovy", "def x = {\n");
    let o = run(&d.0, &["--syntax"], None);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(stdout(&o), BROKEN_AT);
    assert_eq!(stderr(&o), "could not parse 1 of 2 files\n");
    let g = run(&d.0, &["--syntax", "--output-format", "github"], None);
    assert_eq!(g.status.code(), Some(1));
    assert_eq!(
        stdout(&g),
        "::warning file=Broken.groovy,line=1,col=10,title=could not parse::expected `}` to close the `{` on line 1\n"
    );
    assert_eq!(d.read("Broken.groovy"), "def x = {\n", "never writes");

    // at most ten places per file, then a count of the rest
    let many: String = (0..12).map(|i| format!("def f{i}() {{ x = }}\n")).collect();
    d.write("many/M.groovy", &many);
    let o = run(&d.0, &["--syntax", "many"], None);
    assert_eq!(o.status.code(), Some(1));
    let lines: Vec<String> = stdout(&o).lines().map(String::from).collect();
    assert_eq!(lines.len(), 11, "{lines:?}");
    assert_eq!(
        lines[0],
        "many/M.groovy:1:14: could not parse: unexpected `=` in a block"
    );
    assert_eq!(
        lines[10],
        "many/M.groovy: 2 more places groovyfmt could not parse"
    );

    for (args, msg) in [
        (&["--syntax", "--check"][..], "can't be combined"),
        (
            &["--syntax", "nope.groovy"],
            "nope.groovy: no such file or directory",
        ),
    ] {
        let o = run(&d.0, args, None);
        assert_eq!(o.status.code(), Some(2), "{args:?}");
        assert!(stderr(&o).contains(msg), "{args:?}: {}", stderr(&o));
    }
}

#[test]
fn skipped_files_show_where_parsing_failed() {
    let d = Dir::new("syntaxskip");
    d.write("Broken.groovy", "def x = {\n");
    for mode in [&["--check"][..], &["--lint"], &[]] {
        for flag in ["-v", "--strict"] {
            let args: Vec<&str> = mode.iter().copied().chain([flag]).collect();
            let o = run(&d.0, &args, None);
            assert!(
                stderr(&o).contains(&format!("skipped Broken.groovy: parse error\n{BROKEN_AT}")),
                "{args:?}: {}",
                stderr(&o)
            );
        }
        let plain = run(&d.0, mode, None);
        assert!(!stderr(&plain).contains("could not parse"), "{mode:?}");
    }
    let o = run(&d.0, &["--stdin"], Some("def x = {\n"));
    assert_eq!(o.status.code(), Some(2));
    assert_eq!(stdout(&o), "");
    assert_eq!(
        stderr(&o),
        "groovyfmt: <stdin>: not formatted: parse error\n<stdin>:1:10: could not parse: expected `}` to close the `{` on line 1\n"
    );
    let args = [
        "--stdin",
        "--stdin-filepath",
        "a:b.groovy",
        "--output-format",
        "github",
    ];
    let o = run(&d.0, &args, Some("def x = {\n"));
    assert_eq!(o.status.code(), Some(2));
    assert_eq!(
        stderr(&o),
        "::error file=a%3Ab.groovy::Not formatted: parse error\n::warning file=a%3Ab.groovy,line=1,col=10,title=could not parse::expected `}` to close the `{` on line 1\n"
    );
}

/// #241: a line ending in `A.<T>` is reported and its file left as it is.
#[test]
fn type_arguments_ending_a_line_are_reported_and_not_formatted() {
    let d = Dir::new("splittype");
    let src =
        "androidx {\n    type = LibraryType.<LIBRARY_TYPE>\n    inceptionYear = \"<YEAR>\"\n}\n";
    d.write("build.gradle", src);
    let o = run(&d.0, &["--syntax", "build.gradle"], None);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(
        stdout(&o),
        "build.gradle:2:24: could not parse: a `.<Type>` must have its name on the same line, `A.<T>name`: the line ends after the type arguments\n"
    );
    let o = run(&d.0, &["-v", "build.gradle"], None);
    assert!(
        stderr(&o).contains("skipped build.gradle: parse error\n"),
        "{}",
        stderr(&o)
    );
    assert_eq!(d.read("build.gradle"), src);
}

#[cfg(unix)]
#[test]
fn syntax_messages_escape_names_and_quoted_source() {
    let d = Dir::new("syntaxesc");
    d.write("x##[error]\x1b[31m.groovy", "f(a b '##[e]\x07')\n");
    let o = run(&d.0, &["--syntax"], None);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(
        stdout(&o),
        "x##\\[error]\\u{1b}[31m.groovy:1:7: could not parse: unexpected `'##\\[e]\\u{7}'` in an argument list\n"
    );
    let g = run(&d.0, &["--syntax", "--output-format", "github"], None);
    assert!(
        stdout(&g)
            .lines()
            .all(|l| !l.contains("##[") && !l.contains('\x1b')),
        "{}",
        stdout(&g)
    );
    assert!(
        stdout(&g).starts_with("::warning file=x##\\[error]"),
        "{}",
        stdout(&g)
    );
}

const LINTED: &str = "import a.b.Unused\ndef a = 1;\n";

/// A, Broken and Ugly: lint violations, a parse error, and a file to format.
fn json_dir(name: &str) -> Dir {
    let d = Dir::new(name);
    d.write("A.groovy", LINTED);
    d.write("Broken.groovy", "def x = {\n");
    d.write("Ugly.groovy", UGLY);
    d
}

const JSON_A: &str = r#"{"path":"A.groovy","status":"unchanged","skip_reason":null,"diagnostics":[{"rule":"UnusedImport","severity":"warning","message":"The [a.b.Unused] import is never referenced","line":1,"column":1,"end_line":1,"end_column":18,"fixable":true},{"rule":"UnnecessarySemicolon","severity":"warning","message":"Semicolons as line endings can be removed safely","line":2,"column":10,"end_line":2,"end_column":11,"fixable":true}]}"#;
const JSON_BROKEN: &str = r#"{"path":"Broken.groovy","status":"skipped","skip_reason":"parse error","diagnostics":[{"rule":"ParseError","severity":"warning","message":"expected `}` to close the `{` on line 1","line":1,"column":10,"end_line":1,"end_column":10,"fixable":false}]}"#;

fn json_file(path: &str, status: &str) -> String {
    format!(r#"{{"path":"{path}","status":"{status}","skip_reason":null,"diagnostics":[]}}"#)
}

fn json_doc(files: &[&str], summary: &str) -> String {
    format!(
        "{{\"version\":1,\"files\":[\n{}\n],\"summary\":{{{summary}}}}}\n",
        files.join(",\n")
    )
}

#[test]
fn json_output_is_one_document_on_stdout() {
    let d = json_dir("json");
    let o = run(&d.0, &["--lint", "--output-format", "json"], None);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(stderr(&o), "", "no summary line");
    assert_eq!(
        stdout(&o),
        json_doc(
            &[JSON_A, JSON_BROKEN, &json_file("Ugly.groovy", "unchanged")],
            r#""files":3,"unchanged":2,"would_reformat":0,"reformatted":0,"fixed":0,"skipped":1,"errors":0,"diagnostics":3"#
        )
    );

    let o = run(&d.0, &["--check", "--output-format=json"], None);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(stderr(&o), "");
    let unchanged_a = json_file("A.groovy", "unchanged");
    assert_eq!(
        stdout(&o),
        json_doc(
            &[
                &unchanged_a,
                JSON_BROKEN,
                &json_file("Ugly.groovy", "would_reformat")
            ],
            r#""files":3,"unchanged":1,"would_reformat":1,"reformatted":0,"fixed":0,"skipped":1,"errors":0,"diagnostics":1"#
        )
    );
    assert_eq!(d.read("Ugly.groovy"), UGLY);

    let o = run(&d.0, &["--syntax", "--output-format", "json"], None);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(
        stdout(&o),
        json_doc(
            &[
                &unchanged_a,
                JSON_BROKEN,
                &json_file("Ugly.groovy", "unchanged")
            ],
            r#""files":3,"unchanged":2,"would_reformat":0,"reformatted":0,"fixed":0,"skipped":1,"errors":0,"diagnostics":1"#
        )
    );

    let o = run(&d.0, &["--output-format", "json", "-v"], None);
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(
        stderr(&o),
        "skipped dir .git: hidden\nconfig: none found, using defaults\n",
        "-v keeps its config lines on stderr"
    );
    assert_eq!(
        stdout(&o),
        json_doc(
            &[
                &unchanged_a,
                JSON_BROKEN,
                &json_file("Ugly.groovy", "reformatted")
            ],
            r#""files":3,"unchanged":1,"would_reformat":0,"reformatted":1,"fixed":0,"skipped":1,"errors":0,"diagnostics":1"#
        )
    );
    assert_eq!(d.read("Ugly.groovy"), PRETTY);

    // no files: still a document
    let e = Dir::new("jsonempty");
    let o = run(&e.0, &["--check", "--output-format", "json"], None);
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(
        stdout(&o),
        "{\"version\":1,\"files\":[\n],\"summary\":{\"files\":0,\"unchanged\":0,\"would_reformat\":0,\"reformatted\":0,\"fixed\":0,\"skipped\":0,\"errors\":0,\"diagnostics\":0}}\n"
    );
}

#[cfg(unix)]
#[test]
fn json_records_unreadable_files_as_errors() {
    use std::os::unix::fs::PermissionsExt;
    let d = Dir::new("jsonerr");
    let p = d.write("Locked.groovy", PRETTY);
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o000)).unwrap();
    // root reads anything; nothing to test then
    if std::fs::read(&p).is_ok() {
        return;
    }
    let o = run(&d.0, &["--lint", "--output-format", "json"], None);
    assert_eq!(o.status.code(), Some(2));
    assert!(stderr(&o).contains("Locked.groovy"), "{}", stderr(&o));
    assert!(
        stdout(&o).contains(
            r#"{"path":"Locked.groovy","status":"error","skip_reason":"Permission denied (os error 13)","diagnostics":[]}"#
        ),
        "{}",
        stdout(&o)
    );
}

#[test]
fn an_excluded_path_under_strict() {
    let d = Dir::new("excluded-strict");
    d.write(".groovyfmt.toml", "exclude = [\"A.groovy\"]\n");
    d.write("A.groovy", "println 1\n");
    let strict = ["--lint", "--strict"];
    let o = run(&d.0, &[&strict[..], &["A.groovy"]].concat(), None);
    assert_eq!(o.status.code(), Some(1));
    let stdin = ["--stdin", "--stdin-filepath", "A.groovy"];
    let o = run(&d.0, &[&strict[..], &stdin].concat(), Some("println 1\n"));
    assert_eq!(o.status.code(), Some(0));
}

#[test]
fn reports_without_a_place_for_a_skipped_file_say_so_on_stderr() {
    let d = Dir::new("skipped-report");
    d.write("A.groovy", "println 1\n");
    std::fs::write(d.0.join("Utf.groovy"), b"\xff\xfe").unwrap();
    for (format, says) in [
        ("sarif", true),
        ("checkstyle", true),
        ("gitlab", true),
        // these list the file
        ("json", false),
        ("html", false),
    ] {
        for mode in ["--lint", "--syntax"] {
            let args = [mode, "--output-format", format];
            let o = run(&d.0, &args, None);
            assert_eq!(o.status.code(), Some(0), "{args:?}");
            let want = "groovyfmt: 1 skipped (the text output with -v shows why)\n";
            assert_eq!(stderr(&o), if says { want } else { "" }, "{args:?}");
            // nothing to say when nothing was skipped
            let o = run(&d.0, &[&args[..], &["A.groovy"]].concat(), None);
            assert_eq!(stderr(&o), "", "{args:?}");
        }
    }
}

#[test]
fn sarif_output_for_lint_and_parse_errors() {
    let d = json_dir("sarif");
    let o = run(&d.0, &["--lint", "--output-format", "sarif"], None);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(
        stderr(&o),
        "groovyfmt: 1 skipped (the text output with -v shows why)\n"
    );
    let s = stdout(&o);
    assert!(
        s.starts_with(r#"{"$schema":"https://json.schemastore.org/sarif-2.1.0.json","version":"2.1.0","runs":[{"tool":{"driver":{"name":"groovyfmt","#),
        "{s}"
    );
    assert!(s.contains(r#"{"id":"UnusedImport","shortDescription":{"text":"import whose name (or alias) never appears in code or as a word in a comment"},"fullDescription":{"text":"An import nothing uses is noise: it suggests a dependency the file doesn't have, and it can hide a rename or a deleted class that would otherwise show up."},"helpUri":"https://github.com/costajohnt/groovyfmt/blob/main/docs/lint.md#rules","defaultConfiguration":{"level":"warning","enabled":true}}"#), "{s}");
    assert!(s.contains(r#""columnKind":"unicodeCodePoints""#), "{s}");
    assert!(s.contains(r#"{"ruleId":"UnusedImport","ruleIndex":0,"level":"warning","message":{"text":"The [a.b.Unused] import is never referenced"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"A.groovy"},"region":{"startLine":1,"startColumn":1,"endLine":1,"endColumn":18}}}],"partialFingerprints":{"groovyfmtLine/v1":""#), "{s}");
    // ParseError comes after every rule in the table
    let parse = format!(
        r#"{{"ruleId":"ParseError","ruleIndex":{},"level":"warning","message":{{"text":"expected `}}` to close the `{{` on line 1"}},"locations":[{{"physicalLocation":{{"artifactLocation":{{"uri":"Broken.groovy"}},"region":{{"startLine":1,"startColumn":10,"endLine":1,"endColumn":10}}}}}}]}}"#,
        groovyfmt::lint::RULES.len()
    );
    assert!(s.contains(&parse), "{s}");
    assert_eq!(s.matches("\"ruleId\"").count(), 3);

    for (args, msg) in [
        (
            &["--check", "--output-format", "sarif"][..],
            "sarif works with --lint and --syntax",
        ),
        (
            &["--output-format", "sarif"],
            "sarif works with --lint and --syntax",
        ),
        (
            &["--stdin", "--output-format", "json"],
            "json works with --check, --lint, --syntax",
        ),
        (&["--rules", "--output-format", "json"], "json works with"),
    ] {
        let o = run(&d.0, args, None);
        assert_eq!(o.status.code(), Some(2), "{args:?}");
        assert_eq!(stdout(&o), "", "{args:?}");
        assert!(stderr(&o).contains(msg), "{args:?}: {}", stderr(&o));
    }
}

#[cfg(unix)]
#[test]
fn json_and_sarif_escape_hostile_names_and_messages() {
    let d = Dir::new("jsonesc");
    // quotes, a backslash, a control character, a legacy workflow command and non-ASCII,
    // in the file name and in the source text a message quotes
    d.write(
        "q\"\\\x01##[e]é.groovy",
        "def m = ['\"##[x]é\x1b': 1, '\"##[x]é\x1b': 2]\n",
    );
    let o = run(&d.0, &["--lint", "--output-format", "json"], None);
    assert_eq!(o.status.code(), Some(1), "{}", stderr(&o));
    let s = stdout(&o);
    // `[` is `[`
    let lb = "\\u005b";
    let path = format!(r#"{{"path":"q\"\\\u0001##{lb}e]é.groovy","status":"unchanged","#);
    assert!(s.contains(&path), "{s}");
    let message =
        format!("\"message\":\"Key `\\\"##{lb}x]é\\u001b` appears more than once in this map\"");
    assert!(s.contains(&message), "{s}");
    let o = run(&d.0, &["--lint", "--output-format", "sarif"], None);
    let s = stdout(&o);
    assert!(
        s.contains(r#""uri":"q%22%5C%01%23%23%5Be%5D%C3%A9.groovy""#),
        "{s}"
    );
    for out in [
        stdout(&o),
        stdout(&run(&d.0, &["--lint", "--output-format", "json"], None)),
    ] {
        assert!(!out.contains("##["), "{out}");
        assert!(!out.chars().any(|c| c.is_control() && c != '\n'), "{out:?}");
    }
}

const FIXABLE: &str = "import a.Used\nimport a.Unused\nimport a.Used\nimport b.C; import b.D\nimport e.F // why\n\nUsed u = new Used();\nprintln u;\n";
const FIXED: &str =
    "import a.Used\nimport b.C; import b.D\nimport e.F // why\n\nUsed u = new Used()\nprintln u\n";

#[test]
fn lint_fix_keeps_static_accessor_imports_used_as_properties() {
    // #181: Alipsa/matrix MatrixDbUtil and GsheetsWriter; only the unused getter goes
    let d = Dir::new("fix-accessor");
    let src = "import static a.U.getSCOPES\nimport static a.U.isACTIVE\nimport static a.U.setURLX\nimport static a.U.getHTTPHost\nimport static a.U.getGone\n\nclass W {\n    def go() {\n        URLX = 'u'\n        def c = { List<String> ctx, String m -> m }\n        [SCOPES, ACTIVE, HTTPHost, c]\n    }\n}\n";
    d.write("A.groovy", src);
    let f = run(&d.0, &["--lint", "--fix"], None);
    assert_eq!(f.status.code(), Some(0), "{}", stderr(&f));
    assert_eq!(
        d.read("A.groovy"),
        src.replace("import static a.U.getGone\n", "")
    );
    assert_eq!(
        stderr(&f),
        "fixed 1 violations in 1 files (UnusedImport 1)\n0 violations in 1 files\n"
    );
}

#[test]
fn lint_fix_keeps_what_would_change_the_program() {
    // #192: whole-corpus audit; each of these runs differently (or not at all) without the
    // line --fix used to remove or rewrite
    let d = Dir::new("fix-192");
    let keep = [
        // hubitat-public Tuya drivers: the `#include`d library uses Cipher
        (
            "Driver.groovy",
            "import javax.crypto.Cipher\nmetadata { definition(name: 'x') {} }\n#include tuya.tuyaProtocols\n",
        ),
        (
            "Uni.groovy",
            "import java.util.concurrent.TimeUnit as Ä\nprintln \"$Ä.SECONDS\"\n",
        ),
        ("Cafe.groovy", "import a.Café\nprintln($/$Café.v/$)\n"),
        (
            "Rt.groovy",
            "import static java.lang.Runtime.getRuntime as getRT\nprintln RT.availableProcessors()\n",
        ),
        (
            "p/Same.groovy",
            "package p\nimport q.A\nimport p.A\nprintln A.v\n",
        ),
        (
            "Dup.groovy",
            "import p.A\nimport q.A\nimport p.A\nprintln A.v\n",
        ),
        (
            "version/build.gradle",
            "def version = '1.0'\nversion version\n",
        ),
        (
            "compile/build.gradle",
            "apply plugin: 'java'\ndef compile(x) { println x }\ndependencies {\n    compile 'a:b:1'\n}\nbuildscript {\n    dependencies {\n        compile 'x:y:1'\n    }\n}\n",
        ),
    ];
    for (f, src) in keep {
        d.write(f, src);
    }
    // the replacement is set, so `compile` would be rewritten if the local `compile`
    // method weren't seen
    d.write(
        "compile/.groovyfmt.toml",
        "[lint]\ngradle_compile_replacement = \"implementation\"\n",
    );
    d.write("Gone.groovy", "import a.B as TU\nprintln \"$T.x\"\n");
    let f = run(&d.0, &["--lint", "--fix"], None);
    assert_eq!(f.status.code(), Some(1), "{}", stderr(&f));
    for (f, src) in keep {
        assert_eq!(d.read(f), src, "{f}");
    }
    assert_eq!(d.read("Gone.groovy"), "println \"$T.x\"\n");
    // still reported, not fixed
    assert!(
        stdout(&f).contains("Driver.groovy:1:1: UnusedImport"),
        "{}",
        stdout(&f)
    );
    assert!(
        stdout(&f).contains("Dup.groovy:3:1: DuplicateImport"),
        "{}",
        stdout(&f)
    );
}

#[test]
fn lint_fix_removes_imports_and_semicolons_and_reports_the_rest() {
    let d = Dir::new("fix");
    d.write("A.groovy", FIXABLE);
    let l = run(&d.0, &["--lint"], None);
    assert_eq!(l.status.code(), Some(1));
    assert_eq!(
        stdout(&l),
        "A.groovy:2:1: UnusedImport: The [a.Unused] import is never referenced (fixable)\n\
         A.groovy:3:1: DuplicateImport: Duplicate import: import a.Used (fixable)\n\
         A.groovy:4:1: UnusedImport: The [b.C] import is never referenced\n\
         A.groovy:4:13: UnusedImport: The [b.D] import is never referenced\n\
         A.groovy:5:1: UnusedImport: The [e.F] import is never referenced\n\
         A.groovy:7:20: UnnecessarySemicolon: Semicolons as line endings can be removed safely (fixable)\n\
         A.groovy:8:10: UnnecessarySemicolon: Semicolons as line endings can be removed safely (fixable)\n"
    );
    assert_eq!(d.read("A.groovy"), FIXABLE, "plain --lint never writes");

    let f = run(&d.0, &["--lint", "--fix"], None);
    assert_eq!(f.status.code(), Some(1), "violations remain");
    assert_eq!(d.read("A.groovy"), FIXED);
    assert_eq!(
        stdout(&f),
        "A.groovy:2:1: UnusedImport: The [b.C] import is never referenced\n\
         A.groovy:2:13: UnusedImport: The [b.D] import is never referenced\n\
         A.groovy:3:1: UnusedImport: The [e.F] import is never referenced\n"
    );
    assert_eq!(
        stderr(&f),
        "fixed 4 violations in 1 files (DuplicateImport 1, UnnecessarySemicolon 2, UnusedImport 1)\n\
         3 violations in 1 files (UnusedImport 3)\n"
    );
    // a second run changes nothing
    let again = run(&d.0, &["--lint", "--fix"], None);
    assert_eq!(again.status.code(), Some(1));
    assert_eq!(d.read("A.groovy"), FIXED);
    assert!(
        stderr(&again).starts_with("fixed 0 violations in 0 files\n"),
        "{}",
        stderr(&again)
    );

    // nothing left: exit 0; a disabled rule is neither fixed nor reported
    d.write("B.groovy", "x = 1;\n");
    d.write(".groovyfmt.toml", "[lint]\nUnusedImport = false\n");
    let o = run(&d.0, &["--lint", "--fix", "B.groovy", "A.groovy"], None);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert_eq!(d.read("B.groovy"), "x = 1\n");
    assert_eq!(d.read("A.groovy"), FIXED);

    // a file that doesn't parse is never touched
    d.write("Broken.groovy", "import a.B;\ndef x = {\n");
    let o = run(&d.0, &["--lint", "--fix", "Broken.groovy"], None);
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(d.read("Broken.groovy"), "import a.B;\ndef x = {\n");

    for args in [
        &["--fix"][..],
        &["--check", "--fix"],
        &["--syntax", "--fix"],
    ] {
        let o = run(&d.0, args, None);
        assert_eq!(o.status.code(), Some(2), "{args:?}");
        assert!(stderr(&o).contains("--fix needs --lint"), "{args:?}");
    }
}

#[test]
fn lint_fix_json_reports_fixed_files() {
    let d = Dir::new("fixjson");
    d.write("A.groovy", FIXABLE);
    d.write("Clean.groovy", "x = 1\n");
    let o = run(&d.0, &["--lint", "--fix", "--output-format", "json"], None);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(stderr(&o), "");
    let s = stdout(&o);
    assert!(
        s.contains(r#"{"path":"A.groovy","status":"fixed","skip_reason":null,"diagnostics":[{"rule":"UnusedImport","severity":"warning","message":"The [b.C] import is never referenced","line":2,"column":1,"end_line":2,"end_column":11,"fixable":false},"#),
        "{s}"
    );
    assert!(
        s.contains(r#"{"path":"Clean.groovy","status":"unchanged","#),
        "{s}"
    );
    assert!(s.ends_with(&(r#""summary":{"files":2,"unchanged":1,"would_reformat":0,"reformatted":0,"fixed":1,"skipped":0,"errors":0,"diagnostics":3}}"#.to_owned() + "\n")), "{s}");
}

#[test]
fn lint_survives_a_huge_data_table_row_and_deeply_nested_steps() {
    // both used to overflow a worker's stack, aborting the run and losing every file's results
    let d = Dir::new("lintdeep");
    let row = vec!["a"; 50_000].join("|");
    d.write(
        "BigSpec.groovy",
        &format!("class BigSpec extends Specification {{\n    def \"f\"() {{\n        expect:\n        x\n        where:\n        {row}\n    }}\n}}\n"),
    );
    let steps = format!(
        "{}echo 'hi'{}",
        "dir('x') { ".repeat(5_000),
        " }".repeat(5_000)
    );
    d.write(
        "Jenkinsfile",
        &format!("pipeline {{\n    agent any\n    stages {{\n        stage('a') {{\n            steps {{\n                {steps}\n            }}\n        }}\n    }}\n}}\n"),
    );
    d.write("A.groovy", "import a.Unused\n");
    let o = run(&d.0, &["--lint"], None);
    assert_eq!(o.status.code(), Some(1), "{}", stderr(&o));
    assert!(
        stdout(&o).contains("A.groovy:1:1: UnusedImport"),
        "{}",
        stdout(&o)
    );
}

#[cfg(unix)]
#[test]
fn lint_fix_writes_like_formatting_does() {
    use std::os::unix::fs::MetadataExt;
    // a link out of the working directory is refused; a link inside is fixed through
    let d = Dir::new("fixlinks");
    let out = Dir::new("fixlinksout");
    let target = out.write("Real.groovy", "x = 1;\n");
    std::os::unix::fs::symlink(&target, d.0.join("x.groovy")).unwrap();
    d.write("real/In.groovy", "y = 2;\n");
    std::os::unix::fs::symlink("real/In.groovy", d.0.join("in.groovy")).unwrap();
    let o = run(&d.0, &["--lint", "--fix", "x.groovy", "in.groovy"], None);
    assert_eq!(o.status.code(), Some(2), "{}", stderr(&o));
    assert!(
        stderr(&o).contains("x.groovy: symlink target is outside the working directory"),
        "{}",
        stderr(&o)
    );
    assert_eq!(out.read("Real.groovy"), "x = 1;\n");
    assert_eq!(d.read("real/In.groovy"), "y = 2\n");
    assert!(
        std::fs::symlink_metadata(d.0.join("in.groovy"))
            .unwrap()
            .is_symlink()
    );
    // excluded files are left alone; hard links stay linked
    d.write(".groovyfmt.toml", "exclude = [\"gen\"]\n");
    d.write("gen/G.groovy", "z = 3;\n");
    let h = d.write("H.groovy", "h = 4;\n");
    std::fs::hard_link(&h, d.0.join("H2.groovy")).unwrap();
    let o = run(&d.0, &["--lint", "--fix", "gen/G.groovy", "H.groovy"], None);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert_eq!(d.read("gen/G.groovy"), "z = 3;\n");
    assert_eq!(d.read("H2.groovy"), "h = 4\n");
    assert_eq!(std::fs::metadata(&h).unwrap().nlink(), 2);
}

const UGLY_PATCH: &str = "--- a/src/A.groovy\n+++ b/src/A.groovy\n@@ -1,5 +1,5 @@\n class A {\n-def f() {\n-println 'x'   \n-}\n+    def f() {\n+        println 'x'\n+    }\n }\n";

#[test]
fn check_diff_prints_a_patch_and_writes_nothing() {
    let d = Dir::new("diff");
    d.write("src/A.groovy", UGLY);
    d.write("B.groovy", PRETTY);
    let o = run(&d.0, &["--check", "--diff"], None);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(stdout(&o), UGLY_PATCH);
    assert_eq!(stderr(&o), "would reformat 1 of 2 files\n");
    assert_eq!(d.read("src/A.groovy"), UGLY);
    // no final newline
    d.write("src/A.groovy", "x = 1");
    let o = run(&d.0, &["--check", "--diff", "src"], None);
    assert_eq!(
        stdout(&o),
        "--- a/src/A.groovy\n+++ b/src/A.groovy\n@@ -1,1 +1,1 @@\n-x = 1\n\\ No newline at end of file\n+x = 1\n"
    );
    d.write("src/A.groovy", PRETTY);
    let o = run(&d.0, &["--check", "--diff"], None);
    assert_eq!((o.status.code(), stdout(&o)), (Some(0), String::new()));

    for (args, msg) in [
        (
            &["--diff"][..],
            "--diff works with --check and --lint --fix",
        ),
        (
            &["--lint", "--diff"],
            "--diff works with --check and --lint --fix",
        ),
        (
            &["--check", "--diff", "--output-format", "json"],
            "can't be combined with --output-format",
        ),
        (
            &["--check", "--diff", "--output-format", "github"],
            "can't be combined with --output-format",
        ),
    ] {
        let o = run(&d.0, args, None);
        assert_eq!(o.status.code(), Some(2), "{args:?}");
        assert!(stderr(&o).contains(msg), "{args:?}: {}", stderr(&o));
    }
}

#[test]
fn lint_fix_diff_previews_the_fix() {
    let d = Dir::new("fixdiff");
    d.write("A.groovy", "import a.B\nx = 1;\n");
    let o = run(&d.0, &["--lint", "--fix", "--diff"], None);
    assert_eq!(o.status.code(), Some(1), "nothing was fixed on disk");
    assert_eq!(
        stdout(&o),
        "--- a/A.groovy\n+++ b/A.groovy\n@@ -1,2 +1,1 @@\n-import a.B\n-x = 1;\n+x = 1\n"
    );
    assert_eq!(
        stderr(&o),
        "would fix 2 violations in 1 files (UnnecessarySemicolon 1, UnusedImport 1)\n0 violations in 1 files\n"
    );
    assert_eq!(d.read("A.groovy"), "import a.B\nx = 1;\n");
}

#[cfg(unix)]
#[test]
fn diffs_never_print_control_characters_or_workflow_commands() {
    let d = Dir::new("diffesc");
    // a changed line holding `##[` or ESC, a context line starting `::`, a name with a quote
    d.write("a/A.groovy", "class A {\ndef s = '##[error]x'\n}\n");
    d.write("b/B.groovy", "class B {\ndef s = '\x1b[31m'\n}\n");
    d.write(
        "c/C.groovy",
        "class C {\n  def f() {\n    def s = '''\n::warning::x\n'''\n  g()\n  }\n}\n",
    );
    d.write("d/q\"x.groovy", UGLY);
    d.write("e/Ok.groovy", UGLY);
    let o = run(&d.0, &["--check", "--diff"], None);
    assert_eq!(o.status.code(), Some(1));
    let out = stdout(&o);
    for name in ["a/A.groovy", "b/B.groovy", "c/C.groovy", "d/q\"x.groovy"] {
        assert!(
            out.contains(&format!("# groovyfmt: {name}: diff not shown, as the file name or a changed line holds a control character, a text direction control or a CI workflow command\n")),
            "{name}: {out}"
        );
    }
    assert!(out.contains("--- a/e/Ok.groovy\n"), "{out}");
    // names that would split or forge the `---` / `+++` header lines
    for name in [
        "f/x\n+++ b/other.groovy",
        "f/a\rb.groovy",
        "f/a\tb.groovy",
        "f/x##[e].groovy",
    ] {
        d.write(name, UGLY);
    }
    let o = run(&d.0, &["--check", "--diff", "f"], None);
    assert_eq!(o.status.code(), Some(1));
    let out = stdout(&o);
    assert_eq!(out.matches("# groovyfmt: f/").count(), 4, "{out}");
    assert!(
        out.lines().all(|l| l.starts_with("# groovyfmt: ")),
        "{out:?}"
    );
    assert!(!out.contains("##["), "{out}");
    // CR LF content diffs as it is
    d.write("g/W.groovy", "class W {\r\ndef f() {}\r\n}\r\n");
    let o = run(&d.0, &["--check", "--diff", "g"], None);
    assert_eq!(
        stdout(&o),
        "--- a/g/W.groovy\n+++ b/g/W.groovy\n@@ -1,3 +1,3 @@\n class W {\r\n-def f() {}\r\n+    def f() {}\r\n }\r\n"
    );
    assert!(!out.contains("##["), "{out}");
    assert!(!out.chars().any(|c| c.is_control() && c != '\n'), "{out:?}");
    assert!(
        out.lines().all(|l| !l.trim_start().starts_with("::")),
        "{out}"
    );
}

#[test]
fn lines_limits_formatting_to_ranges() {
    let d = Dir::new("lines");
    let src = "class A {\ndef f() {\nprintln 1   \nprintln 2\n}\n}\n";
    d.write("A.groovy", src);
    let o = run(&d.0, &["--check", "--lines", "3-3", "A.groovy"], None);
    assert_eq!(
        (o.status.code(), stdout(&o)),
        (Some(1), "A.groovy\n".into())
    );
    let o = run(&d.0, &["--lines", "3-3", "--lines=5-5", "A.groovy"], None);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    let want = "class A {\ndef f() {\n        println 1\nprintln 2\n    }\n}\n";
    assert_eq!(d.read("A.groovy"), want);
    assert_eq!(
        run(
            &d.0,
            &["--check", "--lines", "3-3", "--lines", "5-5", "A.groovy"],
            None
        )
        .status
        .code(),
        Some(0),
        "stable"
    );
    let o = run(&d.0, &["--stdin", "--lines", "4-4"], Some(src));
    assert_eq!(
        stdout(&o),
        "class A {\ndef f() {\nprintln 1   \n        println 2\n}\n}\n"
    );
    // lines outside the file change nothing
    let o = run(&d.0, &["--stdin", "--lines", "40-50"], Some(src));
    assert_eq!(stdout(&o), src);

    d.write("B.groovy", src);
    for (args, msg) in [
        (
            &["--lines", "3-3"][..],
            "--lines works on one file, or with --stdin",
        ),
        (
            &["--lines", "3-3", "A.groovy", "B.groovy"],
            "--lines works on one file",
        ),
        (&["--lines", "3-3", "."], "--lines works on one file"),
        (
            &["--lint", "--lines", "3-3", "A.groovy"],
            "--lines works on one file",
        ),
        (&["--lines", "3", "A.groovy"], "--lines takes START-END"),
        (&["--lines", "0-2", "A.groovy"], "--lines takes START-END"),
        (&["--lines", "5-2", "A.groovy"], "--lines takes START-END"),
    ] {
        let o = run(&d.0, args, None);
        assert_eq!(o.status.code(), Some(2), "{args:?}");
        assert!(stderr(&o).contains(msg), "{args:?}: {}", stderr(&o));
    }
    assert_eq!(d.read("B.groovy"), src);
}

/// Whether the tests can run git: always on unix (a missing git fails the test), and on
/// Windows when Git for Windows is installed (under Wine it isn't).
fn have_git() -> bool {
    let ok = cfg!(unix) || Command::new("git").arg("--version").output().is_ok();
    if !ok {
        eprintln!("git can't be run here: the parts of this test that need it are skipped");
    }
    ok
}

#[test]
fn changed_since_without_git_fails_clearly() {
    let d = Dir::new("nogit");
    d.write("A.groovy", UGLY);
    let empty = d.0.join("empty");
    std::fs::create_dir(&empty).unwrap();
    let o = Command::new(bin())
        .args(["--check", "--changed-since", "HEAD"])
        .current_dir(&d.0)
        .env("PATH", &empty)
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(2));
    assert!(
        stderr(&o).starts_with("groovyfmt: --changed-since: running git: "),
        "{}",
        stderr(&o)
    );
    assert_eq!(stdout(&o), "");
}

#[test]
fn changed_since_limits_the_run_to_files_git_sees_as_changed() {
    if !have_git() {
        return;
    }
    let d = Dir::new("changed");
    let git = |args: &[&str]| {
        let o = Command::new("git")
            .args(args)
            .current_dir(&d.0)
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@example.invalid")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@example.invalid")
            .output()
            .expect("git");
        assert!(
            o.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
    };
    // outside a repository: a clear error
    let o = run(&d.0, &["--check", "--changed-since", "HEAD"], None);
    assert_eq!(o.status.code(), Some(2));
    assert!(
        stderr(&o).contains("--changed-since: git diff: "),
        "{}",
        stderr(&o)
    );

    git(&["init", "-q"]);
    d.write("Same.groovy", UGLY);
    d.write("Edited.groovy", UGLY);
    d.write("sub/Deleted.groovy", UGLY);
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "x"]);
    d.write("Edited.groovy", &format!("{UGLY}// more\n"));
    d.write("sub/New.groovy", UGLY);
    d.write(".gitignore", "Ignored.groovy\n");
    d.write("Ignored.groovy", UGLY);
    std::fs::remove_file(d.0.join("sub/Deleted.groovy")).unwrap();
    let o = run(&d.0, &["--check", "--changed-since", "HEAD"], None);
    assert_eq!(o.status.code(), Some(1), "{}", stderr(&o));
    assert_eq!(stdout(&o), "Edited.groovy\nsub/New.groovy\n");
    // #310: a command in the repository's own git config isn't run
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        d.write(".git/monitor", "#!/bin/sh\ntouch .git/monitor-ran\n");
        let monitor = d.0.join(".git/monitor");
        std::fs::set_permissions(&monitor, std::fs::Permissions::from_mode(0o755)).unwrap();
        git(&["config", "core.fsmonitor", ".git/monitor"]);
        // nor its hook for a refreshed index, which a file with only a new mtime causes
        d.write(
            ".git/hooks/post-index-change",
            "#!/bin/sh\ntouch .git/monitor-ran\n",
        );
        std::fs::set_permissions(
            d.0.join(".git/hooks/post-index-change"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        d.write("Same.groovy", UGLY);
        let again = run(&d.0, &["--check", "--changed-since", "HEAD"], None);
        assert_eq!(stdout(&again), stdout(&o));
        assert!(!d.0.join(".git/monitor-ran").exists());
        git(&["config", "--unset", "core.fsmonitor"]);
    }
    // from a subdirectory, only what is under it
    let o = run(&d.0.join("sub"), &["--check", "--changed-since=HEAD"], None);
    assert_eq!(stdout(&o), "New.groovy\n");
    // whole files are formatted
    let o = run(&d.0, &["--changed-since", "HEAD"], None);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert_eq!(d.read("Edited.groovy"), format!("{PRETTY}// more\n"));
    assert_eq!(d.read("Same.groovy"), UGLY);
    // nothing changed: a clean change set, not a --strict failure (#202)
    git(&["add", "-A"]);
    git(&["commit", "-q", "-m", "y"]);
    let o = run(
        &d.0,
        &["--check", "--strict", "--changed-since", "HEAD"],
        None,
    );
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));

    for (rev, msg) in [
        (
            "--output=x",
            "--changed-since needs a git revision, not `--output=x`",
        ),
        ("", "--changed-since needs a git revision"),
        ("no-such-rev", "--changed-since: git diff: "),
    ] {
        let o = run(&d.0, &["--check", "--changed-since", rev], None);
        assert_eq!(o.status.code(), Some(2), "{rev}");
        assert!(stderr(&o).contains(msg), "{rev}: {}", stderr(&o));
    }
    assert!(!d.0.join("x").exists());
}

#[test]
fn explain_describes_one_rule() {
    let d = Dir::new("explain");
    let o = run(&d.0, &["--explain", "UnnecessarySemicolon"], None);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert_eq!(
        stdout(&o),
        "UnnecessarySemicolon: `;` at the end of a line\n\n\
         On by default: yes. Here: on. `groovyfmt --lint --fix` fixes it.\n\n\
         Why: Groovy ends a statement at the line break, so a `;` there is Java habit and clutter.\n\n\
         Flagged:\n    def name = 'x';\n    println name;\n\n\
         Instead:\n    def name = 'x'\n    println name\n\n\
         Turn it off in .groovyfmt.toml:\n    [lint]\n    UnnecessarySemicolon = false\n"
    );
    // any case; the config decides "Here"
    d.write(".groovyfmt.toml", "[lint]\nUnnecessaryGString = true\n");
    let o = run(&d.0, &["--explain=unnecessarygstring"], None);
    assert!(
        stdout(&o).contains("On by default: no. Here: on. `groovyfmt --lint --fix` fixes it.")
            && stdout(&o).ends_with(
                "Turn it off in .groovyfmt.toml:\n    [lint]\n    UnnecessaryGString = false\n"
            ),
        "{}",
        stdout(&o)
    );
    // #117: the DSL delegate case and its suppression
    for (rule, kind) in [
        ("UnusedPrivateMethod", "Method"),
        ("UnusedPrivateField", "Field"),
    ] {
        let o = run(&d.0, &["--explain", rule], None);
        let want = format!("`@SuppressWarnings('UnusedPrivate{kind}')`");
        assert!(
            stdout(&o).contains("DelegatingScript") && stdout(&o).contains(&want),
            "{}",
            stdout(&o)
        );
    }
    // CodeNarc's name of a rule that has another here, and its category before a name
    let ours = stdout(&run(&d.0, &["--explain", "SpockUnassertedCondition"], None));
    assert!(ours.starts_with("SpockUnassertedCondition: "), "{ours}");
    for name in [
        "SpockMissingAssert",
        "spockmissingassert",
        "spock.SpockMissingAssert",
    ] {
        let theirs = stdout(&run(&d.0, &["--explain", name], None));
        let note = "CodeNarc's SpockMissingAssert is SpockUnassertedCondition here.\n\n";
        assert_eq!(theirs, format!("{note}{ours}"), "{name}");
    }
    let o = run(&d.0, &["--explain", "spock.SpockUnassertedCondition"], None);
    assert_eq!(stdout(&o), ours);
    for (name, hint) in [
        ("UnusedImprt", "did you mean `UnusedImport`?"),
        ("unused.UnusedImprt", "did you mean `UnusedImport`?"),
        ("NotARealRuleName", "--rules lists them"),
    ] {
        let o = run(&d.0, &["--explain", name], None);
        assert_eq!(o.status.code(), Some(2));
        assert!(
            stderr(&o).contains(&format!("unknown rule `{name}` ({hint})")),
            "{}",
            stderr(&o)
        );
    }
    // --rules keeps its format
    let o = run(&d.0, &["--rules"], None);
    assert!(
        stdout(&o).starts_with("on   UnusedImport           import whose name"),
        "{}",
        stdout(&o)
    );
    assert_eq!(stdout(&o).lines().count(), groovyfmt::lint::RULES.len());
}

#[test]
fn option_parsing_edge_cases() {
    let d = Dir::new("args");
    d.write("A.groovy", UGLY);
    d.write("-x.groovy", UGLY);
    // a boolean flag takes no value, so `--check=false` can't turn check on
    for bad in ["--check=false", "--lint=true", "--strict=no", "-v=1"] {
        let o = run(&d.0, &[bad, "A.groovy"], None);
        assert_eq!(o.status.code(), Some(2), "{bad}");
        assert_eq!(d.read("A.groovy"), UGLY, "{bad}");
    }
    assert!(stderr(&run(&d.0, &["--check=false"], None)).contains("--check doesn't take a value"));
    // `--` ends the options
    let o = run(&d.0, &["--check", "--", "-x.groovy"], None);
    assert_eq!(o.status.code(), Some(1), "{}", stderr(&o));
    assert_eq!(stdout(&o), "-x.groovy\n");
    assert_eq!(
        run(&d.0, &["--", "--check"], None).status.code(),
        Some(2),
        "a path"
    );
    // paths aren't silently ignored with --stdin
    let o = run(&d.0, &["--stdin", "A.groovy"], Some(UGLY));
    assert_eq!(o.status.code(), Some(2));
    assert!(stderr(&o).contains("--stdin-filepath"), "{}", stderr(&o));
    assert_eq!(stdout(&o), "");
}

#[test]
fn non_utf8_file_is_skipped_not_fatal() {
    let d = Dir::new("latin1");
    std::fs::write(d.0.join("Latin.groovy"), b"def s = 'caf\xe9'\n").unwrap();
    d.write("Ok.groovy", UGLY);
    let w = run(&d.0, &["-v"], None);
    assert_eq!(w.status.code(), Some(0), "{}", stderr(&w));
    assert!(
        stderr(&w).contains("Latin.groovy: not valid UTF-8"),
        "{}",
        stderr(&w)
    );
    assert_eq!(d.read("Ok.groovy"), PRETTY, "other files still formatted");
    assert_eq!(run(&d.0, &["--lint"], None).status.code(), Some(0));
}

#[test]
fn stdin_mode() {
    let d = Dir::new("stdin");
    let o = run(&d.0, &["--stdin"], Some(UGLY));
    assert!(o.status.success());
    assert_eq!(stdout(&o), PRETTY);
    let same = run(&d.0, &["--stdin"], Some(PRETTY));
    assert_eq!(stdout(&same), PRETTY);
    let bad = run(&d.0, &["--stdin"], Some("def x = {\n"));
    assert_eq!(bad.status.code(), Some(2));
    assert_eq!(stdout(&bad), "", "editors must not get partial output");
}

#[test]
fn stdin_filepath_finds_config_from_its_directory() {
    let d = Dir::new("stdinpath");
    d.write("proj/.groovyfmt.toml", "indent = 2\n");
    let src = "a {\nb()\n}\n";
    // cwd has no config: the default indent
    assert_eq!(
        stdout(&run(&d.0, &["--stdin"], Some(src))),
        "a {\n    b()\n}\n"
    );
    // the file need not exist, nor its directory
    for path in ["proj/src/deep/New.groovy", "proj/x/../Gone.groovy"] {
        let o = run(&d.0, &["--stdin", "--stdin-filepath", path], Some(src));
        assert_eq!(o.status.code(), Some(0), "{path}: {}", stderr(&o));
        assert_eq!(stdout(&o), "a {\n  b()\n}\n", "{path}");
    }
    let abs = d.0.join("proj/A.groovy");
    let o = run(
        &d.0,
        &["--stdin", &format!("--stdin-filepath={}", abs.display())],
        Some(src),
    );
    assert_eq!(stdout(&o), "a {\n  b()\n}\n");

    let alone = run(&d.0, &["--stdin-filepath", "proj/A.groovy"], None);
    assert_eq!(alone.status.code(), Some(2));
    assert!(stderr(&alone).contains("--stdin-filepath needs --stdin"));
    let check = run(&d.0, &["--check", "--stdin-filepath", "A.groovy"], None);
    assert_eq!(check.status.code(), Some(2));
}

#[test]
fn stdin_filepath_excluded_echoes_input() {
    let d = Dir::new("stdinexcl");
    d.write(".groovyfmt.toml", "exclude = [\"gen/**\"]\n");
    let o = run(
        &d.0,
        &["--stdin", "--stdin-filepath", "gen/A.groovy"],
        Some(UGLY),
    );
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert_eq!(stdout(&o), UGLY);
    // even input that couldn't be formatted
    let broken = run(
        &d.0,
        &["--stdin", "--stdin-filepath", "gen/B.groovy"],
        Some("def x = {\n"),
    );
    assert_eq!(broken.status.code(), Some(0));
    assert_eq!(stdout(&broken), "def x = {\n");
    let kept = run(
        &d.0,
        &["--stdin", "--stdin-filepath", "src/A.groovy"],
        Some(UGLY),
    );
    assert_eq!(stdout(&kept), PRETTY);
}

#[test]
fn stdin_filepath_names_the_file_in_errors() {
    let d = Dir::new("stdinname");
    let args = ["--stdin", "--stdin-filepath", "src/::x,y.groovy"];
    let t = run(&d.0, &args, Some("def x = {\n"));
    assert_eq!(t.status.code(), Some(2));
    assert!(
        stderr(&t).contains("src/::x,y.groovy: not formatted: "),
        "{}",
        stderr(&t)
    );
    let mut gh = args.to_vec();
    gh.extend(["--output-format", "github"]);
    let g = run(&d.0, &gh, Some("def x = {\n"));
    assert_eq!(g.status.code(), Some(2));
    assert_eq!(stdout(&g), "");
    assert!(
        stderr(&g).starts_with("::error file=src/%3A%3Ax%2Cy.groovy::Not formatted: "),
        "{}",
        stderr(&g)
    );
    let colon = run(
        &d.0,
        &[
            "--stdin",
            "--stdin-filepath",
            "::warning::x.groovy",
            "--output-format",
            "github",
        ],
        Some("def x = {\n"),
    );
    assert!(
        stderr(&colon).starts_with("::error file=./%3A%3Awarning%3A%3Ax.groovy::"),
        "{}",
        stderr(&colon)
    );
}

#[test]
fn exclude_prunes_walk_and_explicit_files() {
    let d = Dir::new("exclude");
    d.write(
        "proj/.groovyfmt.toml",
        "exclude = [\"gen\", \"**/*.gradle\", \"src/*/Skip.groovy\"]\n",
    );
    d.write("proj/gen/G.groovy", UGLY);
    d.write("proj/a/b/build.gradle", UGLY);
    d.write("proj/src/x/Skip.groovy", UGLY);
    d.write("proj/src/x/y/Skip.groovy", UGLY);
    d.write("proj/src/A.groovy", UGLY);
    d.write("proj/other/gen/O.groovy", UGLY);
    let proj = d.0.join("proj");
    let c = run(&proj, &["--check"], None);
    assert_eq!(
        stdout(&c),
        "other/gen/O.groovy\nsrc/A.groovy\nsrc/x/y/Skip.groovy\n",
        "gen pruned at the config dir only; * stays in one segment; ** spans any depth"
    );
    // pre-commit passes files explicitly
    let explicit = run(
        &proj,
        &[
            "--check",
            "gen/G.groovy",
            "a/b/build.gradle",
            "./src/x/Skip.groovy",
            "src/A.groovy",
        ],
        None,
    );
    assert_eq!(stdout(&explicit), "src/A.groovy\n");
    // patterns are relative to the config file, not the working directory
    let from_sub = run(
        &proj.join("src"),
        &["--check", "../gen/G.groovy", "."],
        None,
    );
    assert_eq!(stdout(&from_sub), "A.groovy\nx/y/Skip.groovy\n");
    let named_dir = run(&proj, &["--check", "gen"], None);
    assert_eq!(named_dir.status.code(), Some(0));
    assert_eq!(stdout(&named_dir), "");

    d.write("proj/.groovyfmt.toml", "exclude = \"gen\"\n");
    let bad = run(&proj, &["--check"], None);
    assert_eq!(bad.status.code(), Some(2));
    assert!(
        stderr(&bad).contains("`exclude` must be a list of glob strings"),
        "{}",
        stderr(&bad)
    );
}

#[test]
fn lint_text_github_and_config() {
    let d = Dir::new("lint");
    d.write("A.groovy", "import a.b.Unused\ndef s = \"plain\"\n");
    let t = run(&d.0, &["--lint"], None);
    assert_eq!(t.status.code(), Some(1));
    assert!(
        stdout(&t).contains("A.groovy:1:1: UnusedImport:"),
        "{}",
        stdout(&t)
    );
    assert!(!stdout(&t).contains("UnnecessaryGString"), "off by default");

    let g = run(&d.0, &["--lint", "--output-format", "github"], None);
    assert!(
        stdout(&g).starts_with("::warning file=") && stdout(&g).contains("title=UnusedImport::"),
        "{}",
        stdout(&g)
    );

    d.write(
        ".groovyfmt.toml",
        "[lint]\nUnusedImport = false\nUnnecessaryGString = true\n",
    );
    let c = run(&d.0, &["--lint"], None);
    assert!(
        !stdout(&c).contains("UnusedImport") && stdout(&c).contains("UnnecessaryGString"),
        "{}",
        stdout(&c)
    );

    d.write(".groovyfmt.toml", "[lint]\nUnusedImport = false\n");
    assert_eq!(run(&d.0, &["--lint"], None).status.code(), Some(0));
}

#[test]
fn indent_from_config_and_flag() {
    let d = Dir::new("indent");
    d.write(".groovyfmt.toml", "indent = 2\n");
    assert_eq!(
        stdout(&run(&d.0, &["--stdin"], Some("a {\nb()\n}\n"))),
        "a {\n  b()\n}\n"
    );
    assert_eq!(
        stdout(&run(
            &d.0,
            &["--stdin", "--indent=8"],
            Some("a {\nb()\n}\n")
        )),
        "a {\n        b()\n}\n"
    );
}

#[test]
fn use_tabs_from_config() {
    let d = Dir::new("tabs");
    let tabbed = include_str!("fixtures/tabs_build.gradle");
    d.write("build.gradle", tabbed);
    d.write("A.groovy", UGLY);
    let spaces = run(&d.0, &["--check"], None);
    assert_eq!(stdout(&spaces), "A.groovy\nbuild.gradle\n");
    d.write(".groovyfmt.toml", "use_tabs = true\n");
    let c = run(&d.0, &["--check"], None);
    assert_eq!(c.status.code(), Some(1), "{}", stderr(&c));
    assert_eq!(stdout(&c), "A.groovy\n", "the tab-indented fixture fits");
    assert_eq!(
        stdout(&run(&d.0, &["--stdin"], Some(UGLY))),
        "class A {\n\tdef f() {\n\t\tprintln 'x'\n\t}\n}\n"
    );
    d.write(
        ".groovyfmt.toml",
        "use_tabs = true\ncontinuation_indent = 8\n",
    );
    assert_eq!(
        stdout(&run(&d.0, &["--stdin"], Some("f(a,\nb)\n"))),
        "f(a,\n\t\tb)\n",
        "two tab widths"
    );
}

#[test]
fn suggest_style_picks_the_style_that_changes_fewest_files() {
    let d = Dir::new("suggest");
    let cont8 = "def f() {\n    render(view: 'x',\n            model: 1)\n}\n";
    let tabbed = include_str!("fixtures/tabs_build.gradle");
    // two files fit the expected style and the third doesn't
    let cases: &[(&str, &[&str], &str)] = &[
        // TWO also fits indent 2 with continuation 4: a tie goes to the simpler style
        ("two", &[TWO, TWO, PRETTY], "indent = 2\n"),
        ("tabs", &[tabbed, tabbed, PRETTY], "use_tabs = true\n"),
        (
            "cont8",
            &[cont8, cont8, "f(a,\n    b)\n"],
            "continuation_indent = 8\n",
        ),
    ];
    for (name, srcs, want) in cases {
        for (i, s) in srcs.iter().enumerate() {
            d.write(&format!("{name}/F{i}.groovy"), s);
        }
        let o = run(&d.0, &["--suggest-style", name], None);
        assert_eq!(o.status.code(), Some(0), "{name}: {}", stderr(&o));
        assert_eq!(
            stdout(&o),
            format!("# suggested by groovyfmt --suggest-style: 2 of 3 files unchanged\n{want}"),
            "{name}: {}",
            stderr(&o)
        );
        assert!(
            stderr(&o).contains(&format!("* {}", want.trim_end())),
            "{}",
            stderr(&o)
        );
        for (i, s) in srcs.iter().enumerate() {
            assert_eq!(d.read(&format!("{name}/F{i}.groovy")), *s, "never writes");
        }
    }

    // defaults, and a tie where every style fits goes to the defaults
    d.write("fits/A.groovy", PRETTY);
    d.write("flat/A.groovy", "x = 1\n");
    for dir in ["fits", "flat"] {
        let o = run(&d.0, &["--suggest-style", dir], None);
        assert_eq!(o.status.code(), Some(0), "{dir}: {}", stderr(&o));
        assert_eq!(
            stdout(&o),
            "# the defaults fit best: 1 of 1 files unchanged\n",
            "{dir}"
        );
    }
    // every style changes the file: fewer lines changed decides, not candidate order
    d.write(
        "allchange/A.groovy",
        "class A {\n\tdef f() {\n\t  x(1,\n\t\t\t2)\n\t}\n}\n",
    );
    let o = run(&d.0, &["--suggest-style", "allchange"], None);
    assert_eq!(
        stdout(&o),
        "# suggested by groovyfmt --suggest-style: 0 of 1 files unchanged\nuse_tabs = true\n",
        "{}",
        stderr(&o)
    );
    // a missing final newline is a change, though no line's text differs
    d.write("eof/A.groovy", "x = 1");
    let o = run(&d.0, &["--suggest-style", "eof"], None);
    assert_eq!(
        stdout(&o),
        "# the defaults fit best: 0 of 1 files unchanged\n"
    );

    // the config's style keys don't matter, its other settings do
    d.write("cfg/.groovyfmt.toml", "indent = 8\nexclude = [\"gen\"]\n");
    d.write("cfg/A.groovy", TWO);
    d.write("cfg/gen/B.groovy", PRETTY);
    d.write("cfg/gen/C.groovy", PRETTY);
    let o = run(&d.0, &["--suggest-style", "cfg"], None);
    assert_eq!(
        stdout(&o),
        "# suggested by groovyfmt --suggest-style: 1 of 1 files unchanged\nindent = 2\n",
        "{}",
        stderr(&o)
    );
}

#[test]
fn suggest_style_without_anything_to_measure() {
    let d = Dir::new("suggestnone");
    d.write("empty/notes.txt", "");
    d.write("broken/A.groovy", "def x = {\n");
    for (dir, msg) in [
        ("empty", "no Groovy files found, nothing to suggest"),
        (
            "broken",
            "none of the 1 files could be formatted, nothing to suggest",
        ),
    ] {
        let o = run(&d.0, &["--suggest-style", dir], None);
        assert_eq!(o.status.code(), Some(2), "{dir}: {}", stderr(&o));
        assert_eq!(stdout(&o), "", "{dir}");
        assert!(stderr(&o).contains(msg), "{dir}: {}", stderr(&o));
    }
    for (args, msg) in [
        (&["--suggest-style", "--check"][..], "can't be combined"),
        (&["--lint", "--suggest-style"], "can't be combined"),
        (&["--suggest-style", "--stats"], "can't be combined"),
        (
            &["--suggest-style", "--indent", "2"],
            "--indent can't be combined with --suggest-style",
        ),
    ] {
        let o = run(&d.0, args, None);
        assert_eq!(o.status.code(), Some(2), "{args:?}");
        assert!(stderr(&o).contains(msg), "{args:?}: {}", stderr(&o));
    }
}

#[test]
fn indent_after_labels_from_config() {
    let d = Dir::new("labels");
    let spec = "def 'x'() {\nwhen:\nf()\nthen:\nok()\n}\n";
    assert_eq!(
        stdout(&run(&d.0, &["--stdin"], Some(spec))),
        "def 'x'() {\n    when:\n    f()\n    then:\n    ok()\n}\n"
    );
    d.write(".groovyfmt.toml", "indent_after_labels = true\n");
    assert_eq!(
        stdout(&run(&d.0, &["--stdin"], Some(spec))),
        "def 'x'() {\n    when:\n        f()\n    then:\n        ok()\n}\n"
    );
}

#[test]
fn normalize_spacing_from_config() {
    let d = Dir::new("spacing");
    let src = "if(x){\nfoo (a,b)\n}\n";
    assert_eq!(
        stdout(&run(&d.0, &["--stdin"], Some(src))),
        "if(x){\n    foo (a,b)\n}\n",
        "off by default"
    );
    d.write(".groovyfmt.toml", "normalize_spacing = true\n");
    assert_eq!(
        stdout(&run(&d.0, &["--stdin"], Some(src))),
        "if (x) {\n    foo(a, b)\n}\n"
    );
    d.write(".groovyfmt.toml", "normalize_spacing = 1\n");
    let o = run(&d.0, &["--stdin"], Some(src));
    assert_eq!(o.status.code(), Some(2));
    assert!(stderr(&o).contains("`normalize_spacing` must be true or false"));
}

#[test]
fn normalize_spacing_with_lines_diff_fix_and_json() {
    let d = Dir::new("spacingmodes");
    d.write(".groovyfmt.toml", "normalize_spacing = true\n");
    let src = "class A {\ndef f() {\nfoo(a,b)\nbar(c,d)\n}\n}\n";

    // --lines: only the range changes, spacing included, and a re-run changes nothing
    d.write("L.groovy", src);
    let o = run(&d.0, &["--lines", "3-3", "L.groovy"], None);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    let want = "class A {\ndef f() {\n        foo(a, b)\nbar(c,d)\n}\n}\n";
    assert_eq!(d.read("L.groovy"), want);
    let o = run(&d.0, &["--check", "--lines", "3-3", "L.groovy"], None);
    assert_eq!(o.status.code(), Some(0), "stable: {}", stdout(&o));

    // --check --diff: the patch applies to give the formatted file
    d.write("D.groovy", src);
    let o = run(&d.0, &["--check", "--diff", "D.groovy"], None);
    assert_eq!(o.status.code(), Some(1));
    d.write("D.patch", &stdout(&o));
    let formatted = stdout(&run(&d.0, &["--stdin"], Some(src)));
    assert!(formatted.contains("foo(a, b)"), "{formatted}");
    if have_git() {
        let applied = Command::new("git")
            .args(["apply", "D.patch"])
            .current_dir(&d.0)
            .output()
            .unwrap();
        assert!(applied.status.success(), "{:?}", applied);
        assert_eq!(d.read("D.groovy"), formatted);
    }

    // --lint --fix, then formatting: the fix's checks pass on a file that also gets spacing
    // changes, and formatting it twice changes nothing the second time
    d.write("F.groovy", "import a.B\ndef x=foo(a,b);\n");
    let o = run(&d.0, &["--lint", "--fix", "F.groovy"], None);
    assert_eq!(d.read("F.groovy"), "def x=foo(a,b)\n", "{}", stderr(&o));
    assert_eq!(run(&d.0, &["F.groovy"], None).status.code(), Some(0));
    assert_eq!(d.read("F.groovy"), "def x = foo(a, b)\n");
    let o = run(&d.0, &["--check", "F.groovy"], None);
    assert_eq!(o.status.code(), Some(0), "idempotent");

    // a spacing-only change is a file to reformat in JSON
    d.write("J.groovy", "foo(a,b)\n");
    let o = run(
        &d.0,
        &["--check", "--output-format", "json", "J.groovy"],
        None,
    );
    assert_eq!(o.status.code(), Some(1));
    assert!(
        stdout(&o).contains(&json_file("J.groovy", "would_reformat")),
        "{}",
        stdout(&o)
    );
}

#[test]
fn max_line_length_from_config_with_lines_diff_and_suggest_style() {
    let d = Dir::new("wrap");
    let src = "class A {\ndef f() {\nfoo(alpha, beta, gamma, delta, epsilon)\nbar(alpha, beta, gamma, delta, epsilon)\n}\n}\n";
    let plain = "class A {\n    def f() {\n        foo(alpha, beta, gamma, delta, epsilon)\n        bar(alpha, beta, gamma, delta, epsilon)\n    }\n}\n";
    assert_eq!(
        stdout(&run(&d.0, &["--stdin"], Some(src))),
        plain,
        "off by default"
    );
    d.write(".groovyfmt.toml", "max_line_length = 40\n");
    let wrapped = "class A {\n    def f() {\n        foo(\n            alpha,\n            beta,\n            gamma,\n            delta,\n            epsilon\n        )\n        bar(\n            alpha,\n            beta,\n            gamma,\n            delta,\n            epsilon\n        )\n    }\n}\n";
    assert_eq!(stdout(&run(&d.0, &["--stdin"], Some(src))), wrapped);

    // --check --diff: the patch applies to give the formatted file
    d.write("D.groovy", src);
    let o = run(&d.0, &["--check", "--diff", "D.groovy"], None);
    assert_eq!(o.status.code(), Some(1));
    d.write("D.patch", &stdout(&o));
    if have_git() {
        let applied = Command::new("git")
            .args(["apply", "D.patch"])
            .current_dir(&d.0)
            .output()
            .unwrap();
        assert!(applied.status.success(), "{:?}", applied);
        assert_eq!(d.read("D.groovy"), wrapped);
    } else {
        d.write("D.groovy", wrapped);
    }
    let o = run(&d.0, &["--check", "D.groovy"], None);
    assert_eq!(o.status.code(), Some(0), "idempotent");

    // --lines: only the line in the range is re-indented and wrapped; the lines outside it
    // stay byte for byte
    d.write("L.groovy", src);
    let o = run(&d.0, &["--lines", "4-4", "L.groovy"], None);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert_eq!(
        d.read("L.groovy"),
        "class A {\ndef f() {\nfoo(alpha, beta, gamma, delta, epsilon)\n        bar(\n            alpha,\n            beta,\n            gamma,\n            delta,\n            epsilon\n        )\n}\n}\n"
    );

    // --suggest-style measures indent styles only: a file indented the default way but with
    // lines over the limit is unchanged under the defaults
    d.write("S.groovy", plain);
    let o = run(&d.0, &["--suggest-style", "S.groovy"], None);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert!(
        stdout(&o).contains("1 of 1 files unchanged"),
        "{}{}",
        stdout(&o),
        stderr(&o)
    );

    // -v names a file formatted without wrapping, and why: nesting too deep to wrap
    let deep = format!("x = {}y{}\n", "f(a, ".repeat(600), ")".repeat(600));
    d.write("N.groovy", &deep);
    let o = run(&d.0, &["-v", "--check", "N.groovy"], None);
    assert!(
        stderr(&o).contains("not wrapped N.groovy: nesting too deep to wrap"),
        "{}",
        stderr(&o)
    );
    let o = run(&d.0, &["--check", "N.groovy"], None);
    assert!(!stderr(&o).contains("not wrapped"), "only with -v");
    let o = run(
        &d.0,
        &["-v", "--stdin", "--stdin-filepath", "N.groovy"],
        Some(&deep),
    );
    assert!(
        stderr(&o).contains("not wrapped N.groovy: nesting too deep to wrap"),
        "{}",
        stderr(&o)
    );
    // a file that wraps, or has nothing to wrap, gets no such line
    let o = run(&d.0, &["-v", "--check", "D.groovy"], None);
    assert!(!stderr(&o).contains("not wrapped"), "{}", stderr(&o));

    for bad in ["39", "401", "\"80\""] {
        d.write(".groovyfmt.toml", &format!("max_line_length = {bad}\n"));
        let o = run(&d.0, &["--stdin"], Some(src));
        assert_eq!(o.status.code(), Some(2));
        assert!(
            stderr(&o).contains("`max_line_length` must be an integer from 40 to 400"),
            "{}",
            stderr(&o)
        );
    }
}

#[test]
fn errors_exit_2_with_specific_messages() {
    // each case in its own directory, so one failure mode can't mask another
    let cases: &[(&str, Option<&str>, &[&str], &str)] = &[
        (
            "cfg",
            Some("indnet = 2\n"),
            &["--check"],
            "unknown key `indnet`",
        ),
        ("bogus", None, &["--bogus"], "unknown option `--bogus`"),
        ("combo", None, &["--check", "--lint"], "can't be combined"),
        (
            "nocfg",
            None,
            &["--config", "nope.toml", "--check"],
            "nope.toml",
        ),
        (
            "missing",
            None,
            &["--check", "missing.groovy"],
            "missing.groovy: no such file or directory",
        ),
        (
            "indent",
            None,
            &["--indent", "0", "--check"],
            "--indent must be 1 to 16",
        ),
        (
            "format",
            None,
            &["--output-format", "xml", "--lint"],
            "unknown --output-format `xml`",
        ),
    ];
    for (name, toml, args, msg) in cases {
        let d = Dir::new(&format!("err-{name}"));
        d.write("A.groovy", PRETTY);
        if let Some(t) = toml {
            d.write(".groovyfmt.toml", t);
        }
        let o = run(&d.0, args, None);
        assert_eq!(o.status.code(), Some(2), "{name}: {}", stderr(&o));
        assert!(
            stderr(&o).contains(msg),
            "{name}: expected `{msg}` in {}",
            stderr(&o)
        );
    }
}

#[test]
fn check_github_output_is_exact() {
    let d = Dir::new("ghcheck");
    d.write("src/A.groovy", UGLY);
    let o = run(&d.0, &["--check", "--output-format", "github"], None);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(
        stdout(&o),
        "::error file=src/A.groovy::File is not formatted. Run groovyfmt to fix.\n"
    );
}

#[test]
fn lint_github_output_is_exact() {
    let d = Dir::new("ghlint");
    d.write("src/A.groovy", "import a.b.Unused\ndef a = 1;\n");
    let o = run(&d.0, &["--lint", "--output-format", "github"], None);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(
        stdout(&o),
        "::warning file=src/A.groovy,line=1,col=1,title=UnusedImport::The [a.b.Unused] import is never referenced\n\
         ::warning file=src/A.groovy,line=2,col=10,title=UnnecessarySemicolon::Semicolons as line endings can be removed safely\n"
    );
}

#[test]
fn lint_github_escapes_percent_in_messages() {
    let d = Dir::new("ghlintmsg");
    d.write("A.groovy", "def m = ['a%0Ab': 1, 'a%0Ab': 2]\n");
    let o = run(&d.0, &["--lint", "--output-format", "github"], None);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(
        stdout(&o),
        "::warning file=A.groovy,line=1,col=22,title=DuplicateMapKey::Key `a%250Ab` appears more than once in this map\n"
    );
}

#[test]
fn github_output_escapes_the_file_property() {
    let d = Dir::new("ghfile");
    d.write("a,b%2C.groovy", "def a = 1;\n");
    let l = run(&d.0, &["--lint", "--output-format", "github"], None);
    assert_eq!(
        stdout(&l),
        "::warning file=a%2Cb%252C.groovy,line=1,col=10,title=UnnecessarySemicolon::Semicolons as line endings can be removed safely\n"
    );
    d.write("a,b%2C.groovy", UGLY);
    let c = run(&d.0, &["--check", "--output-format", "github"], None);
    assert_eq!(c.status.code(), Some(1));
    assert_eq!(
        stdout(&c),
        "::error file=a%2Cb%252C.groovy::File is not formatted. Run groovyfmt to fix.\n"
    );
}

#[test]
fn files_over_10_mb_are_skipped_unread() {
    let d = Dir::new("big");
    let p = d.write("Big.groovy", UGLY);
    // sparse: no 10 MB written to disk
    std::fs::OpenOptions::new()
        .write(true)
        .open(&p)
        .unwrap()
        .set_len(10 * 1024 * 1024 + 1)
        .unwrap();
    let o = run(&d.0, &["-v"], None);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert!(
        stderr(&o).contains("skipped Big.groovy: larger than 10 MB\n"),
        "{}",
        stderr(&o)
    );
    assert_eq!(std::fs::metadata(&p).unwrap().len(), 10 * 1024 * 1024 + 1);
}

#[test]
fn fatal_errors_escape_control_characters_in_paths() {
    let d = Dir::new("diectl");
    let o = run(&d.0, &["--check", "a\x1b[31mb\nc.groovy"], None);
    assert_eq!(o.status.code(), Some(2));
    assert_eq!(
        stderr(&o),
        "groovyfmt: a\\u{1b}[31mb\\nc.groovy: no such file or directory\n"
    );
}

// a `:` can't be part of a file name on Windows: see windows_names_windows_refuses_are_errors
#[cfg(unix)]
#[test]
fn file_name_cannot_start_a_report_line_with_colons() {
    let d = Dir::new("colons");
    d.write("::warning title=x::y.groovy", "def a = 1;\n");
    let o = run(&d.0, &["--lint"], None);
    assert_eq!(o.status.code(), Some(1));
    assert!(
        stdout(&o).starts_with("./::warning title=x::y.groovy:1:10: UnnecessarySemicolon"),
        "{}",
        stdout(&o)
    );
    assert!(stdout(&o).lines().all(|l| !l.starts_with("::")));
}

#[test]
fn no_output_line_carries_a_legacy_workflow_command() {
    // the Actions runner takes `##[command]` anywhere in a line, from file names or quoted source
    let d = Dir::new("hashcmd");
    d.write("lint/x##[error]boo.groovy", "def a = 1;\n");
    d.write(
        "lint/M.groovy",
        "def m = ['##[stop-commands]tok': 1, '##[stop-commands]tok': 2]\n",
    );
    d.write("check/y##[add-mask]secret.groovy", UGLY);
    let runs: &[(&[&str], &str, i32)] = &[
        (&["--lint"], "lint", 1),
        (&["--lint", "--output-format", "github"], "lint", 1),
        (&["--check"], "check", 1),
        (&["--check", "--output-format", "github"], "check", 1),
        (&["--check", "nope##[error]x.groovy"], "check", 2),
        (
            &["--stdin", "--stdin-filepath", "z##[error]q.groovy"],
            "check",
            2,
        ),
        (
            &[
                "--stdin",
                "--stdin-filepath",
                "z##[error]q.groovy",
                "--output-format",
                "github",
            ],
            "check",
            2,
        ),
    ];
    for (args, sub, code) in runs {
        // only --stdin reads it; a run that exits first would close the pipe on us
        let input = args.contains(&"--stdin").then_some("def x = {\n");
        let o = run(&d.0.join(sub), args, input);
        assert_eq!(o.status.code(), Some(*code), "{args:?}: {}", stderr(&o));
        let all = stdout(&o) + &stderr(&o);
        assert!(all.contains("##\\["), "{args:?}: {all}");
        assert!(all.lines().all(|l| !l.contains("##[")), "{args:?}: {all}");
    }
}

#[test]
fn a_file_named_several_ways_is_handled_once() {
    // workers writing one file at once used to collide on its temp name and exit 2
    let d = Dir::new("overlap");
    d.write("sub/keep.txt", "");
    let names: Vec<String> = (0..40).map(|i| format!("F{i:02}.groovy")).collect();
    let mut args: Vec<String> = vec![".".into()];
    for n in &names {
        d.write(n, UGLY);
        args.extend([
            n.clone(),
            n.clone(),
            format!("./{n}"),
            format!("sub/../{n}"),
        ]);
    }
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let mut check = vec!["--check"];
    check.extend(&args);
    let c = run(&d.0, &check, None);
    assert_eq!(c.status.code(), Some(1), "{}", stderr(&c));
    assert_eq!(stdout(&c), names.join("\n") + "\n", "each file listed once");
    for _ in 0..5 {
        for n in &names {
            d.write(n, UGLY);
        }
        let w = run(&d.0, &args, None);
        assert_eq!(w.status.code(), Some(0), "{}", stderr(&w));
        assert!(
            stderr(&w).starts_with("reformatted 40 of 40 files"),
            "{}",
            stderr(&w)
        );
        for n in &names {
            assert_eq!(d.read(n), PRETTY);
        }
        let leftovers: Vec<_> = std::fs::read_dir(&d.0)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".groovyfmt-"))
            .collect();
        assert!(leftovers.is_empty(), "no temp files left behind");
    }
}

#[test]
fn discovers_groovy_files_and_skips_build_dirs() {
    let d = Dir::new("discover");
    d.write("Jenkinsfile", UGLY);
    d.write("scripts/x.gvy", UGLY);
    d.write("out/O.groovy", UGLY);
    d.write("target/T.groovy", UGLY);
    d.write("README.md", "not groovy");
    let o = run(&d.0, &["--check"], None);
    assert_eq!(stdout(&o), "Jenkinsfile\nscripts/x.gvy\n");
}

#[test]
fn out_and_target_packages_under_a_source_root_are_source() {
    let d = Dir::new("outpkg");
    d.write("pom.xml", "");
    d.write(".git/HEAD", "");
    // project and module output: skipped as before
    d.write("target/T.groovy", UGLY);
    d.write("out/O.groovy", UGLY);
    d.write("mod/target/classes/M.groovy", UGLY);
    d.write("mod/pom.xml", "");
    d.write("mod/out/production/N.groovy", UGLY);
    // packages named out or target: source
    d.write("mod/src/test/groovy/org/acme/out/A.groovy", UGLY);
    d.write("src/main/java/org/acme/target/B.groovy", UGLY);
    d.write("integrationTest/groovy/out/C.groovy", UGLY);
    d.write("vars/target/D.groovy", UGLY);
    let o = run(&d.0, &["--check"], None);
    assert_eq!(
        stdout(&o),
        "integrationTest/groovy/out/C.groovy\nmod/src/test/groovy/org/acme/out/A.groovy\n\
         src/main/java/org/acme/target/B.groovy\nvars/target/D.groovy\n"
    );
}

#[test]
fn a_build_package_under_src_is_source_and_gradle_output_is_not() {
    let d = Dir::new("buildpkg");
    d.write("build.gradle", "");
    // Gradle output, beside build.gradle: skipped as before
    d.write("build/gen/G.groovy", UGLY);
    // a package named build: source
    d.write("src/main/groovy/org/acme/build/X.groovy", UGLY);
    d.write("buildSrc/src/main/groovy/p/build/Y.groovy", UGLY);
    // a subproject's output, with no build file beside it: Gradle's `tmp` gives it away
    d.write("sub/src/main/groovy/A.groovy", PRETTY);
    d.write("sub/build/tmp/x/Z.groovy", UGLY);
    // output of a project kept under some `src` directory, beside its build file
    d.write("src/proj/pom.xml", "");
    d.write("src/proj/build/W.groovy", UGLY);
    // a `build` directory that isn't under `src`: skipped as before
    d.write("ci/build/V.groovy", UGLY);
    let o = run(&d.0, &["--check"], None);
    assert_eq!(
        stdout(&o),
        "buildSrc/src/main/groovy/p/build/Y.groovy\nsrc/main/groovy/org/acme/build/X.groovy\n"
    );
    // a walk started inside `src` sees it too
    let o = run(&d.0.join("src/main/groovy"), &["--check", "."], None);
    assert_eq!(stdout(&o), "org/acme/build/X.groovy\n");
}

#[test]
fn a_build_directory_with_scripts_of_its_own_is_source() {
    // a pipeline repository that keeps its scripts in `build`, beside a build.gradle
    let d = Dir::new("buildsources");
    d.write(".git/HEAD", "");
    d.write(".gitignore", ".gradle\nbuilds/\nrebuild\n!build\n# build\n");
    d.write("p/build.gradle", "");
    d.write("p/build/pipeline.groovy", UGLY);
    d.write("p/build/common/Step.groovy", UGLY);
    // output, which has only directories
    d.write("q/build.gradle", "");
    d.write("q/build/tmp/T.groovy", UGLY);
    let found = "p/build/common/Step.groovy\np/build/pipeline.groovy\n";
    assert_eq!(stdout(&run(&d.0, &["--check"], None)), found);
    let o = run(&d.0.join("p"), &["--check", "."], None);
    assert_eq!(
        stdout(&o),
        "build/common/Step.groovy\nbuild/pipeline.groovy\n"
    );
    // a repository that ignores a `build` anywhere has output there
    for ignored in [
        "build",
        "/build/",
        "**/build/**",
        "app/build/",
        "x\r\nbuild\r\n",
    ] {
        for at in [".gitignore", "p/.gitignore"] {
            d.write(".gitignore", "");
            d.write("p/.gitignore", "");
            d.write(at, ignored);
            let o = run(&d.0, &["--check"], None);
            assert_eq!(stdout(&o), "", "{ignored:?} in {at}");
        }
    }
    // one `.gitignore` is enough, but without any, or without git, nothing says it isn't output
    std::fs::remove_file(d.0.join("p/.gitignore")).unwrap();
    d.write(".gitignore", "");
    assert_eq!(stdout(&run(&d.0, &["--check"], None)), found);
    std::fs::remove_file(d.0.join(".gitignore")).unwrap();
    assert_eq!(stdout(&run(&d.0, &["--check"], None)), "");
    d.write(".gitignore", "");
    std::fs::remove_dir_all(d.0.join(".git")).unwrap();
    assert_eq!(stdout(&run(&d.0, &["--check"], None)), "");
}

#[test]
fn a_build_directory_in_a_maven_project_is_source() {
    // Maven's output is in `target`: hibernate-validator keeps its build tools in `build`
    let d = Dir::new("mavenbuild");
    d.write(".git/HEAD", "");
    d.write(".gitignore", "target/\n");
    d.write("pom.xml", "");
    d.write("build/config/tools/T.groovy", UGLY);
    d.write("m/pom.xml", "");
    d.write("m/build/tools/T.groovy", UGLY);
    d.write("m/target/tools/T.groovy", UGLY);
    let check = || stdout(&run(&d.0, &["--check"], None));
    assert_eq!(
        check(),
        "build/config/tools/T.groovy\nm/build/tools/T.groovy\n"
    );
    // Gradle builds it too, there or further up
    d.write("m/build.gradle.kts", "");
    assert_eq!(check(), "build/config/tools/T.groovy\n");
    d.write("settings.gradle", "");
    assert_eq!(check(), "");
    std::fs::remove_file(d.0.join("settings.gradle")).unwrap();
    // the project ignores a `build`
    d.write(".gitignore", "target/\nbuild/\n");
    assert_eq!(check(), "");
}

#[test]
fn npm_groovy_lints_yaml_configuration_is_read() {
    let d = Dir::new("npm-config-yaml");
    d.write("A.groovy", "import a.B\nf();\n");
    let yaml = "# ours\nextends: recommended\nrules:\n  imports.UnusedImport: off\n  UnnecessarySemicolon:\n    severity: error\n  Indentation: { spacesPerIndentLevel: 2 }\n";
    let json = r#"{"extends": "recommended", "rules": {"imports.UnusedImport": "off", "UnnecessarySemicolon": {"severity": "error"}, "Indentation": {"spacesPerIndentLevel": 2}}}"#;
    let table = |name: &str, text: &str| {
        let f = d.write(name, text);
        let o = run(&d.0, &["--import-codenarc", name], None);
        assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
        let lint = run(&d.0, &["--lint"], None);
        std::fs::remove_file(f).unwrap();
        (
            stdout(&o).replace(name, ""),
            stdout(&lint),
            stderr(&lint).replace(name, ""),
        )
    };
    let of_json = table(".groovylintrc.json", json);
    assert!(of_json.0.contains("\nindent = 2\n") && of_json.1.contains("(error)"));
    for name in [".groovylintrc.yml", ".groovylintrc.yaml"] {
        assert_eq!(table(name, yaml), of_json, "{name}");
    }
    // JSON is YAML
    assert_eq!(table(".groovylintrc.yml", json), of_json);
    // a rule by its options, a file by --config
    let f = d.write("lint.yml", "rules: {UnnecessarySemicolon: info}\n");
    let o = run(&d.0, &["--lint", "--config", "lint.yml"], None);
    assert!(stdout(&o).contains("UnnecessarySemicolon") && !stdout(&o).contains("UnusedImport"));
    std::fs::remove_file(f).unwrap();
    for (bad, why) in [
        ("rules: [", "line"),
        (
            "rules:\n  A: 1\n  A: 2\n",
            "line 3: a key that is there twice",
        ),
        ("- a\n", "not a configuration for npm-groovy-lint"),
        ("rules: !!js/function 'x'\n", "tag"),
    ] {
        d.write(".groovylintrc.yml", bad);
        let o = run(&d.0, &["--lint"], None);
        assert_eq!((o.status.code(), stdout(&o)), (Some(2), String::new()));
        assert!(stderr(&o).contains(why), "{bad:?}: {}", stderr(&o));
    }
}

#[test]
fn a_build_package_in_a_source_set_outside_src_is_source() {
    // #173: a shared library keeps sources in `src`, `vars` and `test/groovy`, with no
    // `src/test`; `build` packages there are source, Gradle's output beside them is not
    let d = Dir::new("buildset");
    d.write("build.gradle", "");
    d.write("test/groovy/org/acme/build/T.groovy", UGLY);
    d.write("integrationTest/groovy/org/acme/build/I.groovy", UGLY);
    d.write("vars/build/V.groovy", UGLY);
    d.write("build/tmp/G.groovy", UGLY);
    d.write("sub/build/tmp/S.groovy", UGLY);
    let o = run(&d.0, &["--check"], None);
    assert_eq!(
        stdout(&o),
        "integrationTest/groovy/org/acme/build/I.groovy
test/groovy/org/acme/build/T.groovy
vars/build/V.groovy
"
    );
    // a `vars` or `groovy` directory with a build file of its own is a project: its
    // `build` is output
    d.write("groovy/build.gradle", "");
    d.write("groovy/build/G.groovy", UGLY);
    let o = run(&d.0, &["--check"], None);
    assert!(
        !stdout(&o).contains("groovy/build/G.groovy"),
        "{}",
        stdout(&o)
    );
}

#[test]
fn a_src_directory_above_the_project_does_not_make_its_output_source() {
    // a project kept under `src` (`~/src/proj`), whose subprojects have no build file of the
    // standard name: their output is still skipped
    let d = Dir::new("srcabove");
    d.write("src/proj/settings.gradle", "include 'sub', 'app'\n");
    d.write("src/proj/build.gradle", "");
    d.write("src/proj/app/app.gradle", "");
    d.write("src/proj/sub/build/resources/main/logback.groovy", UGLY);
    d.write("src/proj/app/build/resources/main/s.groovy", UGLY);
    // a package named build, with a `tmp` package of its own, in a project with no build file
    d.write("w/proj/lib/src/main/groovy/org/acme/build/B.groovy", UGLY);
    d.write(
        "w/proj/lib/src/main/groovy/org/acme/build/tmp/T.groovy",
        UGLY,
    );
    d.write(
        "src/proj/lib/src/main/groovy/org/acme/build/tmp/U.groovy",
        UGLY,
    );
    let o = run(&d.0, &["--check"], None);
    assert_eq!(
        stdout(&o),
        "src/proj/lib/src/main/groovy/org/acme/build/tmp/U.groovy\nw/proj/lib/src/main/groovy/org/acme/build/B.groovy\nw/proj/lib/src/main/groovy/org/acme/build/tmp/T.groovy\n"
    );
    let o = run(&d.0.join("src/proj"), &["--check", "."], None);
    assert_eq!(
        stdout(&o),
        "lib/src/main/groovy/org/acme/build/tmp/U.groovy\n"
    );
}

#[test]
fn build_is_output_only_in_a_project_with_a_build_file() {
    // a Jenkins job repository: a `.git` and no build file, so `build` is a plain directory
    let d = Dir::new("gitonly");
    std::fs::create_dir_all(d.0.join(".git")).unwrap();
    d.write("jobs/build/x/Jenkinsfile", UGLY);
    let o = run(&d.0, &["--check"], None);
    assert_eq!(stdout(&o), "jobs/build/x/Jenkinsfile\n");
    let o = run(&d.0, &["--check", "jobs"], None);
    assert_eq!(stdout(&o), "jobs/build/x/Jenkinsfile\n");
    // with a build file at the root, it is output again
    d.write("build.gradle", PRETTY);
    d.write("jobs/build/x.groovy", UGLY);
    let o = run(&d.0, &["--check", "-v"], None);
    assert_eq!(stdout(&o), "");
    let err = stderr(&o);
    assert!(err.contains("skipped dir .git: hidden\n"), "{err}");
    assert!(
        err.contains("skipped dir jobs/build: build output\n"),
        "{err}"
    );
}

#[test]
fn a_walk_takes_a_jenkinsfile_with_a_suffix_only_when_it_parses() {
    let d = Dir::new("jsuffix");
    d.write(".groovyfmt.toml", "normalize_spacing = true\n");
    let files = [
        ("Jenkinsfile.disabled", "pipeline {\n    agent any\n}\n"),
        (
            "Jenkinsfile.j2",
            "pipeline {\n  stages {\n{% for s in stages %}\n    stage('{{ s }}') { }\n{% endfor %}\n  }\n}\n",
        ),
        (
            "Jenkinsfile.patch",
            "--- a/Jenkinsfile\n+++ b/Jenkinsfile\n@@ -1,3 +1,3 @@\n pipeline {\n-  agent any\n+  agent none\n }\n",
        ),
        (
            "Jenkinsfile.vars",
            "{% set x = 1 %}\npipeline { agent any }\n",
        ),
        ("Jenkinsfile.groovy~", "pipeline {\nagent  any\n}\n"),
        ("Jenkinsfile.ftl", "pipeline {\nagent  any\n}\n"),
        ("Jenkinsfile.prod", "pipeline {\nagent any\n}\n"),
    ];
    for (f, text) in files {
        d.write(f, text);
    }
    let o = run(&d.0, &["--syntax", "."], None);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    let o = run(&d.0, &["--check", "-v", "."], None);
    assert_eq!(stdout(&o), "Jenkinsfile.prod\n");
    assert!(!stderr(&o).contains("Jenkinsfile.vars"), "{}", stderr(&o));
    run(&d.0, &["."], None);
    run(&d.0, &["--lint", "--fix", "."], None);
    for (f, text) in files {
        if f != "Jenkinsfile.prod" {
            assert_eq!(d.read(f), text, "{f}");
        }
    }
    // named on the command line, it is taken whatever it holds
    let o = run(&d.0, &["--syntax", "Jenkinsfile.vars"], None);
    assert_ne!(o.status.code(), Some(0));
}

#[test]
fn name_jenkinsfile_and_jenkins_names_are_pipelines() {
    let d = Dir::new("namejenkinsfile");
    d.write("jenkins/rstan-Jenkinsfile", UGLY);
    d.write("ci_Jenkinsfile", UGLY);
    d.write("test/a.jenkins", &format!("#!groovy\n{UGLY}"));
    d.write("test/b.jenkins", UGLY);
    // unparseable: left out of a walk without a word
    let template = "pipeline {\n{% for s in stages %}\n  stage('{{ s }}') { }\n{% endfor %}\n}\n";
    d.write("x-Jenkinsfile", template);
    d.write("test/c.jenkins", template);
    // a backup is never read, so not even its shebang counts
    d.write("x-Jenkinsfile~", &format!("#!groovy\n{UGLY}"));
    let o = run(&d.0, &["--check", "."], None);
    assert_eq!(
        stdout(&o),
        "ci_Jenkinsfile\njenkins/rstan-Jenkinsfile\ntest/a.jenkins\ntest/b.jenkins\n"
    );
    let o = run(&d.0, &["--syntax", "."], None);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    // named on the command line, taken whatever it holds
    let o = run(&d.0, &["--syntax", "x-Jenkinsfile"], None);
    assert_ne!(o.status.code(), Some(0));
    // the Jenkins rules apply to them
    for f in ["foo-Jenkinsfile", "foo.jenkins"] {
        d.write(f, "def x = 1\npipeline {\n    stages {}\n}\n");
        let o = run(&d.0, &["--lint", f], None);
        assert!(
            stdout(&o).contains("JenkinsMissingSection"),
            "{f}: {}",
            stdout(&o)
        );
    }
}

#[test]
fn a_walk_takes_extensionless_groovy_scripts_by_shebang() {
    let d = Dir::new("shebang");
    d.write("bin/a", &format!("#!groovy\n{UGLY}"));
    d.write("bin/b", &format!("#!/usr/bin/env groovy\n{UGLY}"));
    d.write("bin/c", &format!("#!/usr/bin/groovy -cp lib\r\n{UGLY}"));
    d.write(
        "bin/d",
        &format!("#!/usr/bin/env -S groovy -cp lib\n{UGLY}"),
    );
    // not groovy, has an extension, or is a backup: left alone
    d.write("bin/sh", &format!("#!/bin/sh\n{UGLY}"));
    d.write(
        "bin/groovysh-ish",
        &format!("#!/usr/bin/env groovyish\n{UGLY}"),
    );
    d.write("bin/tool.sh", &format!("#!/usr/bin/env groovy\n{UGLY}"));
    d.write("bin/a~", &format!("#!groovy\n{UGLY}"));
    d.write("bin/plain", UGLY);
    std::fs::write(d.0.join("bin/blob"), b"#!\xff\xfe groovy\0\x01\x02").unwrap();
    let o = run(&d.0, &["--check", "."], None);
    assert_eq!(stdout(&o), "bin/a\nbin/b\nbin/c\nbin/d\n");
    // named on the command line: its first line decides, not its name
    let o = run(&d.0, &["--check", "bin/tool.sh", "bin/sh"], None);
    assert_eq!(stdout(&o), "bin/tool.sh\n", "{}", stderr(&o));
    let o = run(&d.0, &["-v", "--check", "bin/sh"], None);
    assert!(stderr(&o).contains("not a Groovy file"), "{}", stderr(&o));
}

/// #230, #236, #242: `.gsh` is also a GLSL geometry shader extension.
#[test]
fn a_walk_skips_gsh_shaders() {
    let d = Dir::new("gshshader");
    d.write("a.gsh", UGLY);
    d.write("version.gsh", &format!("// #version 330\n{UGLY}"));
    d.write(
        "shader.gsh",
        "#version 330 core\nlayout (points) in;\nvoid main() { EmitVertex(); }\n",
    );
    d.write("indented.gsh", "\n  #version 150\nvoid main() { }\n");
    // #236: a license header above `#version` (Minosoft's particle.gsh), however long
    let license = format!("/*\n{} */\n", " * Minosoft\n".repeat(40));
    d.write(
        "licensed.gsh",
        &format!("{license}\n// geometry\n#version 330 core\nvoid main() {{ }}\n"),
    );
    // #242: other preprocessor directives first (a Veil shader's `#include veil:camera`)
    for (f, first) in [
        ("include.gsh", "#include veil:camera"),
        ("define.gsh", "// x\n#define N 3"),
        ("ifdef.gsh", "#ifdef GL_ES"),
        ("ifndef.gsh", "#ifndef X"),
        (
            "extension.gsh",
            "#extension GL_EXT_geometry_shader4 : enable",
        ),
    ] {
        d.write(
            f,
            &format!("{first}\nlayout (triangles) in;\nvoid main() {{ }}\n"),
        );
    }
    // Groovy after comments, with `#version` or `#include` only inside one
    d.write(
        "commented.gsh",
        &format!("/* #version */\n// #include x\n{UGLY}"),
    );
    // a Groovy shell script's shebang is no directive
    d.write("shebang.gsh", &format!("#!/usr/bin/env groovy\n{UGLY}"));
    let o = run(&d.0, &["--check", "."], None);
    assert_eq!(
        stdout(&o),
        "a.gsh\ncommented.gsh\nshebang.gsh\nversion.gsh\n",
        "{}",
        stderr(&o)
    );
    assert!(!stderr(&o).contains("skipped"), "{}", stderr(&o));
    // named on the command line: taken whatever it holds
    let o = run(&d.0, &["--syntax", "shader.gsh"], None);
    assert!(!o.status.success(), "{}", stdout(&o));
}

#[test]
fn jenkinsfile_underscore_and_dash_names_are_pipelines() {
    let d = Dir::new("jfunderscore");
    for f in ["Jenkinsfile_k8s", "Jenkinsfile-release"] {
        d.write(f, UGLY);
    }
    // parses, but a backup or a suffix that says it's something else is never read
    for f in [
        "Jenkinsfile_k8s~",
        "Jenkinsfile_x.md",
        "Jenkinsfile-old.bak",
    ] {
        d.write(f, UGLY);
    }
    let template = "pipeline {\n{% for s in stages %}\n  stage('{{ s }}') { }\n{% endfor %}\n}\n";
    d.write("Jenkinsfile_template", template);
    let o = run(&d.0, &["--check", "."], None);
    assert_eq!(stdout(&o), "Jenkinsfile-release\nJenkinsfile_k8s\n");
    let o = run(&d.0, &["--syntax", "."], None);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    // named on the command line, it is taken whatever it holds
    let o = run(&d.0, &["--syntax", "Jenkinsfile_template"], None);
    assert_ne!(o.status.code(), Some(0));
    let o = run(&d.0, &["--check", "Jenkinsfile_x.md"], None);
    assert_eq!(stdout(&o), "Jenkinsfile_x.md\n");
    // the Jenkins rules apply to them
    d.write(
        "Jenkinsfile_ci",
        "def x = 1\npipeline {\n    stages {}\n}\n",
    );
    let o = run(&d.0, &["--lint", "Jenkinsfile_ci"], None);
    assert!(
        stdout(&o).contains("JenkinsMissingSection"),
        "{}",
        stdout(&o)
    );
}

#[test]
fn a_walk_reports_a_pipeline_name_with_a_syntax_error() {
    // #222: a suffixed pipeline that doesn't parse is reported, as a `Jenkinsfile` is; one
    // that reads as something else (a Dockerfile, a shell script, a template, a hidden
    // marker file) is still left out without a word
    let d = Dir::new("jbroken");
    let broken = "pipeline {\n    environment {\n        X = 1,\n    }\n}\n";
    let names = [
        "Jenkinsfile.ci",
        "Jenkinsfile_deploy",
        "JenkinsfileBase",
        "ci_Jenkinsfile",
        "deploy.jenkins",
    ];
    for f in names {
        d.write(f, broken);
    }
    d.write(
        "docker/Dockerfile.jenkins",
        "FROM jenkins/jenkins:lts\n# plugins\nRUN jenkins-plugin-cli --plugins git\n",
    );
    // #287: a Dockerfile whose first error is in Groovy terms on its FROM line
    d.write(
        "ci/Dockerfile.jenkins",
        "FROM golang:alpine@sha256:91ed6d2f27aa\nRUN go build ./...\n",
    );
    d.write(
        "Jenkinsfile_freemarker",
        "<#if prod>\npipeline { agent any }\n</#if>\n",
    );
    d.write(
        "Jenkinsfile_run",
        "#!/bin/bash\nif [ -f x ]; then echo y; fi\n",
    );
    d.write(
        "Jenkinsfile_erb",
        "pipeline {\n<% if prod %>\n  agent any\n<% end %>\n}\n",
    );
    d.write(
        "Jenkinsfile.hbs-like",
        "pipeline {\n{{#each stages}}\n  stage('x') { }\n{{/each}}\n}\n",
    );
    d.write(
        ".jenkins",
        "This file marks the root directory for the test harness.\n",
    );
    d.write("Jenkinsfile.md", broken);
    let o = run(&d.0, &["--syntax", "."], None);
    assert_eq!(o.status.code(), Some(1), "{}", stderr(&o));
    let all = format!("{}{}", stdout(&o), stderr(&o));
    for f in names {
        assert!(
            all.contains(&format!("{f}:3:9: could not parse")),
            "{f}: {all}"
        );
    }
    assert!(all.contains("could not parse 5 of 5 files"), "{all}");
    // --check counts them as skipped for a parse error, which --strict fails
    let o = run(&d.0, &["--check", "-v", "."], None);
    let err = stderr(&o);
    assert!(err.contains("skipped deploy.jenkins: parse error"), "{err}");
    assert!(!err.contains("Dockerfile"), "{err}");
    let o = run(&d.0, &["--strict", "--check", "."], None);
    assert_ne!(o.status.code(), Some(0));
}

#[test]
fn extensionless_jenkinsfile_names_are_pipelines() {
    // #212: corda's JenkinsfileSnykScan, aqa-tests' JenkinsfileBase
    let d = Dir::new("jfnosep");
    for f in [
        "JenkinsfileSnykScan",
        "JenkinsfileBase",
        "Jenkinsfile.foo",
        "Jenkinsfile-foo",
    ] {
        d.write(f, UGLY);
    }
    // not a pipeline name, a backup, a suffix that says it's something else, or not Groovy
    for f in [
        "JenkinsfileBase~",
        "JenkinsfileFoo.md",
        "JenkinsfileFoo.bak",
        "MyJenkinsfileFoo",
        "jenkinsfileFoo",
        "Jenkinsfiles",
    ] {
        d.write(f, UGLY);
    }
    let template = "pipeline {\n{% for s in stages %}\n  stage('{{ s }}') { }\n{% endfor %}\n}\n";
    d.write("JenkinsfileTemplate", template);
    let o = run(&d.0, &["--check", "."], None);
    assert_eq!(
        stdout(&o),
        "Jenkinsfile-foo\nJenkinsfile.foo\nJenkinsfileBase\nJenkinsfileSnykScan\n"
    );
    // named on the command line, taken; it used to be skipped with exit 0
    let o = run(&d.0, &["--check", "JenkinsfileBase"], None);
    assert_eq!(o.status.code(), Some(1), "{}", stderr(&o));
    assert_eq!(stdout(&o), "JenkinsfileBase\n");
    // the Jenkins rules apply to it
    d.write("JenkinsfileCi", "def x = 1\npipeline {\n    stages {}\n}\n");
    let o = run(&d.0, &["--lint", "JenkinsfileCi"], None);
    assert!(
        stdout(&o).contains("JenkinsMissingSection"),
        "{}",
        stdout(&o)
    );
}

#[test]
fn lint_fix_keeps_a_semicolon_groovy_3_needs() {
    // #211: groovy-eclipse RenameMethod testStaticImport; without the `;` Groovy 3 and 4
    // read `FOO bar()`, a method declaration without a body
    let d = Dir::new("fix-211");
    let src = "import static p.A.FOO;\nFOO;\nbar()\nx = 1;\n";
    d.write("A.groovy", src);
    let f = run(&d.0, &["--lint", "--fix"], None);
    assert_eq!(f.status.code(), Some(0), "{}", stderr(&f));
    assert_eq!(
        d.read("A.groovy"),
        "import static p.A.FOO\nFOO;\nbar()\nx = 1\n"
    );
}

#[test]
fn discovers_pipelines_named_like_the_editors_do() {
    let d = Dir::new("pipelines");
    for f in [
        "Jenkinsfile",
        "ci/quarkus.Jenkinsfile",
        "ci/x.jenkinsfile",
        "ci/Jenkinsfile.release",
        "ci/Jenkinsfile.release.groovy",
    ] {
        d.write(f, UGLY);
    }
    // a suffix that says it's something else
    for f in [
        "ci/Jenkinsfile.md",
        "ci/Jenkinsfile.bak",
        "ci/Jenkinsfile.yml",
        "ci/Jenkinsfiles",
    ] {
        d.write(f, "not groovy:\n\tat all\n");
    }
    let o = run(&d.0, &["--check"], None);
    assert_eq!(
        stdout(&o),
        "Jenkinsfile\nci/Jenkinsfile.release\nci/Jenkinsfile.release.groovy\nci/quarkus.Jenkinsfile\nci/x.jenkinsfile\n"
    );
}

#[cfg(unix)]
#[test]
fn symlinks_and_special_files_are_not_followed() {
    let d = Dir::new("links");
    d.write("A.groovy", UGLY);
    std::os::unix::fs::symlink(".", d.0.join("loop1")).unwrap();
    std::os::unix::fs::symlink(".", d.0.join("loop2")).unwrap();
    std::os::unix::fs::symlink("/dev/zero", d.0.join("Zero.groovy")).unwrap();
    let o = run(&d.0, &["--check"], None);
    assert_eq!(stdout(&o), "A.groovy\n", "each file once, links ignored");
    assert_eq!(o.status.code(), Some(1));
}

#[cfg(unix)]
#[test]
fn hard_links_stay_linked() {
    use std::os::unix::fs::MetadataExt;
    let d = Dir::new("hardlink");
    let h = d.write("H.groovy", UGLY);
    std::fs::hard_link(&h, d.0.join("H2.groovy")).unwrap();
    let ino = std::fs::metadata(&h).unwrap().ino();
    let w = run(&d.0, &["H.groovy"], None);
    assert_eq!(w.status.code(), Some(0), "{}", stderr(&w));
    assert_eq!(d.read("H.groovy"), PRETTY);
    assert_eq!(d.read("H2.groovy"), PRETTY);
    let m = std::fs::metadata(&h).unwrap();
    assert_eq!((m.ino(), m.nlink()), (ino, 2));
}

#[cfg(unix)]
#[test]
fn symlink_arguments_format_their_target() {
    use std::os::unix::fs::symlink;
    let d = Dir::new("linkarg");
    d.write("real/A.groovy", UGLY);
    d.write("real/B.groovy", UGLY);
    d.write("gen/G.groovy", UGLY);
    d.write(".groovyfmt.toml", "exclude = [\"gen\"]\n");
    symlink("real/A.groovy", d.0.join("link.groovy")).unwrap();
    symlink("link.groovy", d.0.join("chain.groovy")).unwrap();
    symlink("gen/G.groovy", d.0.join("gen.groovy")).unwrap();
    symlink("real/Gone.groovy", d.0.join("dangling.groovy")).unwrap();
    symlink("real", d.0.join("dir")).unwrap();

    let c = run(
        &d.0,
        &["--check", "link.groovy", "chain.groovy", "gen.groovy"],
        None,
    );
    assert_eq!(c.status.code(), Some(1), "{}", stderr(&c));
    assert_eq!(
        stdout(&c),
        "link.groovy\n",
        "named as typed, chain is the same file, excluded target skipped"
    );
    let c = run(&d.0, &["--check", "chain.groovy"], None);
    assert_eq!(stdout(&c), "chain.groovy\n");

    let w = run(&d.0, &["chain.groovy", "gen.groovy"], None);
    assert_eq!(w.status.code(), Some(0), "{}", stderr(&w));
    assert_eq!(stderr(&w), "reformatted 1 of 1 files\n");
    assert_eq!(d.read("real/A.groovy"), PRETTY);
    assert_eq!(d.read("gen/G.groovy"), UGLY);
    for l in ["link.groovy", "chain.groovy", "gen.groovy"] {
        assert!(
            std::fs::symlink_metadata(d.0.join(l)).unwrap().is_symlink(),
            "{l}"
        );
    }

    let gone = run(&d.0, &["--check", "dangling.groovy"], None);
    assert_eq!(gone.status.code(), Some(2));
    assert_eq!(
        stderr(&gone),
        "groovyfmt: dangling.groovy: no such file or directory\n"
    );

    // a named directory link is walked, as before
    let dir = run(&d.0, &["dir"], None);
    assert_eq!(dir.status.code(), Some(0), "{}", stderr(&dir));
    assert_eq!(d.read("real/B.groovy"), PRETTY);
    assert!(
        std::fs::symlink_metadata(d.0.join("dir"))
            .unwrap()
            .is_symlink()
    );
}

#[cfg(unix)]
#[test]
fn symlink_arguments_never_rewrite_outside_the_working_directory() {
    // `groovyfmt *.groovy` in a checkout with a committed link to a file elsewhere
    let d = Dir::new("linkin");
    let out = Dir::new("linkout");
    let target = out.write("Real.groovy", UGLY);
    std::os::unix::fs::symlink(&target, d.0.join("x.groovy")).unwrap();
    d.write("A.groovy", UGLY);
    let w = run(&d.0, &["x.groovy", "A.groovy"], None);
    assert_eq!(w.status.code(), Some(2), "{}", stderr(&w));
    assert!(
        stderr(&w).starts_with(
            "groovyfmt: x.groovy: symlink target is outside the working directory, not formatted\n"
        ),
        "{}",
        stderr(&w)
    );
    assert_eq!(out.read("Real.groovy"), UGLY);
    assert!(
        std::fs::symlink_metadata(d.0.join("x.groovy"))
            .unwrap()
            .is_symlink()
    );
    assert_eq!(d.read("A.groovy"), PRETTY, "other files still formatted");
    let c = run(&d.0, &["--check", "x.groovy"], None);
    assert_eq!(c.status.code(), Some(1), "{}", stderr(&c));
    assert_eq!(stdout(&c), "x.groovy\n");
}

#[cfg(unix)]
#[test]
fn symlinked_directory_arguments_never_rewrite_outside_the_working_directory() {
    // `groovyfmt *` in a checkout with a committed `vendor -> /elsewhere`
    let d = Dir::new("dirlinkin");
    let out = Dir::new("dirlinkout");
    out.write("V.groovy", UGLY);
    d.write("real/R.groovy", UGLY);
    std::os::unix::fs::symlink(&out.0, d.0.join("vendor")).unwrap();
    std::os::unix::fs::symlink("real", d.0.join("inside")).unwrap();
    for arg in ["vendor", "vendor/", "vendor/."] {
        let w = run(&d.0, &[arg], None);
        assert_eq!(w.status.code(), Some(2), "{arg}: {}", stderr(&w));
        assert!(
            stderr(&w).starts_with(&format!(
                "groovyfmt: {arg}: symlink target is outside the working directory, not formatted\n"
            )),
            "{}",
            stderr(&w)
        );
        assert_eq!(out.read("V.groovy"), UGLY, "{arg}");
    }
    let c = run(&d.0, &["--check", "vendor"], None);
    assert_eq!(c.status.code(), Some(1), "{}", stderr(&c));
    assert_eq!(stdout(&c), "vendor/V.groovy\n");

    // a link inside the working directory is walked as before
    let w = run(&d.0, &["inside"], None);
    assert_eq!(w.status.code(), Some(0), "{}", stderr(&w));
    assert_eq!(d.read("real/R.groovy"), PRETTY);
    // an argument that isn't a link is never checked
    let sibling = format!("../{}", out.0.file_name().unwrap().to_str().unwrap());
    let w = run(&d.0, &[&sibling], None);
    assert_eq!(w.status.code(), Some(0), "{}", stderr(&w));
    assert_eq!(out.read("V.groovy"), PRETTY);
}

#[cfg(unix)]
#[test]
fn write_and_walk_failures_exit_2() {
    use std::os::unix::fs::PermissionsExt;
    let d = Dir::new("perms");
    let ro = d.write("ReadOnly.groovy", UGLY);
    d.write("Ok.groovy", UGLY);
    std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o444)).unwrap();
    let w = run(&d.0, &[], None);
    assert_eq!(w.status.code(), Some(2), "{}", stderr(&w));
    assert!(stderr(&w).contains("ReadOnly.groovy"), "{}", stderr(&w));
    assert_eq!(d.read("Ok.groovy"), PRETTY, "other files still formatted");

    let locked = d.0.join("locked");
    std::fs::create_dir(&locked).unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    let c = run(&d.0, &["--check", "Ok.groovy", "locked"], None);
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(c.status.code(), Some(2), "{}", stderr(&c));
    assert!(stderr(&c).contains("locked"), "{}", stderr(&c));
}

/// A file with an unused import, which `--lint --fix` removes.
const UNUSED_IMPORT: &str = "import a.b.Unused\n\nclass B {\n}\n";

/// The runs of `failed_writes_are_errors_not_counted*`, made while writing in `dir` fails:
/// formatting `A.groovy` and fixing `B.groovy`, as text and as JSON.
fn failed_write_runs(dir: &Path) -> [Output; 4] {
    [
        run(dir, &["A.groovy"], None),
        run(dir, &["--output-format", "json", "A.groovy"], None),
        run(dir, &["--lint", "--fix", "B.groovy"], None),
        run(
            dir,
            &["--lint", "--fix", "--output-format", "json", "B.groovy"],
            None,
        ),
    ]
}

/// What every platform must report for `failed_write_runs`: an error for the file, nothing
/// reformatted or fixed, and the file as it was.
fn assert_failed_writes(d: &Dir, runs: &[Output; 4], why: &str) {
    let [fmt, fmt_json, fix, fix_json] = runs;
    for o in runs {
        assert_eq!(o.status.code(), Some(2), "{}", stderr(o));
    }
    assert_eq!(
        stderr(fmt),
        format!("groovyfmt: A.groovy: {why}\nreformatted 0 of 1 files\n")
    );
    assert_eq!(
        stdout(fmt_json),
        format!(
            "{{\"version\":1,\"files\":[\n{{\"path\":\"A.groovy\",\"status\":\"error\",\"skip_reason\":\"{why}\",\"diagnostics\":[]}}\n],\"summary\":{{\"files\":1,\"unchanged\":0,\"would_reformat\":0,\"reformatted\":0,\"fixed\":0,\"skipped\":0,\"errors\":1,\"diagnostics\":0}}}}\n"
        )
    );
    assert!(
        stderr(fix).starts_with(&format!("groovyfmt: B.groovy: {why}\n"))
            && stderr(fix).contains("\nfixed 0 violations in 0 files\n"),
        "{}",
        stderr(fix)
    );
    assert!(
        stdout(fix_json).contains(&format!(
            "{{\"path\":\"B.groovy\",\"status\":\"error\",\"skip_reason\":\"{why}\",\"diagnostics\":[]}}"
        )) && stdout(fix_json).contains(r#""reformatted":0,"fixed":0,"skipped":0,"errors":1,"#),
        "{}",
        stdout(fix_json)
    );
    assert_eq!(d.read("A.groovy"), UGLY);
    assert_eq!(d.read("B.groovy"), UNUSED_IMPORT);
}

#[cfg(unix)]
#[test]
fn failed_writes_are_errors_not_counted() {
    // a read-only directory: the files can be read but not replaced
    use std::os::unix::fs::PermissionsExt;
    let d = Dir::new("rodir");
    d.write("A.groovy", UGLY);
    d.write("B.groovy", UNUSED_IMPORT);
    let mode = |m| std::fs::set_permissions(&d.0, std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o555);
    // root writes anywhere: nothing to test then
    if std::fs::write(d.0.join("probe"), "").is_ok() {
        mode(0o755);
        return;
    }
    let runs = failed_write_runs(&d.0);
    mode(0o755);
    assert_failed_writes(&d, &runs, "Permission denied (os error 13)");
}

#[cfg(windows)]
#[test]
fn failed_writes_are_errors_not_counted_on_windows() {
    let d = Dir::new("winro");
    let files = [
        d.write("A.groovy", UGLY),
        d.write("B.groovy", UNUSED_IMPORT),
    ];
    let writable = std::fs::metadata(&files[0]).unwrap().permissions();
    let mut read_only = writable.clone();
    read_only.set_readonly(true);
    for p in &files {
        std::fs::set_permissions(p, read_only.clone()).unwrap();
    }
    let runs = failed_write_runs(&d.0);
    for p in &files {
        std::fs::set_permissions(p, writable.clone()).unwrap();
    }
    assert_failed_writes(&d, &runs, "file is read-only");
}

const TWO: &str = "class A {\n  def f() {\n    println 'x'\n  }\n}\n";

/// The `config:` lines `-v` printed.
fn config_lines(o: &Output) -> Vec<String> {
    stderr(o)
        .lines()
        .filter(|l| l.starts_with("config: "))
        .map(String::from)
        .collect()
}

#[test]
fn config_is_found_from_each_file_not_the_working_directory() {
    let d = Dir::new("cfgfile");
    d.write("proj/.groovyfmt.toml", "indent = 2\n");
    d.write("proj/A.groovy", TWO);
    d.write("elsewhere/keep.txt", "");
    let inside = run(&d.0.join("proj"), &["--check"], None);
    assert_eq!(inside.status.code(), Some(0), "{}", stderr(&inside));
    let elsewhere = d.0.join("elsewhere");
    let c = run(&elsewhere, &["--check", "../proj"], None);
    assert_eq!(c.status.code(), Some(0), "{}", stderr(&c));
    assert_eq!(stdout(&c), "");
    let w = run(&elsewhere, &["../proj", "../proj/A.groovy"], None);
    assert_eq!(w.status.code(), Some(0), "{}", stderr(&w));
    assert_eq!(stderr(&w), "reformatted 0 of 1 files\n");
    assert_eq!(d.read("proj/A.groovy"), TWO);

    // a file outside the working directory doesn't pick up the working directory's config
    d.write("free/F.groovy", TWO);
    let proj = d.0.join("proj");
    let c = run(&proj, &["--check", "-v", "A.groovy", "../free"], None);
    assert_eq!(c.status.code(), Some(1), "{}", stderr(&c));
    assert_eq!(stdout(&c), "../free/F.groovy\n");
    let cfgs = config_lines(&c);
    assert_eq!(cfgs.len(), 2, "{}", stderr(&c));
    assert!(cfgs[0].ends_with("proj/.groovyfmt.toml"), "{cfgs:?}");
    assert_eq!(cfgs[1], "config: none found, using defaults");
    let w = run(&proj, &["../free/F.groovy"], None);
    assert_eq!(w.status.code(), Some(0), "{}", stderr(&w));
    assert_eq!(d.read("free/F.groovy"), PRETTY);
}

#[test]
fn nested_config_replaces_its_parent() {
    let d = Dir::new("nested");
    d.write(".groovyfmt.toml", "indent = 4\n");
    d.write("sub/.groovyfmt.toml", "indent = 2\n");
    d.write("A.groovy", UGLY);
    d.write("sub/B.groovy", UGLY);
    d.write("sub/deep/C.groovy", UGLY);
    let w = run(&d.0, &[], None);
    assert_eq!(w.status.code(), Some(0), "{}", stderr(&w));
    assert_eq!(d.read("A.groovy"), PRETTY);
    assert_eq!(d.read("sub/B.groovy"), TWO);
    assert_eq!(d.read("sub/deep/C.groovy"), TWO);
    let c = run(&d.0, &["--check", "-v"], None);
    assert_eq!(c.status.code(), Some(0), "idempotent: {}", stderr(&c));
    let cfgs = config_lines(&c);
    assert_eq!(cfgs.len(), 2, "{}", stderr(&c));
    assert!(
        cfgs[0].ends_with("/.groovyfmt.toml") && !cfgs[0].contains("sub"),
        "{cfgs:?}"
    );
    assert!(cfgs[1].ends_with("/sub/.groovyfmt.toml"), "{cfgs:?}");

    // --config and --indent override both
    d.write("custom.toml", "indent = 2\n");
    let o = run(&d.0, &["--check", "--config", "custom.toml"], None);
    assert_eq!(stdout(&o), "A.groovy\n", "{}", stderr(&o));
    let o = run(&d.0, &["--check", "--indent", "2"], None);
    assert_eq!(stdout(&o), "A.groovy\n", "{}", stderr(&o));
    let o = run(&d.0, &["--check", "--indent=4"], None);
    assert_eq!(
        stdout(&o),
        "sub/B.groovy\nsub/deep/C.groovy\n",
        "{}",
        stderr(&o)
    );
}

#[test]
fn nested_config_excludes_and_lint_apply_only_inside_it() {
    let d = Dir::new("nestedexcl");
    let import = "import a.b.Unused\n";
    d.write("gen/G.groovy", UGLY);
    d.write("sub/gen/G.groovy", UGLY);
    d.write(
        "sub/.groovyfmt.toml",
        "exclude = [\"gen\"]\n[lint]\nUnusedImport = false\n",
    );
    d.write("I.groovy", import);
    d.write("sub/I.groovy", import);
    let c = run(&d.0, &["--check"], None);
    assert_eq!(stdout(&c), "gen/G.groovy\n", "{}", stderr(&c));
    let named = run(&d.0, &["--check", "sub/gen/G.groovy", "gen/G.groovy"], None);
    assert_eq!(stdout(&named), "gen/G.groovy\n", "{}", stderr(&named));
    let l = run(&d.0, &["--lint"], None);
    assert_eq!(l.status.code(), Some(1), "{}", stderr(&l));
    assert_eq!(
        stdout(&l),
        "I.groovy:1:1: UnusedImport: The [a.b.Unused] import is never referenced (fixable)\n"
    );
}

#[test]
fn excluded_subtree_config_is_never_read() {
    let d = Dir::new("exclsub");
    d.write(".groovyfmt.toml", "exclude = [\"sub/**\", \"vendor\"]\n");
    d.write("sub/.groovyfmt.toml", "indent = \n");
    d.write("sub/S.groovy", UGLY);
    d.write("vendor/x/.groovyfmt.toml", "indent = 2\n");
    d.write("vendor/x/V.groovy", UGLY);
    // nor one that governs no Groovy file
    d.write("docs/.groovyfmt.toml", "indent = \n");
    d.write("docs/notes.txt", "");
    d.write("A.groovy", UGLY);
    let w = run(&d.0, &[], None);
    assert_eq!(w.status.code(), Some(0), "{}", stderr(&w));
    assert_eq!(stderr(&w), "reformatted 1 of 1 files\n");
    assert_eq!(d.read("A.groovy"), PRETTY);
    assert_eq!(d.read("sub/S.groovy"), UGLY);
    let l = run(&d.0, &["--lint"], None);
    assert_eq!(l.status.code(), Some(0), "{}", stderr(&l));
    // named files (pre-commit) and editor buffers in an excluded subtree with its own config
    let named = ["sub/S.groovy", "vendor/x/V.groovy", "vendor/x", "sub"];
    for arg in named {
        let c = run(&d.0, &["--check", arg], None);
        assert_eq!(c.status.code(), Some(0), "{arg}: {}", stderr(&c));
        assert_eq!(stderr(&c), "would reformat 0 of 0 files\n", "{arg}");
        let o = run(&d.0, &["--stdin", "--stdin-filepath", arg], Some(UGLY));
        assert_eq!(o.status.code(), Some(0), "{arg}: {}", stderr(&o));
        assert_eq!(stdout(&o), UGLY, "{arg}");
    }
    let from_sub = run(&d.0.join("vendor/x"), &["--check", "."], None);
    assert_eq!(stderr(&from_sub), "would reformat 0 of 0 files\n");
    assert_eq!(d.read("vendor/x/V.groovy"), UGLY);
}

#[test]
fn broken_nested_config_governing_a_file_is_fatal_once() {
    let d = Dir::new("brokennested");
    d.write(".groovyfmt.toml", "indent = 4\n");
    d.write("sub/.groovyfmt.toml", "indnet = 2\n");
    d.write("sub/S.groovy", UGLY);
    d.write("sub/T.groovy", UGLY);
    d.write("A.groovy", UGLY);
    let runs: [&[&str]; 3] = [&["--check"], &[], &["--lint"]];
    for args in runs {
        let o = run(&d.0, args, None);
        assert_eq!(o.status.code(), Some(2), "{args:?}: {}", stderr(&o));
        let err = stderr(&o);
        assert_eq!(err.matches("unknown key `indnet`").count(), 1, "{err}");
        assert!(err.contains("sub/.groovyfmt.toml: unknown key"), "{err}");
    }
    assert_eq!(d.read("A.groovy"), UGLY, "nothing written");
    // --config replaces discovery, so the broken file isn't read
    let o = run(&d.0, &["--check", "--config", ".groovyfmt.toml"], None);
    assert_eq!(o.status.code(), Some(1), "{}", stderr(&o));
}

#[test]
fn stdout_is_never_newline_translated() {
    // Windows must not turn `\n` into `\r\n` on a pipe: --stdin and --diff byte for byte
    let d = Dir::new("newlines");
    let crlf = "class W {\r\ndef f() {}\r\n}\r\n";
    let o = run(&d.0, &["--stdin"], Some(crlf));
    assert_eq!(stdout(&o), "class W {\r\n    def f() {}\r\n}\r\n");
    let o = run(&d.0, &["--stdin"], Some(UGLY));
    assert_eq!(stdout(&o), PRETTY);
    d.write("W.groovy", crlf);
    let o = run(&d.0, &["--check", "--diff"], None);
    assert_eq!(
        stdout(&o),
        "--- a/W.groovy\n+++ b/W.groovy\n@@ -1,3 +1,3 @@\n class W {\r\n-def f() {}\r\n+    def f() {}\r\n }\r\n"
    );
}

#[test]
fn long_paths_work() {
    // over Windows' old 260-character limit on its own
    let d = Dir::new("long");
    let parts: Vec<String> = (0..20)
        .map(|i| format!("a-directory-with-a-long-name-{i:02}"))
        .collect();
    let rel = format!("{}/A.groovy", parts.join("/"));
    assert!(rel.len() > 600);
    d.write(&rel, UGLY);
    let o = run(&d.0, &["--check"], None);
    assert_eq!(o.status.code(), Some(1), "{}", stderr(&o));
    assert_eq!(stdout(&o), format!("{rel}\n"));
    let w = run(&d.0, &[&rel], None);
    assert_eq!(w.status.code(), Some(0), "{}", stderr(&w));
    assert_eq!(d.read(&rel), PRETTY);
}

// The Windows side of the unix-only tests above: what groovyfmt does there instead, as
// docs/windows.md describes it.

/// The names in `dir`.
#[cfg(windows)]
fn listing(dir: &Path) -> Vec<std::ffi::OsString> {
    let mut v: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    v.sort();
    v
}

/// write_and_walk_failures_exit_2 and json_records_unreadable_files_as_errors: no mode
/// bits, but read-only files and files other programs hold open.
#[cfg(windows)]
#[test]
fn windows_read_only_and_held_files_are_errors_and_stay_whole() {
    use std::os::windows::fs::OpenOptionsExt;
    let d = Dir::new("winheld");
    let ro = d.write("ReadOnly.groovy", UGLY);
    d.write("Ok.groovy", UGLY);
    let writable = std::fs::metadata(&ro).unwrap().permissions();
    let mut perms = writable.clone();
    perms.set_readonly(true);
    std::fs::set_permissions(&ro, perms).unwrap();
    let w = run(&d.0, &[], None);
    std::fs::set_permissions(&ro, writable).unwrap();
    assert_eq!(w.status.code(), Some(2), "{}", stderr(&w));
    assert!(
        stderr(&w).contains("groovyfmt: ReadOnly.groovy: file is read-only\n"),
        "{}",
        stderr(&w)
    );
    assert_eq!(d.read("ReadOnly.groovy"), UGLY);
    assert_eq!(d.read("Ok.groovy"), PRETTY, "other files still formatted");

    // open elsewhere with no sharing at all: it can't be read, so it is an error
    let h = d.write("Held.groovy", UGLY);
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&h)
        .unwrap();
    let o = run(
        &d.0,
        &["--lint", "--output-format", "json", "Held.groovy"],
        None,
    );
    assert_eq!(o.status.code(), Some(2), "{}", stderr(&o));
    assert!(
        stdout(&o).contains(r#"{"path":"Held.groovy","status":"error","skip_reason":""#)
            && stdout(&o).contains("(os error 32)"),
        "{}",
        stdout(&o)
    );
    drop(held);
    // open for reading only: groovyfmt reads it, but can't replace it
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1) // FILE_SHARE_READ
        .open(&h)
        .unwrap();
    let w = run(&d.0, &["Held.groovy"], None);
    drop(held);
    assert_eq!(w.status.code(), Some(2), "{}", stderr(&w));
    assert!(
        stderr(&w).starts_with("groovyfmt: Held.groovy: ")
            && stderr(&w).ends_with("\nreformatted 0 of 1 files\n"),
        "{}",
        stderr(&w)
    );
    assert_eq!(d.read("Held.groovy"), UGLY, "whole, never half written");
    assert!(
        listing(&d.0)
            .iter()
            .all(|n| !n.to_string_lossy().contains(".groovyfmt-")),
        "no temp files left behind"
    );
    let w = run(&d.0, &["Held.groovy"], None);
    assert_eq!(w.status.code(), Some(0), "{}", stderr(&w));
    assert_eq!(d.read("Held.groovy"), PRETTY);
}

/// hard_links_stay_linked: std can't count a file's links on Windows, so the rename splits
/// them and the other name keeps the old text.
#[cfg(windows)]
#[test]
fn windows_hard_links_are_split_by_the_rewrite() {
    let d = Dir::new("winhard");
    let h = d.write("H.groovy", UGLY);
    std::fs::hard_link(&h, d.0.join("H2.groovy")).unwrap();
    let w = run(&d.0, &["H.groovy"], None);
    assert_eq!(w.status.code(), Some(0), "{}", stderr(&w));
    assert_eq!(d.read("H.groovy"), PRETTY);
    assert_eq!(d.read("H2.groovy"), UGLY);
    let f = d.write("F.groovy", "f = 1;\n");
    std::fs::hard_link(&f, d.0.join("F2.groovy")).unwrap();
    let o = run(&d.0, &["--lint", "--fix", "F.groovy"], None);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert_eq!(d.read("F.groovy"), "f = 1\n");
    assert_eq!(d.read("F2.groovy"), "f = 1;\n");
}

/// A symlink that Windows APIs report as one. Making one needs the privilege (or Developer
/// Mode) on Windows; under Wine the call succeeds but the link isn't seen as one, so the
/// symlink tests can't say anything there and stop.
#[cfg(windows)]
fn win_symlink(target: &Path, link: &Path, dir: bool) -> bool {
    let made = if dir {
        std::os::windows::fs::symlink_dir(target, link)
    } else {
        std::os::windows::fs::symlink_file(target, link)
    };
    let seen = std::fs::symlink_metadata(link).is_ok_and(|m| m.is_symlink());
    if !seen {
        eprintln!("no symlink this system reports as one ({made:?}): nothing to test");
    }
    seen
}

/// The symlink tests: a named link (to a file or a directory) whose target is outside the
/// working directory is not written through, one inside is, and the walk follows none.
#[cfg(windows)]
#[test]
fn windows_symlink_arguments_never_rewrite_outside_the_working_directory() {
    let d = Dir::new("winlink");
    let out = Dir::new("winlinkout");
    let target = out.write("Real.groovy", UGLY);
    out.write("V.groovy", UGLY);
    if !win_symlink(&target, &d.0.join("x.groovy"), false) {
        return;
    }
    d.write("real/In.groovy", UGLY);
    assert!(win_symlink(
        Path::new(r"real\In.groovy"),
        &d.0.join("in.groovy"),
        false
    ));
    assert!(win_symlink(&out.0, &d.0.join("vendor"), true));
    assert!(win_symlink(Path::new("."), &d.0.join("loop"), true));
    d.write("A.groovy", UGLY);
    let w = run(&d.0, &["x.groovy", "vendor", "in.groovy", "A.groovy"], None);
    assert_eq!(w.status.code(), Some(2), "{}", stderr(&w));
    for arg in ["x.groovy", "vendor"] {
        assert!(
            stderr(&w).contains(&format!(
                "groovyfmt: {arg}: symlink target is outside the working directory, not formatted\n"
            )),
            "{}",
            stderr(&w)
        );
    }
    assert_eq!(out.read("Real.groovy"), UGLY);
    assert_eq!(out.read("V.groovy"), UGLY);
    assert_eq!(
        d.read("real/In.groovy"),
        PRETTY,
        "a link inside is followed"
    );
    assert!(
        std::fs::symlink_metadata(d.0.join("in.groovy"))
            .unwrap()
            .is_symlink()
    );
    assert_eq!(d.read("A.groovy"), PRETTY);
    d.write("B.groovy", UGLY);
    let c = run(&d.0, &["--check"], None);
    assert_eq!(
        stdout(&c),
        "B.groovy\n",
        "links inside the walk are not followed"
    );
}

/// file_name_cannot_start_a_report_line_with_colons and the file names Windows itself
/// refuses or rewrites: device names, `:`, trailing dots.
#[cfg(windows)]
#[test]
fn windows_names_windows_refuses_are_errors() {
    let d = Dir::new("winnames");
    d.write("A.groovy", UGLY);
    let before = listing(&d.0);
    let o = run(&d.0, &["--lint", "::warning title=x::y.groovy"], None);
    assert_eq!(o.status.code(), Some(2), "{}", stderr(&o));
    let all = stdout(&o) + &stderr(&o);
    assert!(all.lines().all(|l| !l.starts_with("::")), "{all}");
    // device names are never formatted, created, or read until a console answers
    for n in ["CON", "NUL", "AUX", "COM1", "con.groovy", r"sub\NUL"] {
        for args in [&["--check", n][..], &[n], &["--lint", n]] {
            let o = run(&d.0, args, None);
            assert!(matches!(o.status.code(), Some(0 | 2)), "{args:?}: {o:?}");
            assert_eq!(stdout(&o), "", "{args:?}");
        }
    }
    // Windows drops a trailing dot: `A.groovy.` is A.groovy
    let o = run(&d.0, &["A.groovy."], None);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert_eq!(d.read("A.groovy"), PRETTY);
    assert_eq!(listing(&d.0), before, "nothing created");
}

/// Paths typed the Windows way still print with `/`, and a `/` glob from a config written
/// on Linux excludes them.
#[cfg(windows)]
#[test]
fn windows_backslash_and_drive_letter_paths_print_with_slashes() {
    let d = Dir::new("winpaths");
    d.write("src/A.groovy", UGLY);
    d.write("gen/G.groovy", UGLY);
    d.write(".groovyfmt.toml", "exclude = [\"gen/**\"]\n");
    let o = run(
        &d.0,
        &[
            "--check",
            r"src\A.groovy",
            r"gen\G.groovy",
            "src/A.groovy",
            r".\src\A.groovy",
        ],
        None,
    );
    assert_eq!(o.status.code(), Some(1), "{}", stderr(&o));
    assert_eq!(stdout(&o), "src/A.groovy\n", "once, and gen excluded");
    let walked = run(&d.0, &["--check", "."], None);
    assert_eq!(stdout(&walked), "src/A.groovy\n");
    // absolute, with a lowercase drive letter
    let abs = d.0.join(r"src\A.groovy").to_str().unwrap().to_string();
    let abs = abs[..1].to_ascii_lowercase() + &abs[1..];
    let gen_abs = d.0.join(r"gen\G.groovy").to_str().unwrap().to_string();
    let gen_abs = gen_abs[..1].to_ascii_lowercase() + &gen_abs[1..];
    let o = run(&d.0, &["--check", &abs, &gen_abs], None);
    assert_eq!(stdout(&o), format!("{}\n", abs.replace('\\', "/")));
    let o = run(&d.0, &["--check", "--diff", r"src\A.groovy"], None);
    assert!(
        stdout(&o).starts_with("--- a/src/A.groovy\n+++ b/src/A.groovy\n"),
        "{}",
        stdout(&o)
    );
    let o = run(
        &d.0,
        &["--check", "--output-format", "json", r"src\A.groovy"],
        None,
    );
    assert!(
        stdout(&o).contains(r#"{"path":"src/A.groovy","status":"would_reformat""#),
        "{}",
        stdout(&o)
    );
    let o = run(
        &d.0,
        &["--check", "--output-format", "github", r"src\A.groovy"],
        None,
    );
    assert!(
        stdout(&o).starts_with("::error file=src/A.groovy::"),
        "{}",
        stdout(&o)
    );
    let o = run(
        &d.0.join("src"),
        &["--check", "-v", r"..\src\A.groovy"],
        None,
    );
    let err = stderr(&o);
    assert!(err.contains("config: ") && !err.contains('\\'), "{err}");
    assert_eq!(stdout(&o), "../src/A.groovy\n");
}

/// syntax_messages_escape_names_and_quoted_source and
/// json_and_sarif_escape_hostile_names_and_messages: a Windows file name can't hold a
/// control character, `"` or `\`, but `##[`, `%`, `#` and non-ASCII, and quoted source
/// anything.
#[cfg(windows)]
#[test]
fn windows_reports_escape_names_and_quoted_source() {
    let d = Dir::new("winesc");
    d.write("x##[error] é.groovy", "f(a b '##[e]\x07')\n");
    let o = run(&d.0, &["--syntax"], None);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(
        stdout(&o),
        "x##\\[error] é.groovy:1:7: could not parse: unexpected `'##\\[e]\\u{7}'` in an argument list\n"
    );
    let g = run(&d.0, &["--syntax", "--output-format", "github"], None);
    assert!(
        stdout(&g).starts_with("::warning file=x##\\[error] é.groovy")
            && stdout(&g)
                .lines()
                .all(|l| !l.contains("##[") && !l.contains('\x07')),
        "{}",
        stdout(&g)
    );

    let d = Dir::new("winjsonesc");
    d.write(
        "q##[e]é%#.groovy",
        "def m = ['\"##[x]é\x1b': 1, '\"##[x]é\x1b': 2]\n",
    );
    let o = run(&d.0, &["--lint", "--output-format", "json"], None);
    assert_eq!(o.status.code(), Some(1), "{}", stderr(&o));
    let s = stdout(&o);
    let lb = "\\u005b";
    assert!(
        s.contains(&format!(
            r#"{{"path":"q##{lb}e]é%#.groovy","status":"unchanged","#
        )),
        "{s}"
    );
    let message =
        format!("\"message\":\"Key `\\\"##{lb}x]é\\u001b` appears more than once in this map\"");
    assert!(s.contains(&message), "{s}");
    let sarif = stdout(&run(&d.0, &["--lint", "--output-format", "sarif"], None));
    assert!(
        sarif.contains(r#""uri":"q%23%23%5Be%5D%C3%A9%25%23.groovy""#),
        "{sarif}"
    );
    for out in [s, sarif] {
        assert!(!out.contains("##["), "{out}");
        assert!(!out.chars().any(|c| c.is_control() && c != '\n'), "{out:?}");
    }
}

/// diffs_never_print_control_characters_or_workflow_commands, without the file names
/// Windows refuses.
#[cfg(windows)]
#[test]
fn windows_diffs_withhold_unsafe_content_and_keep_crlf() {
    let d = Dir::new("windiff");
    d.write("a/A.groovy", "class A {\ndef s = '##[error]x'\n}\n");
    d.write("b/B.groovy", "class B {\ndef s = '\x1b[31m'\n}\n");
    d.write(
        "c/C.groovy",
        "class C {\n  def f() {\n    def s = '''\n::warning::x\n'''\n  g()\n  }\n}\n",
    );
    d.write("d/x##[e].groovy", UGLY);
    d.write("e/Ok.groovy", UGLY);
    let o = run(&d.0, &["--check", "--diff"], None);
    assert_eq!(o.status.code(), Some(1));
    let out = stdout(&o);
    for name in [
        "a/A.groovy",
        "b/B.groovy",
        "c/C.groovy",
        "d/x##\\[e].groovy",
    ] {
        assert!(
            out.contains(&format!("# groovyfmt: {name}: diff not shown, as the file name or a changed line holds a control character, a text direction control or a CI workflow command\n")),
            "{name}: {out}"
        );
    }
    assert!(
        out.contains("--- a/e/Ok.groovy\n+++ b/e/Ok.groovy\n"),
        "{out}"
    );
    assert!(!out.contains("##["), "{out}");
    d.write("g/W.groovy", "class W {\r\ndef f() {}\r\n}\r\n");
    let o = run(&d.0, &["--check", "--diff", r"g\W.groovy"], None);
    assert_eq!(
        stdout(&o),
        "--- a/g/W.groovy\n+++ b/g/W.groovy\n@@ -1,3 +1,3 @@\n class W {\r\n-def f() {}\r\n+    def f() {}\r\n }\r\n"
    );
}

#[test]
fn baseline_holds_back_recorded_violations_only() {
    let d = Dir::new("baseline");
    d.write("src/A.groovy", "import a.Unused\nx = 1;\n");
    // record, then nothing new: exit 0
    let o = run(&d.0, &["--lint", "--write-baseline"], None);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert!(stderr(&o).contains("wrote 2 violations in 1 files to .groovyfmt-baseline.json"));
    let doc = d.read(".groovyfmt-baseline.json");
    assert!(
        doc.starts_with("{\"version\":1,\"entries\":[\n{\"path\":\"src/A.groovy\""),
        "{doc}"
    );
    // without a baseline everything is reported; with one, nothing
    assert_eq!(run(&d.0, &["--lint"], None).status.code(), Some(1));
    let o = run(
        &d.0,
        &["--lint", "--baseline", ".groovyfmt-baseline.json"],
        None,
    );
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert!(
        stderr(&o).contains("0 violations in 1 files, 2 in the baseline"),
        "{}",
        stderr(&o)
    );
    // from the config; lines shifted above, a new violation below
    d.write(
        ".groovyfmt.toml",
        "baseline = \".groovyfmt-baseline.json\"\n",
    );
    d.write(
        "src/A.groovy",
        "// header\n\nimport a.Unused\nx = 1;\ny = 2;\n",
    );
    let o = run(&d.0, &["--lint"], None);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(
        stdout(&o),
        "src/A.groovy:5:6: UnnecessarySemicolon: Semicolons as line endings can be removed safely (fixable)\n"
    );
    // --fix leaves the baselined `;` alone and fixes the new one
    let o = run(&d.0, &["--lint", "--fix"], None);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert_eq!(
        d.read("src/A.groovy"),
        "// header\n\nimport a.Unused\nx = 1;\ny = 2\n"
    );
    // one fixed by hand: stale; --strict fails on it; rewriting drops it
    d.write("src/A.groovy", "import a.Unused\nx = 1\n");
    let o = run(&d.0, &["--lint"], None);
    assert_eq!(o.status.code(), Some(0));
    assert!(
        stderr(&o).contains("1 stale baseline entries"),
        "{}",
        stderr(&o)
    );
    assert_eq!(
        run(&d.0, &["--lint", "--strict"], None).status.code(),
        Some(1)
    );
    let o = run(&d.0, &["--lint", "--write-baseline"], None);
    assert!(stderr(&o).contains("wrote 1 violations"), "{}", stderr(&o));
    assert_eq!(
        run(&d.0, &["--lint", "--strict"], None).status.code(),
        Some(0)
    );
    // JSON leaves held-back violations out and counts them
    let o = run(&d.0, &["--lint", "--output-format", "json"], None);
    assert!(
        stdout(&o).contains("\"diagnostics\":0,\"baselined\":1,\"stale_baseline_entries\":0}"),
        "{}",
        stdout(&o)
    );
    // --baseline '' ignores it
    assert_eq!(
        run(&d.0, &["--lint", "--baseline", ""], None).status.code(),
        Some(1)
    );
    // a file renamed: its violations are new, its old entries stale
    std::fs::rename(d.0.join("src/A.groovy"), d.0.join("src/B.groovy")).unwrap();
    let o = run(&d.0, &["--lint"], None);
    assert_eq!(o.status.code(), Some(1));
    assert!(stdout(&o).starts_with("src/B.groovy:1:1: UnusedImport"));
}

#[test]
fn write_baseline_keeps_entries_of_files_not_linted_and_crlf_matches() {
    let d = Dir::new("baseline-partial");
    d.write("A.groovy", "import a.X\n");
    d.write("B.groovy", "import a.Y\r\nz = 1;\r\n");
    assert_eq!(
        run(&d.0, &["--lint", "--write-baseline=bl.json"], None)
            .status
            .code(),
        Some(0)
    );
    // rewriting from one file keeps the other's entries
    d.write("A.groovy", "x = 1\n");
    let o = run(
        &d.0,
        &["--lint", "--write-baseline=bl.json", "A.groovy"],
        None,
    );
    assert!(stderr(&o).contains("wrote 0 violations"), "{}", stderr(&o));
    let o = run(&d.0, &["--lint", "--baseline", "bl.json"], None);
    assert_eq!(o.status.code(), Some(0), "{}{}", stdout(&o), stderr(&o));
}

#[test]
fn bad_baselines_are_errors() {
    let d = Dir::new("baseline-bad");
    d.write("A.groovy", "x = 1\n");
    for (doc, why) in [
        ("not json", "byte"),
        ("{\"version\":9,\"entries\":[]}", "version 9"),
        ("{\"entries\":[]}", "no \"version\""),
    ] {
        d.write("bl.json", doc);
        let o = run(&d.0, &["--lint", "--baseline", "bl.json"], None);
        assert_eq!(o.status.code(), Some(2), "{doc}");
        assert!(stderr(&o).contains(why), "{doc}: {}", stderr(&o));
    }
    // a missing baseline named by the config is an error too
    d.write(".groovyfmt.toml", "baseline = \"missing.json\"\n");
    let o = run(&d.0, &["--lint"], None);
    assert_eq!(o.status.code(), Some(2));
    assert!(stderr(&o).contains("missing.json: "), "{}", stderr(&o));
    // the file isn't echoed: it is read and refused, not skipped for another reason
    std::fs::remove_file(d.0.join(".groovyfmt.toml")).unwrap();
    d.write("secret.json", "TOPSECRET\n");
    let o = run(&d.0, &["--lint", "--baseline", "secret.json"], None);
    assert_eq!(o.status.code(), Some(2), "{}", stderr(&o));
    assert!(stderr(&o).contains("secret.json: "), "{}", stderr(&o));
    assert!(!stderr(&o).contains("TOPSECRET"), "{}", stderr(&o));
}

#[test]
fn a_config_cannot_point_its_baseline_outside_its_tree() {
    let d = Dir::new("baseline-escape");
    d.write("repo/A.groovy", "import a.X\n");
    let repo = d.0.join("repo");
    for bad in [
        "../x.json",
        "/tmp/x.json",
        "a/../../x.json",
        "../../.github/workflows/x.yml",
    ] {
        d.write("repo/.groovyfmt.toml", &format!("baseline = \"{bad}\"\n"));
        let o = run(&repo, &["--lint", "--write-baseline"], None);
        assert_eq!(o.status.code(), Some(2), "{bad}");
        assert!(
            stderr(&o).contains("relative path inside"),
            "{bad}: {}",
            stderr(&o)
        );
    }
    assert!(!d.0.join("x.json").exists());
    // a nested config pointing above its own directory, at a baseline that exists
    d.write("repo/.groovyfmt.toml", "\n");
    d.write("repo/x.json", "{\"version\":1,\"entries\":[]}\n");
    d.write("repo/sub/.groovyfmt.toml", "baseline = \"../x.json\"\n");
    d.write("repo/sub/B.groovy", "x = 1\n");
    let o = run(&repo, &["--lint"], None);
    assert_eq!(o.status.code(), Some(2));
    assert!(
        stderr(&o).contains("relative path inside"),
        "{}",
        stderr(&o)
    );
    std::fs::remove_file(d.0.join("repo/sub/.groovyfmt.toml")).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        std::fs::create_dir_all(d.0.join("outside")).unwrap();
        // a symlinked directory and a symlink at the target, both leading out
        symlink(d.0.join("outside"), repo.join("ci")).unwrap();
        symlink(d.0.join("outside/t.json"), repo.join("t.json")).unwrap();
        for target in ["ci/x.json", "t.json"] {
            d.write(
                "repo/.groovyfmt.toml",
                &format!("baseline = \"{target}\"\n"),
            );
            let o = run(&repo, &["--lint", "--write-baseline"], None);
            assert_eq!(o.status.code(), Some(2), "{target}");
            assert!(
                stderr(&o).contains("must stay inside"),
                "{target}: {}",
                stderr(&o)
            );
            assert!(!d.0.join("outside/x.json").exists() && !d.0.join("outside/t.json").exists());
            // reading: the target exists and is a valid baseline, so only containment
            // refuses it
            d.write(
                &format!("outside/{}", &target[target.len() - 6..]),
                "{\"version\":1,\"entries\":[]}\n",
            );
            let o = run(&repo, &["--lint"], None);
            assert_eq!(o.status.code(), Some(2), "{target}: read");
            assert!(
                stderr(&o).contains("must stay inside"),
                "{target}: read: {}",
                stderr(&o)
            );
            std::fs::remove_file(d.0.join(format!("outside/{}", &target[target.len() - 6..])))
                .unwrap();
        }
    }
    // the normal case, and an explicit path anywhere: the user's choice
    d.write("repo/.groovyfmt.toml", "baseline = \"ci2/bl.json\"\n");
    std::fs::create_dir_all(repo.join("ci2")).unwrap();
    assert_eq!(
        run(&repo, &["--lint", "--write-baseline"], None)
            .status
            .code(),
        Some(0)
    );
    assert!(repo.join("ci2/bl.json").exists());
    let elsewhere = d.0.join("elsewhere.json");
    let o = run(
        &repo,
        &[
            "--lint",
            &format!("--write-baseline={}", elsewhere.display()),
        ],
        None,
    );
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert!(elsewhere.exists());
}

#[test]
fn baseline_options_need_lint() {
    let d = Dir::new("baseline-args");
    for args in [
        &["--check", "--baseline", "x"][..],
        &["--write-baseline"],
        &["--lint", "--fix", "--write-baseline"],
        &["--lint", "--output-format", "json", "--write-baseline"],
    ] {
        assert_eq!(run(&d.0, args, None).status.code(), Some(2), "{args:?}");
    }
}

/// The UnusedPrivateMethod and UnusedPrivateField reports of a `--lint` run, as
/// `file:line: name`.
fn unused_private(o: &Output) -> Vec<String> {
    stdout(o)
        .lines()
        .filter(|l| l.contains(": UnusedPrivate"))
        .map(|l| {
            let mut parts = l.split(':');
            let (file, line) = (parts.next().unwrap(), parts.next().unwrap());
            let name = l
                .split("The private ")
                .nth(1)
                .unwrap()
                .split(' ')
                .nth(1)
                .unwrap();
            format!("{file}:{line}: {name}")
        })
        .collect()
}

/// A project (a directory holding `.git`) with `files` in it.
fn project(name: &str, files: &[(&str, &str)]) -> Dir {
    let d = Dir::new(name);
    d.write(".git/HEAD", "ref: refs/heads/main\n");
    for (rel, text) in files {
        d.write(rel, text);
    }
    d
}

#[test]
fn private_members_used_from_another_file_are_not_reported() {
    // reduced from real projects where another file uses the member; each owner also has
    // one that nothing uses, which is still reported
    let cases: &[(&str, &str, &str, &str)] = &[
        // a method called on the class's instances
        (
            "ClassGenerator.groovy",
            "class ClassGenerator {\n    private def generateMethods(a) { a }\n    private def neverCalled() { 1 }\n}\n",
            "AppGenerator.groovy",
            "class AppGenerator {\n    def run() {\n        List<ClassGenerator> classes = [new ClassGenerator()]\n        classes.each({ it.generateMethods(1) })\n    }\n}\n",
        ),
        (
            "MethodGenerator.groovy",
            "class MethodGenerator {\n    private def addEvents() { 1 }\n    private def neverCalled() { 1 }\n}\n",
            "ClassGenerator.groovy",
            "class ClassGenerator {\n    def gen(List<MethodGenerator> ms) {\n        ms.each { it.addEvents() }\n    }\n}\n",
        ),
        // a Grails service, through its bean name
        (
            "PostProcessingService.groovy",
            "class PostProcessingService {\n    private List getLayerSampleInfo(String t) { [t] }\n    private List neverCalled() { [] }\n}\n",
            "OccurrenceController.groovy",
            "class OccurrenceController {\n    def postProcessingService\n    def show() {\n        [info: postProcessingService.getLayerSampleInfo('x')]\n    }\n}\n",
        ),
        // two methods of a class mixed in with @Mixin, called without a receiver
        (
            "BaseController.groovy",
            "class BaseController {\n    private authenticatedAccount(Closure c) { c(1) }\n    private authenticatedAdminPage(Closure c) { c(1, 2) }\n    private neverCalled() { 1 }\n}\n",
            "AccountController.groovy",
            "@Mixin(BaseController)\nclass AccountController {\n    def index() {\n        authenticatedAccount { a ->\n            a\n        }\n    }\n    def page() {\n        authenticatedAdminPage({ a, p -> p })\n    }\n}\n",
        ),
        // fields read from another class
        (
            "Repository.groovy",
            "class Repository {\n    private List packages = []\n    private int neverRead\n}\n",
            "Sync.groovy",
            "class Sync {\n    def check(Repository existingRepo) {\n        existingRepo.packages.size()\n    }\n}\n",
        ),
        (
            "Constants.groovy",
            "class Constants {\n    private static final int DEFAULT_HEALTHY_THRESHOLD = 2\n    private static final int neverRead = 3\n}\n",
            "OpSpec.groovy",
            "class OpSpec {\n    def 'uses it'() {\n        expect:\n        Constants.DEFAULT_HEALTHY_THRESHOLD == 2\n    }\n}\n",
        ),
        // a fixture's field another spec asserts on by name
        (
            "SimpleBean.groovy",
            "class SimpleBean {\n    private String privateField = 'x'\n    private String neverRead\n}\n",
            "BeanMarshallerSpec.groovy",
            "class BeanMarshallerSpec {\n    def 'private fields are left out'() {\n        given:\n        def json = marshal(new SimpleBean())\n        expect:\n        !json.containsKey('privateField')\n    }\n}\n",
        ),
    ];
    for (i, (owner, owner_src, user, user_src)) in cases.iter().enumerate() {
        let d = project(
            &format!("xfile{i}"),
            &[(owner, owner_src), (user, user_src)],
        );
        let all = unused_private(&run(&d.0, &["--lint"], None));
        assert_eq!(all.len(), 1, "{owner}: {all:?}");
        assert!(
            all[0].ends_with(" neverCalled") || all[0].ends_with(" neverRead"),
            "{all:?}"
        );
        // the same answer whichever files are named: the project is the other files
        assert_eq!(unused_private(&run(&d.0, &["--lint", owner], None)), all);
        assert_eq!(
            unused_private(&run(&d.0, &["--lint", owner, user], None)),
            all
        );
        // without the other file, the member is unused
        std::fs::remove_file(d.0.join(user)).unwrap();
        let alone = unused_private(&run(&d.0, &["--lint", owner], None));
        assert_eq!(
            alone.len(),
            if owner == &"BaseController.groovy" {
                3
            } else {
                2
            },
            "{alone:?}"
        );
    }
}

/// Hubitat makes one script of an app and the libraries it includes.
#[test]
fn private_methods_of_a_hubitat_library_used_in_another_file_are_not_reported() {
    let lib = "library(name: 'Lib', namespace: 'me', author: 'x')\nprivate def inApp() { 1 }\nprivate def inLib() { 1 }\nprivate def never() { 1 }\nclass C { private def helper() { 1 } }\n";
    let app = "#include me.Lib\ndefinition(name: 'App', namespace: 'me')\nprivate def fromLib() { 1 }\nprivate def unused() { 1 }\ndef f(x) { inApp() + x.helper() }\n";
    let other = "library (\n  name: 'Other',\n  namespace: 'me'\n)\ndef g() { [run: this.&inLib, x: fromLib()] }\n";
    let d = project(
        "hubitatlibrary",
        &[
            ("libraries/my-lib.groovy", lib),
            ("libraries/other-lib.groovy", other),
            ("my-app.groovy", app),
        ],
    );
    let found = [
        "libraries/my-lib.groovy:4: never",
        "libraries/my-lib.groovy:5: helper",
        "my-app.groovy:4: unused",
    ];
    assert_eq!(unused_private(&run(&d.0, &["--lint", "."], None)), found);
    // outside a project nothing tells what else is in the script
    std::fs::remove_dir_all(d.0.join(".git")).unwrap();
    let o = run(&d.0, &["--lint", "."], None);
    assert_eq!(unused_private(&o), ["libraries/my-lib.groovy:5: helper"]);
}

/// #237: a build script's top-level methods are the project's, so another build script
/// calls them as `rootProject.f()`, `project(':a').f()`, `parent.f()` or bare (AnExplorer).
#[test]
fn build_script_methods_called_from_another_build_script_are_not_reported() {
    let root = "private Integer generateVersionCode(Integer v) { 100 + v }\nprivate def viaProject() { 1 }\nprivate def viaParent() { 1 }\nprivate def bare() { 1 }\nprivate def neverCalled() { 1 }\n";
    let sub = "println rootProject.generateVersionCode(1)\nprintln project(':').viaProject()\nprintln parent.viaParent()\nprintln bare()\n";
    let d = project(
        "buildscriptmethods",
        &[
            ("settings.gradle", "include 'app'\n"),
            ("build.gradle", root),
            ("app/build.gradle", sub),
        ],
    );
    let o = run(&d.0, &["--lint", "."], None);
    assert_eq!(unused_private(&o), ["build.gradle:5: neverCalled"]);
    // named alone, the other scripts are still read
    let o = run(&d.0, &["--lint", "build.gradle"], None);
    assert_eq!(unused_private(&o), ["build.gradle:5: neverCalled"]);
    // a build outside git, with no config: its settings.gradle marks the build
    std::fs::remove_dir_all(d.0.join(".git")).unwrap();
    let o = run(&d.0, &["--lint", "."], None);
    assert_eq!(unused_private(&o), ["build.gradle:5: neverCalled"]);
    // a name used only in a Groovy source, or a method of a class in a build script, is
    // still looked up as before: by its owner
    let d = project(
        "buildscriptclass",
        &[
            (
                "build.gradle",
                "class C { private def helper() { 1 } }\nprivate def onlyInSrc() { 1 }\n",
            ),
            ("other.gradle", "println x.helper()\n"),
            ("src/A.groovy", "class A { def f(x) { x.onlyInSrc() } }\n"),
        ],
    );
    let o = run(&d.0, &["--lint", "."], None);
    assert_eq!(
        unused_private(&o),
        ["build.gradle:1: helper", "build.gradle:2: onlyInSrc"]
    );
}

#[test]
fn private_members_need_a_file_that_names_their_class() {
    let d = project(
        "xfile-names",
        &[
            (
                "src/A.groovy",
                "class A {\n    private void run() { }\n    private int count\n}\n",
            ),
            // another class with the same names: not a use
            (
                "src/B.groovy",
                "class B {\n    def run() { }\n    def f(x) { x.count + x.run() }\n}\n",
            ),
            // a copy of A in another module calls its own `run`
            (
                "other/A.groovy",
                "class A {\n    private void run() { }\n    def f() { this.run() }\n}\n",
            ),
        ],
    );
    let want = ["src/A.groovy:2: run", "src/A.groovy:3: count"];
    assert_eq!(unused_private(&run(&d.0, &["--lint"], None)), want);
    assert_eq!(
        unused_private(&run(&d.0, &["--lint", "src/A.groovy"], None)),
        want
    );
    assert_eq!(
        unused_private(&run(&d.0.join("src"), &["--lint", "A.groovy"], None)),
        ["A.groovy:2: run", "A.groovy:3: count"]
    );
    // a suppression comment and a baseline still hold back what is reported
    d.write(
        "src/A.groovy",
        "class A {\n    private void run() { } // groovyfmt-ignore UnusedPrivateMethod\n    private int count\n}\n",
    );
    assert_eq!(
        unused_private(&run(&d.0, &["--lint"], None)),
        ["src/A.groovy:3: count"]
    );
    let o = run(&d.0, &["--lint", "--write-baseline"], None);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    let base = ["--lint", "--baseline", ".groovyfmt-baseline.json"];
    let o = run(&d.0, &[&base[..], &["src/A.groovy"]].concat(), None);
    assert_eq!(o.status.code(), Some(0), "{}", stdout(&o));
    assert!(stderr(&o).contains("1 in the baseline"), "{}", stderr(&o));
}

#[test]
fn a_method_after_a_comment_and_an_annotation_is_a_method() {
    // #122: a member, a comment, then an annotated method with a modifier and a return
    // type was read as a field named after the return type
    let cases: &[(&str, &[&str])] = &[
        (
            "class A {\n    def x = 1\n    // doc\n    @Deprecated\n    private boolean isLeaf() {\n        true\n    }\n}\n",
            &["A.groovy:5: isLeaf"],
        ),
        (
            "class A {\n    def x = 1\n    /** doc */\n    @Deprecated\n    private String isLeaf() { 'a' }\n}\n",
            &["A.groovy:5: isLeaf"],
        ),
        (
            "class A {\n    def x = 1\n    /** javadoc */ @SuppressWarnings('Instanceof') private static boolean isLeaf(Object n) { n }\n}\n",
            &["A.groovy:3: isLeaf"],
        ),
        // called, so nothing is reported
        (
            "class A {\n    def x = 1\n    // doc\n    @Deprecated\n    private boolean isLeaf() {\n        true\n    }\n    def f() { isLeaf() }\n}\n",
            &[],
        ),
    ];
    for (i, (src, want)) in cases.iter().enumerate() {
        let d = project(&format!("issue122-{i}"), &[("A.groovy", src)]);
        let o = run(&d.0, &["--lint"], None);
        assert_eq!(unused_private(&o), *want, "{src}");
        assert!(!stdout(&o).contains("UnusedPrivateField"), "{}", stdout(&o));
        if !want.is_empty() {
            assert!(stdout(&o).contains("UnusedPrivateMethod"), "{}", stdout(&o));
        }
    }
}

#[test]
fn excluded_files_and_files_past_the_caps_decide_nothing() {
    let owner = "class A {\n    private void run() { }\n}\n";
    let user = "class B {\n    def f(A a) { a.run() }\n}\n";
    // an excluded file is not the project's, and a use there doesn't count
    let d = project(
        "xfile-exclude",
        &[("A.groovy", owner), ("gen/B.groovy", user)],
    );
    assert_eq!(
        unused_private(&run(&d.0, &["--lint", "A.groovy"], None)),
        [] as [&str; 0]
    );
    d.write(".groovyfmt.toml", "exclude = [\"gen\"]\n");
    assert_eq!(
        unused_private(&run(&d.0, &["--lint", "A.groovy"], None)),
        ["A.groovy:2: run"]
    );
    // a file over the size limit can't be scanned, so the rules stay quiet
    let d = project("xfile-cap", &[("A.groovy", owner)]);
    assert_eq!(
        unused_private(&run(&d.0, &["--lint", "A.groovy"], None)),
        ["A.groovy:2: run"]
    );
    d.write("Big.groovy", &" ".repeat(10 * 1024 * 1024 + 1));
    let o = run(&d.0, &["--lint", "A.groovy"], None);
    assert_eq!(unused_private(&o), [] as [&str; 0], "{}", stdout(&o));
}

#[cfg(unix)]
#[test]
fn symlinks_out_of_the_project_are_not_followed() {
    let d = Dir::new("xfile-link");
    d.write(
        "outside/B.groovy",
        "class B {\n    def f(A a) { a.run() }\n}\n",
    );
    d.write("proj/.git/HEAD", "");
    d.write(
        "proj/A.groovy",
        "class A {\n    private void run() { }\n}\n",
    );
    std::os::unix::fs::symlink(d.0.join("outside"), d.0.join("proj/dir")).unwrap();
    std::os::unix::fs::symlink(d.0.join("outside/B.groovy"), d.0.join("proj/L.groovy")).unwrap();
    let proj = d.0.join("proj");
    let want = ["A.groovy:2: run"];
    assert_eq!(
        unused_private(&run(&proj, &["--lint", "A.groovy"], None)),
        want
    );
    assert_eq!(unused_private(&run(&proj, &["--lint", "."], None)), want);
}

/// `--import-codenarc` on real configurations, copied unchanged from their projects, each under
/// the Apache License 2.0: geb (gradle/codenarc/rulesets.groovy), betamax
/// (config/codenarc/codenarc.xml), job-dsl-plugin (config/codenarc/rules.groovy and
/// rules-test.groovy, which reads the first through `file:`), nf-schema (.groovylintrc.json)
/// and Apache OFBiz (config/codenarc/codenarc.groovy). The expected output is
/// tests/codenarc/<project>.toml; after checking a change, GROOVYFMT_BLESS=1 rewrites it.
#[test]
fn import_codenarc_real_configs() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/codenarc");
    for (project, file) in [
        ("geb", "gradle/codenarc/rulesets.groovy"),
        ("betamax", "config/codenarc/codenarc.xml"),
        ("job-dsl-plugin", "config/codenarc/rules-test.groovy"),
        ("nf-schema", ".groovylintrc.json"),
        ("ofbiz-framework", "config/codenarc/codenarc.groovy"),
    ] {
        let o = run(&dir.join(project), &["--import-codenarc", file], None);
        assert!(o.status.success(), "{project}: {}", stderr(&o));
        let golden = dir.join(format!("{project}.toml"));
        if std::env::var_os("GROOVYFMT_BLESS").is_some() {
            std::fs::write(&golden, stdout(&o)).unwrap();
        }
        assert_eq!(
            stdout(&o),
            std::fs::read_to_string(&golden).unwrap(),
            "{project}"
        );
        // the output is a config groovyfmt accepts
        let r = run(
            &dir,
            &["--rules", "--config", golden.to_str().unwrap()],
            None,
        );
        assert!(r.status.success(), "{project}: {}", stderr(&r));
    }
}

/// A `.groovylintrc.json` that turns two rules on, and some that groovyfmt doesn't use.
const NPM: &str = r#"{ // as npm-groovy-lint has it
  "extends": "recommended-jenkinsfile",
  "rules": {
    "UnnecessarySemicolon": "error",
    "jenkins.CpsCallFromNonCpsMethod": "error",
    "imports.UnusedImport": { "enabled": false },
    "formatting.Indentation": { "spacesPerIndentLevel": 2 }
  }
}"#;

/// npm-groovy-lint lints `*.nf`, so `--lint` does where its configuration is in use.
#[test]
fn nextflow_files_are_linted_with_npm_groovy_lints_configuration() {
    let d = Dir::new("npm-nf");
    let src = "def x = 1;\n";
    for f in ["main.nf", "sub/a.nf", "own/b.nf", "A.groovy"] {
        d.write(f, src);
    }
    let npm = "{\"rules\": {\"UnnecessarySemicolon\": \"error\"}}";
    d.write(".groovylintrc.json", npm);
    d.write(
        "own/.groovyfmt.toml",
        "[lint]\nUnnecessarySemicolon = true\n",
    );
    let found = |args: &[&str]| {
        let out = stdout(&run(&d.0, args, None));
        let files = out.lines().filter_map(|l| l.split(':').next());
        files.map(String::from).collect::<Vec<_>>()
    };
    assert_eq!(found(&["--lint"]), ["A.groovy", "main.nf", "sub/a.nf"]);
    // named, it is linted too; under another configuration it is no Groovy file, as before
    assert_eq!(found(&["--lint", "main.nf"]), ["main.nf"]);
    assert_eq!(found(&["--lint", "own/b.nf"]), [""; 0]);
    assert_eq!(
        found(&["--lint", "--config", "own/.groovyfmt.toml"]),
        ["A.groovy"]
    );
    // converted, they are no longer linted, and the result says so
    let convert = |args: &[&str]| stdout(&run(&d.0, args, None));
    let out = convert(&["--import-codenarc", ".groovylintrc.json"]);
    assert!(
        out.contains("# There are Nextflow files (*.nf) here."),
        "{out}"
    );
    d.write(
        "rules.xml",
        "<ruleset><rule class='org.codenarc.rule.basic.DeadCodeRule'/></ruleset>",
    );
    d.write("other/.groovylintrc.json", npm);
    for f in ["rules.xml", "other/.groovylintrc.json"] {
        assert!(
            !convert(&["--import-codenarc", f]).contains("Nextflow"),
            "{f}"
        );
    }
}

/// `.nf` files are formatted where npm-groovy-lint would, and where one is named.
#[test]
fn nextflow_files_are_formatted() {
    let d = Dir::new("nf-format");
    let src = "process a {\n  input:\n  x: Path?\n  script:\n   f( 1 )  \n}\n";
    let want = "process a {\n    input:\n    x: Path?\n    script:\n   f( 1 )  \n}\n";
    let npm = "{\"rules\": {\"Indentation\": {\"spacesPerIndentLevel\": 4}}}";
    d.write("npm/.groovylintrc.json", npm);
    d.write("own/.groovyfmt.toml", "indent = 4\n");
    let files = ["npm/a.nf", "own/b.nf", "none/c.nf"];
    let reset = || files.iter().for_each(|f| drop(d.write(f, src)));
    reset();
    let checked = |args: &[&str]| {
        let args = [&["--check"], args].concat();
        let o = run(&d.0, &args, None);
        let out = stdout(&o) + &stderr(&o);
        let of = |f: &&str| out.contains(*f);
        files.into_iter().filter(of).collect::<Vec<_>>()
    };
    assert_eq!(checked(&["."]), ["npm/a.nf"]);
    assert_eq!(checked(&["own", "none"]), [""; 0]);
    assert_eq!(checked(&files), files);
    assert_eq!(checked(&["none", "none/c.nf"]), ["none/c.nf"]);
    // the search takes and leaves the same files when it writes
    assert!(run(&d.0, &["."], None).status.success());
    assert_eq!(files.map(|f| d.read(f)), [want, src, src]);
    assert!(run(&d.0, &files, None).status.success());
    assert_eq!(files.map(|f| d.read(f)), [want; 3]);
    assert_eq!(checked(&files), [""; 0]);
    // an `exclude` holds for a named file too
    reset();
    d.write("own/.groovyfmt.toml", "exclude = [\"*.nf\"]\n");
    assert_eq!(checked(&["own/b.nf"]), [""; 0]);
    let stdin = ["--stdin", "--stdin-filepath", "none/c.nf"];
    assert_eq!(stdout(&run(&d.0, &stdin, Some(src))), want);
    // named without formatting, it is no Groovy file, as before
    let o = run(&d.0, &["--syntax", "-v", "none/c.nf"], None);
    let all = stdout(&o) + &stderr(&o);
    assert!(all.contains("not a Groovy file"), "{all}");
}

/// Nextflow's types, which aren't Groovy, are read in a `.nf` file, and nowhere else.
#[test]
fn nextflow_types_are_read_in_nextflow_files() {
    let d = Dir::new("nf-types");
    let src = "import a.B\nparams {\n    names: List<B> = ['a'];\n    index: Path?\n}\ndef f(n: Integer) -> Boolean {\n    def x: int = 1;\n    n > 0\n}\n";
    d.write("main.nf", src);
    d.write("a.groovy", src);
    let npm = "{\"rules\": {\"UnnecessarySemicolon\": \"error\", \"UnusedVariable\": \"error\"}}";
    d.write(".groovylintrc.json", npm);
    let lint = |args: &[&str], stdin| {
        let out = stdout(&run(&d.0, args, stdin));
        let found = out.lines().filter(|l| l.contains(".nf:"));
        let place = |l: &str| l.split(": ").take(2).collect::<Vec<_>>().join(" ");
        found.map(place).collect::<Vec<_>>()
    };
    let want = [
        "main.nf:3:27 UnnecessarySemicolon",
        "main.nf:7:9 UnusedVariable",
        "main.nf:7:19 UnnecessarySemicolon",
    ];
    assert_eq!(lint(&["--lint", "main.nf"], None), want);
    let named = ["--lint", "--stdin", "--stdin-filepath", "main.nf"];
    assert_eq!(lint(&named, Some(src)), want);
    let o = run(
        &d.0,
        &["--lint", "--output-format", "json", "a.groovy"],
        None,
    );
    assert!(stdout(&o).contains("ParseError"), "{}", stdout(&o));
    let o = run(&d.0, &["--syntax", "--force", "main.nf"], None);
    assert!(o.status.success(), "{}", stdout(&o));
    assert!(!run(&d.0, &["--syntax", "a.groovy"], None).status.success());
    // an error is where it is in the file, in the file's words
    d.write("b.nf", "a: B?\nx = [1 2]\n");
    let o = run(&d.0, &["--syntax", "--force", "b.nf"], None);
    assert!(stdout(&o).starts_with("b.nf:2:"), "{}", stdout(&o));
    // the fixes leave the types as they are
    run(&d.0, &["--lint", "--fix", "main.nf"], None);
    assert_eq!(
        d.read("main.nf"),
        src.replace("'];", "']").replace("= 1;", "= 1")
    );
}

/// `--lint` says once that it leaves the rules on layout to the formatter.
#[test]
fn lint_names_the_layout_rules_it_leaves_out() {
    let d = Dir::new("npm-layout");
    let line = "groovyfmt: .groovylintrc.json turns on Indentation and TrailingWhitespace. --lint doesn't report layout; `groovyfmt --check` fails on files that aren't formatted\n";
    let rules = |r: &str| format!("{{\"rules\": {{{r}}}}}");
    let both = rules("\"Indentation\": \"warning\", \"formatting.TrailingWhitespace\": \"info\"");
    d.write(".groovylintrc.json", &both);
    d.write("sub/.groovylintrc.json", &both);
    d.write("A.groovy", "f()\n");
    d.write("sub/B.groovy", "f()\n");
    let o = run(&d.0, &["--lint"], None);
    assert_eq!(stdout(&o), "");
    assert_eq!(stderr(&o), format!("0 violations in 2 files\n{line}"));
    assert_eq!(o.status.code(), Some(0));
    let o = run(&d.0, &["--lint", "--output-format", "json"], None);
    assert!(!stdout(&o).contains("layout") && stderr(&o).ends_with(line));
    // not where the formatter runs, for a buffer, or in the list of rules
    for (args, input) in [
        (&["--check"][..], None),
        (&["--lint", "--stdin"], Some("f()\n")),
        (&["--rules"], None),
    ] {
        let o = run(&d.0, args, input);
        assert!(!stderr(&o).contains("layout"), "{args:?}: {}", stderr(&o));
    }
    // one that is off, or takes a setting, isn't named
    d.write(
        ".groovylintrc.json",
        &rules(
            "\"Indentation\": \"off\", \"SpaceAfterComma\": \"info\", \"UnusedImport\": \"info\"",
        ),
    );
    let o = run(&d.0, &["--lint", "A.groovy"], None);
    assert!(!stderr(&o).contains("layout"), "{}", stderr(&o));
    // nor with a config of groovyfmt's own
    d.write(".groovylintrc.json", &both);
    d.write(".groovyfmt.toml", "");
    let o = run(&d.0, &["--lint", "."], None);
    assert!(!stderr(&o).contains("layout"), "{}", stderr(&o));
}

#[test]
fn npm_groovy_lints_configuration_is_read() {
    let d = Dir::new("npm-config");
    d.write(".groovylintrc.json", NPM);
    let src = "import a.B\nif (x) {\n    f();\n}\n";
    d.write("A.groovy", src);
    d.write("sub/B.groovy", src);
    let found = "A.groovy:3:8: UnnecessarySemicolon: Semicolons as line endings can be removed safely (error) (fixable)";
    let o = run(&d.0, &["--lint"], None);
    assert_eq!(o.status.code(), Some(1));
    let lines = format!("{found}\nsub/{}\n", found.replace("A.g", "B.g"));
    assert_eq!(stdout(&o), lines);
    // one line for the file, whatever the number of sources, after everything else
    let err = stderr(&o);
    let last = err.lines().last().unwrap();
    assert!(
        last.starts_with("groovyfmt: .groovylintrc.json: ") && last.contains(" of its rules"),
        "{err}"
    );
    assert!(
        last.ends_with("not used; `groovyfmt --import-codenarc .groovylintrc.json` lists them"),
        "{err}"
    );
    assert_eq!(err.matches("not used").count(), 1, "{err}");
    // never in what a program reads
    for format in ["json", "sarif", "checkstyle", "github"] {
        let o = run(&d.0, &["--lint", "--output-format", format], None);
        assert!(!stdout(&o).contains("not used"), "{format}");
        assert_eq!(stderr(&o).matches("not used").count(), 1, "{format}");
    }
    // stdin, and the same file named with --config
    let o = run(&d.0, &["--lint", "--stdin"], Some(src));
    assert!(stdout(&o).contains(":3:8: UnnecessarySemicolon"));
    assert_eq!(stderr(&o).matches("not used").count(), 1);
    let o = run(
        &d.0,
        &["--lint", "--config", ".groovylintrc.json", "A.groovy"],
        None,
    );
    assert_eq!(stdout(&o), format!("{found}\n"));
    // the indentation is the formatter's, and --indent wins; formatting says nothing of rules
    let o = run(&d.0, &["--stdin"], Some("if (x) {\nf()\n}\n"));
    assert_eq!(
        (stdout(&o), stderr(&o)),
        ("if (x) {\n  f()\n}\n".into(), String::new())
    );
    let o = run(
        &d.0,
        &["--stdin", "--indent", "3"],
        Some("if (x) {\nf()\n}\n"),
    );
    assert_eq!(stdout(&o), "if (x) {\n   f()\n}\n");
    // converting it gives the same
    let toml = stdout(&run(
        &d.0,
        &["--import-codenarc", ".groovylintrc.json"],
        None,
    ));
    assert!(toml.contains("\nindent = 2\n"), "{toml}");
    d.write("x.toml", &toml);
    let o = run(&d.0, &["--lint", "--config", "x.toml"], None);
    assert_eq!((stdout(&o), stderr(&o).lines().count()), (lines, 1));
}

#[test]
fn groovyfmts_own_config_wins_over_npm_groovy_lints() {
    let d = Dir::new("npm-config-order");
    let src = "import a.B\nf();\n";
    for dir in ["", "own/", "own/deep/", "npm/"] {
        d.write(&format!("{dir}A.groovy"), src);
    }
    d.write(".groovylintrc.json", NPM);
    d.write("own/.groovyfmt.toml", "");
    d.write("own/deep/.groovylintrc.json", NPM);
    // the first name counts in a directory, and a package.json only with the key
    d.write(
        "npm/.groovylintrc.json",
        "{\"rules\": {\"UnusedImport\": \"info\"}}",
    );
    d.write("npm/.groovylintrc.js", "module.exports = {}\n");
    d.write("npm/deep/A.groovy", src);
    d.write("npm/deep/package.json", "{\"name\": \"x\"}");
    let lint = |args: &[&str]| {
        let o = run(&d.0, &[&["--lint"], args].concat(), None);
        let rules = |l: &str| Some(l.split(": ").take(2).collect::<Vec<_>>().join(" "));
        stdout(&o).lines().filter_map(rules).collect::<Vec<_>>()
    };
    let want = [
        "A.groovy:2:4 UnnecessarySemicolon",
        "npm/A.groovy:1:1 UnusedImport",
        "npm/deep/A.groovy:1:1 UnusedImport",
        // an empty config file: the defaults, for the directories below it too
        "own/A.groovy:1:1 UnusedImport",
        "own/A.groovy:2:4 UnnecessarySemicolon",
        "own/deep/A.groovy:1:1 UnusedImport",
        "own/deep/A.groovy:2:4 UnnecessarySemicolon",
    ];
    assert_eq!(lint(&[]), want);
    // the same for files named one by one
    let named = ["A.groovy", "npm/A.groovy", "npm/deep/A.groovy"];
    assert_eq!(lint(&named), want[..3]);
    assert_eq!(lint(&["own/A.groovy", "own/deep/A.groovy"]), want[3..]);
    d.write(
        "npm/deep/package.json",
        "{\"groovylintConfig\": {\"rules\": {\"UnnecessarySemicolon\": \"info\"}}}",
    );
    assert_eq!(
        lint(&["npm/deep"]),
        ["npm/deep/A.groovy:2:4 UnnecessarySemicolon"]
    );
    // one of our own at the top governs everything
    d.write("groovyfmt.toml", "[lint]\nUnusedImport = false\n");
    assert_eq!(lint(&["npm"]).len(), 2);
    let o = run(&d.0, &["--lint"], None);
    assert!(!stderr(&o).contains("groovylintrc"), "{}", stderr(&o));
}

#[test]
fn npm_groovy_lints_configurations_that_are_not_read() {
    let d = Dir::new("npm-config-unread");
    d.write("A.groovy", "f();\n");
    for (name, why) in [
        (".groovylintrc.js", "as groovyfmt doesn't run JavaScript"),
        (".groovylintrc.cjs", "as groovyfmt doesn't run JavaScript"),
        (
            ".groovylintrc",
            "as npm-groovy-lint 19 can't either: its name has to end in .json, .yml or .yaml",
        ),
    ] {
        let f = d.write(name, "throw 1\n");
        let warning = format!(
            "groovyfmt: warning: {name} is not read, {why}: the rules and the indentation are groovyfmt's defaults, not the project's. Convert it once to .groovylintrc.json, or write a .groovyfmt.toml (an empty one keeps the defaults)."
        );
        for args in [&["--lint"][..], &["--check"]] {
            let o = run(&d.0, args, None);
            assert_eq!(o.status.code(), Some(i32::from(args[0] == "--lint")));
            let shown = stderr(&o);
            assert_eq!(shown.lines().last(), Some(&*warning), "{name}");
            assert_eq!(shown.matches("is not read").count(), 1);
        }
        let o = run(&d.0, &["--lint", "--strict"], None);
        assert_eq!((o.status.code(), stdout(&o)), (Some(2), String::new()));
        assert!(stderr(&o).contains("is not read"), "{}", stderr(&o));
        let o = run(&d.0, &["--lint", "--config", name], None);
        assert_eq!(o.status.code(), Some(2));
        assert!(stderr(&o).contains(&format!("not read, {why}")));
        std::fs::remove_file(f).unwrap();
    }
    // one that is broken is an error, as our own is
    for (bad, why) in [
        ("{\"rules\": {", "at byte"),
        ("[]", "not a JSON object"),
        (&"[".repeat(100_000), "nesting too deep"),
    ] {
        d.write(".groovylintrc.json", bad);
        for args in [&["--lint"][..], &["--check"]] {
            let o = run(&d.0, args, None);
            assert_eq!((o.status.code(), stdout(&o)), (Some(2), String::new()));
            assert!(stderr(&o).contains(why), "{}", stderr(&o));
        }
    }
    // sets of rules that aren't there: said as a warning, and an error with --strict
    for (text, why) in [
        (
            "{\"extends\": \"mine\"}",
            "extends mine: not an npm-groovy-lint",
        ),
        (
            "{\"codenarcRulesets\": \"../x.groovy\"}",
            "../x.groovy: not",
        ),
        (
            "{\"codenarcRulesets\": \"https://a.b/x.groovy\"}",
            "x.groovy: not read, only local files are",
        ),
    ] {
        d.write(".groovylintrc.json", text);
        let err = stderr(&run(&d.0, &["--lint"], None));
        let start = err.lines().last().unwrap_or("");
        assert!(start.starts_with("groovyfmt: warning: "), "{err}");
        assert!(
            start.contains("rules are missing") && start.contains(why),
            "{err}"
        );
        let o = run(&d.0, &["--lint", "--strict"], None);
        assert_eq!(o.status.code(), Some(2), "{}", stderr(&o));
    }
    // an indentation that `indent` can't take is a setting that isn't used
    for (n, indent) in [
        ("2", 2),
        ("\"2\"", 2),
        ("0", 4),
        ("17", 4),
        ("2.0", 4),
        ("-2", 4),
        ("\"02\"", 4),
        ("[2]", 4),
        ("true", 4),
    ] {
        d.write(
            ".groovylintrc.json",
            &format!("{{\"rules\": {{\"Indentation\": {{\"spacesPerIndentLevel\": {n}}}}}}}"),
        );
        let o = run(&d.0, &["--stdin"], Some("if (x) {\nf()\n}\n"));
        let want = format!("if (x) {{\n{}f()\n}}\n", " ".repeat(indent));
        assert_eq!(stdout(&o), want, "{n}");
        let err = stderr(&run(&d.0, &["--lint"], None));
        assert_eq!(err.contains("1 of its settings"), indent == 4, "{n}: {err}");
    }
}

#[cfg(unix)]
#[test]
fn npm_groovy_lints_configuration_stays_in_the_project() {
    use std::os::unix::fs::symlink;
    let out = Dir::new("npm-config-outside");
    out.write("secret.json", "{\"rules\": {\"UnusedImport\": \"error\"}}");
    out.write("rules.groovy", "ruleset {\n    UnusedImport\n}\n");
    let d = Dir::new("npm-config-links");
    d.write("A.groovy", "import a.B\n");
    let conf = d.0.join(".groovylintrc.json");
    symlink(out.0.join("secret.json"), &conf).unwrap();
    let o = run(&d.0, &["--lint"], None);
    assert_eq!((o.status.code(), stdout(&o)), (Some(2), String::new()));
    assert!(stderr(&o).contains("must point inside the repository"));
    std::fs::remove_file(&conf).unwrap();
    // a ruleset it names
    symlink(out.0.join("rules.groovy"), d.0.join("rules.groovy")).unwrap();
    d.write(
        ".groovylintrc.json",
        "{\"codenarcRulesets\": \"rules.groovy\"}",
    );
    let o = run(&d.0, &["--lint", "A.groovy"], None);
    assert_eq!(stdout(&o), "");
    let err = stderr(&o);
    assert!(err.contains("outside the input file's directory"), "{err}");
    // one inside is read
    std::fs::remove_file(d.0.join("rules.groovy")).unwrap();
    d.write("rules.groovy", "ruleset {\n    UnusedImport\n}\n");
    let o = run(&d.0, &["--lint", "A.groovy"], None);
    assert!(stdout(&o).contains("UnusedImport"), "{}", stderr(&o));
}

#[test]
fn import_codenarc_arguments_and_exit_status() {
    let d = Dir::new("import-codenarc");
    d.write(
        "rules.groovy",
        "ruleset {\n    ruleset('rulesets/imports.xml')\n    MyRule\n}\n",
    );
    d.write("bad.xml", "<!DOCTYPE r [<!ENTITY x \"y\">]><ruleset/>");
    let o = run(&d.0, &["--import-codenarc", "rules.groovy"], None);
    assert!(o.status.success(), "{}", stderr(&o));
    let out = stdout(&o);
    assert!(out.contains("\n[lint]\nUnusedImport = true\n"), "{out}");
    assert!(
        out.contains("rules.groovy:3: MyRule: not a CodeNarc"),
        "{out}"
    );
    assert_eq!(stderr(&o), "");
    // -v: where each setting comes from, on stderr
    let o = run(&d.0, &["--import-codenarc", "-v", "rules.groovy"], None);
    assert_eq!(stdout(&o), out);
    assert!(stderr(&o).contains("rule UnusedImport on: in rulesets/imports.xml\n"));
    for (args, want) in [
        (
            &["--import-codenarc"][..],
            "needs the CodeNarc configuration files",
        ),
        (&["--import-codenarc", "bad.xml"], "DTDs"),
        (&["--import-codenarc", "missing.xml"], "missing.xml"),
        (
            &["--import-codenarc", "--check", "rules.groovy"],
            "can't be combined",
        ),
    ] {
        let o = run(&d.0, args, None);
        assert_eq!(o.status.code(), Some(2), "{args:?}");
        assert!(stderr(&o).contains(want), "{args:?}: {}", stderr(&o));
        assert_eq!(stdout(&o), "", "{args:?}");
    }
}

#[test]
fn gradle_compile_is_fixed_only_with_its_replacement_configured() {
    let d = Dir::new("gradle-compile");
    let plugins = "plugins {\n    id 'java-library'\n}\n";
    let src =
        format!("{plugins}dependencies {{\n    compile 'a:b:1'\n    testCompile 'a:b:1'\n}}\n");
    d.write("build.gradle", &src);
    let l = run(&d.0, &["--lint", "build.gradle"], None);
    let out = stdout(&l);
    assert!(out.contains("`compile` configuration was removed in Gradle 7.0; use implementation (or api for dependencies your API exposes); --fix replaces it once `gradle_compile_replacement` is set under [lint]\n"), "{out}");
    assert!(out.contains("use testImplementation (fixable)\n"), "{out}");
    run(&d.0, &["--lint", "--fix", "build.gradle"], None);
    assert_eq!(
        d.read("build.gradle"),
        format!(
            "{plugins}dependencies {{\n    compile 'a:b:1'\n    testImplementation 'a:b:1'\n}}\n"
        )
    );
    d.write(
        ".groovyfmt.toml",
        "[lint]\ngradle_compile_replacement = \"api\"\n",
    );
    // the message names the configured replacement
    let l = run(&d.0, &["--lint", "build.gradle"], None);
    assert!(
        stdout(&l).ends_with("configuration was removed in Gradle 7.0; use api (`gradle_compile_replacement`) (fixable)\n"),
        "{}",
        stdout(&l)
    );
    let f = run(&d.0, &["--lint", "--fix", "build.gradle"], None);
    assert_eq!(f.status.code(), Some(0), "{}", stderr(&f));
    assert_eq!(
        d.read("build.gradle"),
        format!("{plugins}dependencies {{\n    api 'a:b:1'\n    testImplementation 'a:b:1'\n}}\n")
    );
    // api without java-library: reported, saying why, and left alone
    let src = "apply plugin: 'java'\ndependencies {\n    compile 'a:b:1'\n}\n";
    d.write("build.gradle", src);
    let l = run(&d.0, &["--lint", "build.gradle"], None);
    assert!(
        stdout(&l).contains("use api (`gradle_compile_replacement`) (not fixed: api needs the java-library or com.android.library plugin, which this file doesn't apply)\n"),
        "{}",
        stdout(&l)
    );
    run(&d.0, &["--lint", "--fix", "build.gradle"], None);
    assert_eq!(d.read("build.gradle"), src);
}

#[test]
fn specs_whose_base_is_in_another_file_are_checked() {
    let feature = "    def \"f\"() {\n        expect:\n        if (c) {\n            x == 1\n        }\n    }\n";
    let spec = |decl: &str| format!("{decl} {{\n{feature}}}\n");
    let d = project(
        "spockbase",
        &[
            (
                "src/Base.groovy",
                "abstract class Base extends Specification { }\n",
            ),
            ("src/Mid.groovy", "abstract class Mid<T> extends Base { }\n"),
            (
                "src/Deep.groovy",
                "abstract class Deep extends com.x.Mid<String> { }\n",
            ),
            ("src/ASpec.groovy", &spec("class ASpec extends Base")),
            ("src/BTest.groovy", &spec("class BTest extends Deep")),
            // not specs: a base that extends nothing, named like a spec or not, and a base
            // no file declares in a file that doesn't import from Spock
            ("src/Plain.groovy", "class Plain { }\n"),
            ("src/CSpec.groovy", &spec("class CSpec extends Plain")),
            (
                "src/DTest.groovy",
                &spec("class DTest extends AbstractIntegrationTest"),
            ),
        ],
    );
    let o = run(&d.0, &["--lint"], None);
    let out = stdout(&o);
    let hits: Vec<&str> = out
        .lines()
        .filter(|l| l.contains("SpockUnassertedCondition"))
        .map(|l| l.split(':').next().unwrap())
        .collect();
    assert_eq!(hits, ["src/ASpec.groovy", "src/BTest.groovy"], "{out}");
    // one file named alone is resolved through its project the same way
    let o = run(&d.0, &["--lint", "src/BTest.groovy"], None);
    assert!(
        stdout(&o).contains("SpockUnassertedCondition"),
        "{}",
        stdout(&o)
    );
}

#[test]
fn lines_in_a_classic_mac_file() {
    // a lone `\r` ends a line for --lines as for whole-file formatting (M4)
    let d = Dir::new("cr-lines");
    let src = "def f() {\rx()\r}\r";
    let o = run(&d.0, &["--stdin", "--lines", "2-2"], Some(src));
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert_eq!(stdout(&o), "def f() {\r    x()\r}\r");
    let o = run(&d.0, &["--stdin", "--lines", "1-1"], Some(src));
    assert_eq!(stdout(&o), src);
}

#[test]
fn a_bom_is_not_a_column_and_does_not_share_the_line() {
    let d = Dir::new("bom");
    d.write("A.groovy", "\u{feff}import a.B\nx = 1\n");
    let o = run(&d.0, &["--lint"], None);
    assert!(
        stdout(&o).contains("A.groovy:1:1: UnusedImport"),
        "{}",
        stdout(&o)
    );
    let o = run(&d.0, &["--lint", "--fix"], None);
    assert_eq!(o.status.code(), Some(0), "{}", stdout(&o));
    assert_eq!(d.read("A.groovy"), "\u{feff}x = 1\n");
    // syntax errors count columns the same way
    d.write("B.groovy", "\u{feff}def f() { x = }\n");
    let o = run(&d.0, &["--syntax", "B.groovy"], None);
    assert!(stdout(&o).contains("B.groovy:1:13: "), "{}", stdout(&o));
}

#[cfg(unix)]
#[test]
fn arguments_that_are_not_utf8() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let d = Dir::new("non-utf8");
    for args in [
        vec![
            OsStr::from_bytes(b"--check"),
            OsStr::from_bytes(b"caf\xe9.groovy"),
        ],
        vec![
            OsStr::from_bytes(b"--config"),
            OsStr::from_bytes(b"caf\xe9.toml"),
        ],
        vec![
            OsStr::from_bytes(b"--check"),
            OsStr::from_bytes(b"--caf\xe9"),
        ],
    ] {
        let o = Command::new(bin())
            .args(&args)
            .current_dir(&d.0)
            .output()
            .unwrap();
        assert_eq!(o.status.code(), Some(2), "{args:?}: {}", stderr(&o));
        assert!(!stderr(&o).contains("panicked"), "{}", stderr(&o));
    }
}

#[cfg(unix)]
#[test]
fn a_config_symlink_stays_in_its_repository() {
    use std::os::unix::fs::symlink;
    let d = Dir::new("config-link");
    // the repository is `repo`, not the test dir around it
    std::fs::remove_dir_all(d.0.join(".git")).unwrap();
    d.write("outside/secret.toml", "TOPSECRET\n");
    d.write("repo/.git/HEAD", "");
    d.write("repo/shared/style.toml", "indent = 2\n");
    d.write("repo/a/A.groovy", "class A {\ndef f() {}\n}\n");
    d.write("repo/b/B.groovy", "class B {\ndef f() {}\n}\n");
    // inside the repository: followed
    symlink("../shared/style.toml", d.0.join("repo/a/.groovyfmt.toml")).unwrap();
    let repo = d.0.join("repo");
    let o = run(&repo, &["a/A.groovy"], None);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert_eq!(d.read("repo/a/A.groovy"), "class A {\n  def f() {}\n}\n");
    // out of it: an error that shows nothing of the target
    symlink(
        "../../outside/secret.toml",
        d.0.join("repo/b/.groovyfmt.toml"),
    )
    .unwrap();
    let o = run(&repo, &["b/B.groovy"], None);
    assert_eq!(o.status.code(), Some(2), "{}", stderr(&o));
    assert!(
        stderr(&o).contains("a config symlink must point inside the repository"),
        "{}",
        stderr(&o)
    );
    assert!(!stderr(&o).contains("TOPSECRET"), "{}", stderr(&o));
    // --config is the user's choice
    let o = run(
        &repo,
        &["--config", "b/.groovyfmt.toml", "b/B.groovy"],
        None,
    );
    assert!(!stderr(&o).contains("symlink"), "{}", stderr(&o));
}

#[test]
fn an_unknown_rule_is_a_warning_unless_it_looks_like_a_typo() {
    let d = Dir::new("unknown-rule");
    d.write("A.groovy", "x = 1\n");
    // a rule from a newer groovyfmt: ignored, said once
    d.write(".groovyfmt.toml", "[lint]\nSomeFutureRule = true\n");
    let o = run(&d.0, &["--lint"], None);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert_eq!(
        stderr(&o)
            .matches("unknown lint rule `SomeFutureRule` ignored")
            .count(),
        1,
        "{}",
        stderr(&o)
    );
    let o = run(&d.0, &["--lint", "--strict"], None);
    assert_eq!(o.status.code(), Some(2), "{}", stderr(&o));
    assert!(
        stderr(&o).contains("unknown lint rule `SomeFutureRule` (known: "),
        "{}",
        stderr(&o)
    );
    // #310: the name is printed on one line, whatever it holds
    d.write(
        ".groovyfmt.toml",
        "[lint]\n\"SomeFutureRule\\n::error::x\\u001b[31m\" = true\n",
    );
    let o = run(&d.0, &["--check", "--output-format", "github"], None);
    assert!(
        stderr(&o).contains(r"unknown lint rule `SomeFutureRule\n::error::x\u{1b}[31m` ignored"),
        "{}",
        stderr(&o)
    );
    // two edits from a known rule: a typo, an error
    d.write(".groovyfmt.toml", "[lint]\nUnusedImprt = false\n");
    let o = run(&d.0, &["--lint"], None);
    assert_eq!(o.status.code(), Some(2), "{}", stderr(&o));
    assert!(
        stderr(&o).contains("unknown lint rule `UnusedImprt` (did you mean `UnusedImport`?)"),
        "{}",
        stderr(&o)
    );
    // case and underscores don't make a rule name new
    for typo in ["UNUSEDIMPORT", "unused_import"] {
        d.write(".groovyfmt.toml", &format!("[lint]\n{typo} = false\n"));
        let o = run(&d.0, &["--lint"], None);
        assert_eq!(o.status.code(), Some(2), "{typo}: {}", stderr(&o));
        assert!(
            stderr(&o).contains("did you mean `UnusedImport`?"),
            "{}",
            stderr(&o)
        );
    }
}

#[test]
fn nothing_above_the_temp_dir_is_a_project() {
    // a test that removes its `.git` marker (a build outside git) walks up from here: a
    // stray `.git`, config or settings file above it would make tests see each other
    let tmp = std::fs::canonicalize(std::env::temp_dir()).unwrap();
    for dir in tmp.ancestors() {
        for marker in [
            ".git",
            ".groovyfmt.toml",
            "groovyfmt.toml",
            "settings.gradle",
            "settings.gradle.kts",
            // the Gradle rules look for these up to the root, past a `.git`
            "gradle.properties",
            "gradle/wrapper/gradle-wrapper.properties",
        ] {
            assert!(
                !dir.join(marker).exists(),
                "{} holds {marker}: tests in the temp dir would share a project",
                dir.display()
            );
        }
    }
}

#[test]
fn off_regions_are_kept_and_the_rest_formatted() {
    // the comment lines are part of the region: kept as written too
    let d = Dir::new("off-regions");
    let src = "class A {\ndef f() {\n// groovyfmt: off\n  x   =  1\n// groovyfmt: on\ny = 2\n[1].each {\n/* groovyfmt: off */\n      z()\n/* groovyfmt: on */\n}\n}\n}\n// groovyfmt: off\n  w()\n";
    d.write("A.groovy", src);
    let o = run(&d.0, &["A.groovy"], None);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert_eq!(
        d.read("A.groovy"),
        "class A {\n    def f() {\n// groovyfmt: off\n  x   =  1\n// groovyfmt: on\n        y = 2\n        [1].each {\n/* groovyfmt: off */\n      z()\n/* groovyfmt: on */\n        }\n    }\n}\n// groovyfmt: off\n  w()\n"
    );
    assert_eq!(
        run(&d.0, &["--check", "A.groovy"], None).status.code(),
        Some(0)
    );
}

#[cfg(unix)]
#[test]
fn config_symlinks_outside_git_and_into_a_superproject_are_followed() {
    use std::os::unix::fs::symlink;
    // no repository at all: a home directory's config linked into a Nix store
    let d = Dir::new("config-link-nogit");
    std::fs::remove_dir_all(d.0.join(".git")).unwrap();
    d.write("store/style.toml", "indent = 2\n");
    d.write("home/A.groovy", "class A {\ndef f() {}\n}\n");
    symlink("../store/style.toml", d.0.join("home/.groovyfmt.toml")).unwrap();
    let o = run(&d.0.join("home"), &["A.groovy"], None);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert_eq!(d.read("home/A.groovy"), "class A {\n  def f() {}\n}\n");
    // a submodule's config linked into its superproject (`Dir` makes the superproject)
    let d = Dir::new("config-link-submodule");
    d.write("shared/style.toml", "indent = 2\n");
    d.write("sub/.git", "gitdir: ../.git/modules/sub\n");
    d.write("sub/A.groovy", "class A {\ndef f() {}\n}\n");
    symlink("../shared/style.toml", d.0.join("sub/.groovyfmt.toml")).unwrap();
    let o = run(&d.0.join("sub"), &["A.groovy"], None);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert_eq!(d.read("sub/A.groovy"), "class A {\n  def f() {}\n}\n");
}

#[cfg(unix)]
#[test]
fn a_config_symlink_in_a_nested_repository_stays_in_it() {
    use std::os::unix::fs::symlink;
    // `Dir` is the outer repository (a dotfiles repository at home, say)
    let d = Dir::new("config-link-nested");
    d.write("shared/style.toml", "indent = 2\n");
    for (repo, gitdir) in [
        // a repository of its own inside another
        ("inner", None),
        // a `.git` file that doesn't point into the outer repository's modules
        ("worktree", Some("gitdir: ../elsewhere/worktree.git\n")),
    ] {
        match gitdir {
            None => std::fs::create_dir_all(d.0.join(repo).join(".git")).unwrap(),
            Some(g) => {
                d.write(&format!("{repo}/.git"), g);
            }
        }
        d.write(&format!("{repo}/A.groovy"), "class A {\ndef f() {}\n}\n");
        symlink(
            "../shared/style.toml",
            d.0.join(repo).join(".groovyfmt.toml"),
        )
        .unwrap();
        let o = run(&d.0.join(repo), &["A.groovy"], None);
        assert_eq!(o.status.code(), Some(2), "{repo}: {}", stderr(&o));
        assert!(
            stderr(&o).contains("a config symlink must point inside the repository"),
            "{repo}: {}",
            stderr(&o)
        );
    }
}

#[cfg(unix)]
#[test]
fn a_file_name_that_is_not_utf8_is_formatted() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let d = Dir::new("latin1-name");
    let name = OsStr::from_bytes(b"caf\xe9.groovy");
    // some file systems (APFS) refuse a name that isn't UTF-8
    if std::fs::write(d.0.join(name), UGLY).is_err() {
        return;
    }
    let check = Command::new(bin())
        .arg("--check")
        .arg(name)
        .current_dir(&d.0)
        .output()
        .unwrap();
    assert_eq!(check.status.code(), Some(1), "{}", stderr(&check));
    let lint = Command::new(bin())
        .args(["--lint", "--strict"])
        .arg(name)
        .current_dir(&d.0)
        .output()
        .unwrap();
    assert!(!stderr(&lint).contains("skipped"), "{}", stderr(&lint));
    let o = Command::new(bin())
        .arg(name)
        .current_dir(&d.0)
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert_eq!(std::fs::read_to_string(d.0.join(name)).unwrap(), PRETTY);
    // and found by a walk
    std::fs::write(d.0.join(name), UGLY).unwrap();
    assert_eq!(run(&d.0, &["--check"], None).status.code(), Some(1));
}

#[cfg(unix)]
#[test]
fn an_option_value_after_an_equals_sign_need_not_be_utf8() {
    use std::os::unix::ffi::OsStrExt;
    let d = Dir::new("non-utf8-eq");
    let arg = |b: &[u8]| std::ffi::OsStr::from_bytes(b).to_os_string();
    let mut child = Command::new(bin())
        .arg("--stdin")
        .arg(arg(b"--stdin-filepath=caf\xe9.groovy"))
        .current_dir(&d.0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(UGLY.as_bytes())
        .unwrap();
    let o = child.wait_with_output().unwrap();
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert_eq!(stdout(&o), PRETTY);
    // read as a path: a missing file, not a refused argument
    let o = Command::new(bin())
        .args([arg(b"--config=caf\xe9.toml"), arg(b"--check")])
        .current_dir(&d.0)
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(2));
    assert!(!stderr(&o).contains("not UTF-8"), "{}", stderr(&o));
    assert!(stderr(&o).contains(".toml: "), "{}", stderr(&o));
}

#[cfg(unix)]
#[test]
fn a_baseline_that_is_a_pipe_is_refused_unopened() {
    let d = Dir::new("baseline-fifo");
    d.write("A.groovy", "class A { }\n");
    d.write(".groovyfmt.toml", "baseline = \"b.json\"\n");
    let made = Command::new("mkfifo").arg(d.0.join("b.json")).status();
    assert!(made.unwrap().success());
    // opening it would wait for a writer
    let o = run(&d.0, &["--lint", "A.groovy"], None);
    assert_eq!(o.status.code(), Some(2));
    assert!(stderr(&o).contains("not a regular file"), "{}", stderr(&o));
}

#[test]
fn every_mode_runs_with_a_pattern() {
    let d = Dir::new("patterns-modes");
    let src = "class a {\n  def TODO\n}\n";
    let modes: &[&[&str]] = &[
        &["A.groovy"],
        &["--check", "A.groovy"],
        &["--check", "--diff", "A.groovy"],
        &["--lines", "1:2", "A.groovy"],
        &["--stdin"],
        &["--stdin", "--stdin-filepath", "A.groovy"],
        &["--syntax", "A.groovy"],
        &["--stats", "A.groovy"],
        &["--errors", "A.groovy"],
        &["--tree", "A.groovy"],
        &["--suggest-style", "A.groovy"],
        // these lint
        &["--lint", "A.groovy"],
        &["--lint", "--stdin"],
        &["--lint", "--stdin", "--stdin-filepath", "A.groovy"],
        &["--lint", "--fix", "A.groovy"],
        &["--lint", "--fix", "--diff", "A.groovy"],
        &["--lint", "--baseline", "b.json", "A.groovy"],
        &["--lint", "--write-baseline=b.json", "A.groovy"],
        &["--rules"],
        &["--explain", "IllegalRegex"],
        &["--import-codenarc", "c.json"],
    ];
    for (re, valid) in [("TODO", true), ("(TODO", false)] {
        let toml = format!(
            "[lint]\nIllegalRegex = {{ regex = '{re}' }}\nClassName = {{ regex = '{re}' }}\n"
        );
        d.write(".groovyfmt.toml", &toml);
        d.write("b.json", "{\"version\": 1, \"entries\": []}");
        d.write(
            "c.json",
            &format!("{{\"rules\": {{\"IllegalRegex\": {{\"regex\": \"{re}\"}}}}}}"),
        );
        let first_lint = modes.iter().position(|m| m[0] == "--lint").unwrap();
        for (i, args) in modes.iter().enumerate() {
            d.write("A.groovy", src);
            let o = run(&d.0, args, Some(src));
            let e = stderr(&o);
            assert!(
                !e.contains("panicked") && o.status.code().is_some(),
                "{args:?}: {e}"
            );
            // `--import-codenarc` leaves it out with a note
            let refused = !valid && i >= first_lint && args[0] != "--import-codenarc";
            assert_eq!(e.contains("open group"), refused, "{args:?}: {e}");
            if args[0] == "--lint" && valid && !args.contains(&"--write-baseline=b.json") {
                let out = stdout(&o) + &e;
                assert!(out.contains("IllegalRegex"), "{args:?}: {out}");
            }
        }
    }
}

#[test]
fn a_run_that_only_formats_compiles_no_pattern() {
    let d = Dir::new("patterns-unused");
    d.write("A.groovy", "class A { }\n");
    let one = |i| format!("{{ regex = '(?:a{{90}}){{40}}{i}' }}");
    let all: Vec<String> = (0..100).map(one).collect();
    let toml = format!("[lint]\nIllegalRegex = [{}]\n", all.join(", "));
    d.write(".groovyfmt.toml", &toml);
    let o = run(&d.0, &["--check", "A.groovy"], None);
    assert_ne!(o.status.code(), Some(2), "{}", stderr(&o));
    let o = run(&d.0, &["--lint", "A.groovy"], None);
    assert_eq!(o.status.code(), Some(2));
    let e = stderr(&o);
    assert!(
        e.contains(".groovyfmt.toml: ") && e.contains("more than 8 MB"),
        "{e}"
    );
}

#[cfg(unix)]
#[test]
fn config_from_a_pipe() {
    // `--config <(...)`: a FIFO, not a regular file
    let d = Dir::new("config-fifo");
    let fifo = d.0.join("cfg.toml");
    assert!(
        Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success()
    );
    let writer = {
        let fifo = fifo.clone();
        std::thread::spawn(move || {
            let _ = std::fs::write(fifo, "indent = 2\n");
        })
    };
    let o = run(&d.0, &["--config", "cfg.toml", "--stdin"], Some(UGLY));
    // the writer still waits only if nothing opened the pipe: open it so the test ends
    if !writer.is_finished() {
        let _ = std::fs::File::open(&fifo);
    }
    writer.join().unwrap();
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert_eq!(
        stdout(&o),
        "class A {\n  def f() {\n    println 'x'\n  }\n}\n"
    );
}

#[cfg(unix)]
#[test]
fn a_config_above_the_governing_one_that_links_out_is_passed_over() {
    use std::os::unix::fs::symlink;
    // home is a dotfiles repository (`Dir`), its config a link into a store outside it
    let home = Dir::new("dotfiles-home");
    let store = Dir::new("dotfiles-store");
    store.write("style.toml", "indent = 2\n");
    symlink(store.0.join("style.toml"), home.0.join(".groovyfmt.toml")).unwrap();
    home.write("proj/.git/HEAD", "");
    home.write("proj/.groovyfmt.toml", "indent = 4\n");
    home.write("proj/A.groovy", UGLY);
    // a project with its own config: home's is read only for excludes, and passed over
    let o = run(&home.0.join("proj"), &["--check", "A.groovy"], None);
    assert_eq!(o.status.code(), Some(1), "{}", stderr(&o));
    assert_eq!(stdout(&o), "A.groovy\n");
    // where home's config governs, it is still an error
    home.write("B.groovy", UGLY);
    let o = run(&home.0, &["--check", "B.groovy"], None);
    assert_eq!(o.status.code(), Some(2), "{}", stderr(&o));
    assert!(
        stderr(&o).contains("a config symlink must point inside the repository"),
        "{}",
        stderr(&o)
    );
}

#[cfg(unix)]
#[test]
fn files_whose_names_are_not_utf8_share_no_baseline_key() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let d = Dir::new("latin1-baseline");
    let (e9, e8) = (
        OsStr::from_bytes(b"caf\xe9.groovy"),
        OsStr::from_bytes(b"caf\xe8.groovy"),
    );
    // some file systems (APFS) refuse a name that isn't UTF-8
    if std::fs::write(d.0.join(e9), "import a.B\nx = 1\n").is_err() {
        return;
    }
    let o = run(&d.0, &["--lint", "--write-baseline"], None);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert!(stderr(&o).contains("isn't UTF-8"), "{}", stderr(&o));
    // another file whose lossy name is the same: its violation is reported
    std::fs::write(d.0.join(e8), "import a.C\nx = 1\n").unwrap();
    let o = run(
        &d.0,
        &["--lint", "--baseline", ".groovyfmt-baseline.json"],
        None,
    );
    assert_eq!(o.status.code(), Some(1), "{}", stderr(&o));
    assert_eq!(
        stdout(&o).matches("UnusedImport").count(),
        2,
        "{}",
        stdout(&o)
    );
}

// two names for one file are one file: formatted by one worker, reported once (#272)
#[cfg(unix)]
const LINKED: &str = "class A {\ndef f() {\nprintln 'x';\n}\n}\n";

#[cfg(unix)]
fn hard_linked(d: &Dir) {
    d.write("a.groovy", LINKED);
    let _ = std::fs::remove_file(d.0.join("b.groovy"));
    std::fs::hard_link(d.0.join("a.groovy"), d.0.join("b.groovy")).unwrap();
}

#[cfg(unix)]
#[test]
fn hard_links_to_one_file_are_written_once() {
    let d = Dir::new("hardlinks-write");
    // the race was nondeterministic: a few runs
    for _ in 0..5 {
        hard_linked(&d);
        let w = run(&d.0, &[], None);
        assert_eq!(
            (w.status.code(), stderr(&w).as_str()),
            (Some(0), "reformatted 1 of 1 files\n")
        );
        assert_ne!(d.read("a.groovy"), LINKED);
        assert_eq!(d.read("a.groovy"), d.read("b.groovy"), "still one file");
    }
}

#[cfg(unix)]
#[test]
fn hard_links_to_one_file_are_checked_once() {
    let d = Dir::new("hardlinks-check");
    hard_linked(&d);
    let c = run(&d.0, &["--check"], None);
    assert_eq!(c.status.code(), Some(1), "{}", stderr(&c));
    assert_eq!(stdout(&c), "a.groovy\n");
}

#[cfg(unix)]
#[test]
fn hard_links_to_one_file_are_linted_once() {
    let d = Dir::new("hardlinks-lint");
    hard_linked(&d);
    let l = run(&d.0, &["--lint"], None);
    assert_eq!(l.status.code(), Some(1), "{}", stderr(&l));
    assert!(stdout(&l).contains("a.groovy:"), "{}", stdout(&l));
    assert!(!stdout(&l).contains("b.groovy"), "{}", stdout(&l));
}

#[test]
fn stats_fails_when_it_reads_nothing() {
    let d = Dir::new("stats");
    let o = run(&d.0, &["--stats"], None);
    assert_eq!(o.status.code(), Some(1), "{}", stdout(&o));
    d.write("A.groovy", "def x = {\n");
    let o = run(&d.0, &["--stats"], None);
    assert_eq!(o.status.code(), Some(1), "{}", stdout(&o));
    d.write("B.groovy", "x = 1\n");
    let o = run(&d.0, &["--stats"], None);
    assert_eq!(o.status.code(), Some(0), "{}", stdout(&o));
    assert!(
        stdout(&o).contains("files=2 unchanged=1 formatted=0"),
        "{}",
        stdout(&o)
    );
}

/// LINTED has an UnusedImport and an UnnecessarySemicolon.
fn severity_dir(name: &str, lint: &str) -> Dir {
    let d = Dir::new(name);
    d.write("A.groovy", LINTED);
    d.write(".groovyfmt.toml", &format!("[lint]\n{lint}\n"));
    d
}

const MIXED: &str = "UnusedImport = \"error\"\nUnnecessarySemicolon = \"info\"";

#[test]
fn severities_reach_every_output() {
    let d = severity_dir("severity", MIXED);
    let lint = |args: &[&str]| {
        let o = run(&d.0, &[&["--lint"], args].concat(), None);
        assert_eq!(o.status.code(), Some(1), "{args:?}: {}", stderr(&o));
        (stdout(&o), stderr(&o))
    };
    // after the message, so `path:line:col: Rule: ` is where it was, and before `(fixable)`
    let (out, err) = lint(&[]);
    assert_eq!(
        out,
        "A.groovy:1:1: UnusedImport: The [a.b.Unused] import is never referenced (error) (fixable)\nA.groovy:2:10: UnnecessarySemicolon: Semicolons as line endings can be removed safely (info) (fixable)\n"
    );
    assert_eq!(
        err,
        "2 violations in 1 files (UnnecessarySemicolon 1, UnusedImport 1), 1 error, 1 info\n"
    );
    let (out, _) = lint(&["--output-format", "github"]);
    assert!(out.starts_with("::error file=A.groovy,line=1,"), "{out}");
    assert!(out.contains("\n::notice file=A.groovy,line=2,"), "{out}");
    let (out, _) = lint(&["--output-format", "json"]);
    assert!(
        out.contains(r#""rule":"UnusedImport","severity":"error","#),
        "{out}"
    );
    assert!(
        out.contains(r#""rule":"UnnecessarySemicolon","severity":"info","#),
        "{out}"
    );
    assert!(!out.contains("below_fail_level"), "no level set: {out}");
    let (out, _) = lint(&["--output-format", "sarif"]);
    assert!(
        out.contains(r#""ruleId":"UnusedImport","ruleIndex":0,"level":"error""#),
        "{out}"
    );
    assert_eq!(out.matches(r#""level":"note""#).count(), 1, "{out}");

    let o = stdout(&run(&d.0, &["--rules"], None));
    let line = |rule: &str| o.lines().find(|l| l.contains(rule)).unwrap().to_string();
    assert!(line(" UnusedImport ").starts_with("on   UnusedImport "));
    assert!(line(" UnusedImport ").ends_with(" [error, config]"), "{o}");
    assert!(
        line(" UnnecessarySemicolon ").ends_with(" [info, config]"),
        "{o}"
    );
    assert_eq!(o.matches(" [").count(), 2, "the defaults are unmarked: {o}");
    let o = stdout(&run(&d.0, &["--explain", "UnusedImport"], None));
    assert!(o.contains("Here: on (error)."), "{o}");
}

#[test]
fn fail_on_decides_the_exit_status_and_hides_nothing() {
    let d = severity_dir("fail-on", MIXED);
    let code = |args: &[&str]| run(&d.0, &[&["--lint"], args].concat(), None).status.code();
    for (level, want) in [("info", 1), ("warning", 1), ("error", 1), ("none", 0)] {
        assert_eq!(code(&["--fail-on", level]), Some(want), "{level}");
    }
    d.write(
        ".groovyfmt.toml",
        "[lint]\nUnnecessarySemicolon = \"info\"\n",
    );
    for (level, want) in [("info", 1), ("warning", 1), ("error", 0), ("none", 0)] {
        assert_eq!(code(&["--fail-on", level]), Some(want), "{level}");
    }
    // what is below the level is still shown and counted
    let o = run(&d.0, &["--lint", "--fail-on=error"], None);
    assert_eq!(stdout(&o).lines().count(), 2);
    assert_eq!(
        stderr(&o),
        "2 violations in 1 files (UnnecessarySemicolon 1, UnusedImport 1), 1 warning, 1 info, 2 below the fail level\n"
    );
    let o = run(
        &d.0,
        &["--lint", "--fail-on=warning", "--output-format=json"],
        None,
    );
    assert!(
        stdout(&o).contains(r#""diagnostics":2,"below_fail_level":1}"#),
        "{}",
        stdout(&o)
    );

    // each file by its own config; the option wins over all of them
    d.write(".groovyfmt.toml", "[lint]\nfail_on = \"error\"\n");
    assert_eq!(code(&[]), Some(0));
    d.write("sub/A.groovy", LINTED);
    d.write(
        "sub/.groovyfmt.toml",
        "[lint]\nUnusedImport = \"error\"\nfail_on = \"error\"\n",
    );
    assert_eq!(code(&[]), Some(1));
    assert_eq!(code(&["A.groovy"]), Some(0));
    assert_eq!(code(&["A.groovy", "--fail-on", "info"]), Some(1));

    for (args, msg) in [
        (
            &["--lint", "--fail-on", "high"][..],
            "unknown --fail-on `high`",
        ),
        (&["--check", "--fail-on", "error"], "--fail-on needs --lint"),
    ] {
        let o = run(&d.0, args, None);
        assert_eq!(o.status.code(), Some(2), "{args:?}");
        assert!(stderr(&o).contains(msg), "{}", stderr(&o));
    }
}

#[test]
fn fail_on_with_fix_strict_and_baseline() {
    let d = severity_dir(
        "fail-on-fix",
        "fail_on = \"error\"\nUnusedImport = \"error\"",
    );
    // --diff wrote nothing, so an error it would fix still fails; one below the level doesn't
    let code = |args: &[&str]| run(&d.0, &[&["--lint"], args].concat(), None).status.code();
    assert_eq!(code(&["--fix", "--diff"]), Some(1));
    d.write("B.groovy", "def a = 1;\n");
    assert_eq!(code(&["--fix", "--diff", "B.groovy"]), Some(0));

    // the baseline holds a violation whatever its severity, and doesn't record one
    let o = run(&d.0, &["--lint", "--write-baseline"], None);
    assert_eq!(o.status.code(), Some(0));
    assert!(stderr(&o).contains("wrote 3 violations"), "{}", stderr(&o));
    d.write(
        ".groovyfmt.toml",
        "[lint]\nUnnecessarySemicolon = \"error\"\n",
    );
    let base = ["--baseline", ".groovyfmt-baseline.json"];
    let o = run(&d.0, &[&["--lint"], &base[..]].concat(), None);
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(stderr(&o), "0 violations in 2 files, 3 in the baseline\n");
    // --strict still fails on a stale entry and a skipped file, which have no severity
    d.write("B.groovy", "def a = 1\n");
    let strict = ["--strict", "--fail-on", "none"];
    assert_eq!(code(&[&base[..], &strict].concat()), Some(1));
    assert_eq!(code(&strict), Some(0));
    d.write("B.groovy", "def a = {\n");
    assert_eq!(code(&strict), Some(1));

    // a suppressed violation is gone, however serious
    d.write("B.groovy", "def a = 1; // groovyfmt-ignore\n");
    assert_eq!(code(&["B.groovy"]), Some(0));
    // --fix fixes every severity
    d.write("B.groovy", LINTED);
    d.write(".groovyfmt.toml", &format!("[lint]\n{MIXED}\n"));
    assert_eq!(code(&["--fix", "--fail-on", "error"]), Some(0));
    assert_eq!(d.read("B.groovy"), "def a = 1\n");
}

#[test]
fn presets_choose_the_rules_and_rules_says_so() {
    let d = Dir::new("presets");
    d.write("A.groovy", LINTED);
    d.write(
        "build.gradle",
        "dependencies {\n    implementation 'a:b:+'\n}\ndef a = 1;\n",
    );
    let lint = || {
        let o = run(&d.0, &["--lint"], None);
        let rules: Vec<String> = stdout(&o)
            .lines()
            .map(|l| l.split(": ").nth(1).unwrap().to_string())
            .collect();
        rules
    };
    let defaults = [
        "UnusedImport",
        "UnnecessarySemicolon",
        "UnnecessarySemicolon",
    ];
    assert_eq!(lint(), defaults);
    d.write(".groovyfmt.toml", "[lint]\nextends = [\"recommended\"]\n");
    assert_eq!(lint(), defaults);
    d.write(
        ".groovyfmt.toml",
        "[lint]\nextends = [\"gradle\"]\nUnusedImport = \"error\"\nGradleJcenter = false\nGradleRemovedApi = true\n",
    );
    assert_eq!(lint(), ["UnusedImport", "GradleDynamicVersion"]);

    let o = stdout(&run(&d.0, &["--rules"], None));
    assert_eq!(o.lines().count(), groovyfmt::lint::RULES.len());
    for (rule, on, note) in [
        ("UnusedImport", "on ", " [error, config]"),
        ("GradleRemovedApi", "on ", " [config]"),
        ("GradleJcenter", "off", " [config]"),
        ("GradleDynamicVersion", "on ", " [preset gradle]"),
        ("DeadCode", "off", " [in no preset used]"),
    ] {
        let l = o.lines().find(|l| l[5..].starts_with(&format!("{rule} ")));
        let l = l.unwrap_or_else(|| panic!("{rule}: {o}"));
        assert!(l.starts_with(on) && l.ends_with(note), "{l}");
    }

    d.write(".groovyfmt.toml", "[lint]\nextends = [\"nope\"]\n");
    let o = run(&d.0, &["--lint"], None);
    assert_eq!(o.status.code(), Some(2));
    assert!(
        stderr(&o).contains("unknown preset `nope` in `lint.extends` (known: recommended, all, gradle, jenkins, spock)"),
        "{}",
        stderr(&o)
    );
}

#[test]
fn fix_takes_the_rules_to_fix_or_to_leave() {
    const SRC: &str = "import a.b.Unused\nimport a.b.C\nimport a.b.C\ndef a = 1;\nC c\n";
    let fix = |args: &[&str]| {
        let d = Dir::new("fix-rules");
        d.write("A.groovy", SRC);
        let o = run(&d.0, &[&["--lint"], args, &["A.groovy"]].concat(), None);
        // what is left is still reported, and running it again changes nothing
        let fixed = d.read("A.groovy");
        run(&d.0, &[&["--lint"], args, &["A.groovy"]].concat(), None);
        assert_eq!(d.read("A.groovy"), fixed, "{args:?}");
        (fixed, o.status.code(), stdout(&o).lines().count())
    };
    let no_semi = SRC.replace(';', "");
    let one_c = SRC.replacen("import a.b.C\n", "", 1);
    let all = "import a.b.C\ndef a = 1\nC c\n".to_string();
    assert_eq!(fix(&["--fix"]), (all.clone(), Some(0), 0));
    assert_eq!(
        fix(&["--fix=UnnecessarySemicolon"]),
        (no_semi.clone(), Some(1), 2)
    );
    assert_eq!(
        fix(&["--fix=UnnecessarySemicolon, UnusedImport,DuplicateImport"]),
        (all, Some(0), 0)
    );
    assert_eq!(
        fix(&["--fix=-UnusedImport,-DuplicateImport"]),
        (no_semi.clone(), Some(1), 2)
    );
    // given twice, the lists add up; a rule with no fix may be left out of the fixing
    assert_eq!(
        fix(&[
            "--fix=-UnusedImport",
            "--fix=-UnnecessarySemicolon,-DeadCode"
        ]),
        (one_c, Some(1), 2)
    );

    let d = Dir::new("fix-rules-bad");
    d.write("A.groovy", SRC);
    d.write(".groovyfmt.toml", "[lint]\nUnnecessarySemicolon = false\n");
    for (arg, msg) in [
        (
            "--fix=UnusedImports",
            "--fix: unknown rule `UnusedImports` (did you mean `UnusedImport`?)",
        ),
        ("--fix=-unusedimport", "did you mean `UnusedImport`?"),
        ("--fix=false", "unknown rule `false` (--rules lists them)"),
        ("--fix=", "unknown rule ``"),
        ("--fix=UnusedImport,", "unknown rule ``"),
        ("--fix=DeadCode", "--fix: DeadCode has no automatic fix"),
        ("--fix=UnusedImport,-DuplicateImport", "not both"),
    ] {
        let o = run(&d.0, &["--lint", arg], None);
        assert_eq!(o.status.code(), Some(2), "{arg}");
        assert!(stderr(&o).contains(msg), "{arg}: {}", stderr(&o));
        assert_eq!(d.read("A.groovy"), SRC, "{arg}");
    }
    // naming a rule doesn't turn it on
    let o = run(&d.0, &["--lint", "--fix=UnnecessarySemicolon"], None);
    assert_eq!(d.read("A.groovy"), SRC);
    assert!(
        stderr(&o).starts_with("fixed 0 violations"),
        "{}",
        stderr(&o)
    );
    // --fix still takes no separate word: that is a path
    let o = run(&d.0, &["--lint", "--fix", "UnusedImport"], None);
    assert_eq!(o.status.code(), Some(2));
    assert_eq!(d.read("A.groovy"), SRC);
}

#[test]
fn lint_reads_stdin_as_the_file_it_names() {
    let d = Dir::new("lint-stdin");
    d.write("sub/.groovyfmt.toml", "[lint]\nUnusedImport = \"error\"\n");
    let gradle = "import a.b.Unused\nrepositories {\n    jcenter()\n}\ndef a = 1;\n";
    d.write("sub/build.gradle", gradle);
    // byte for byte what linting the file prints, in every format, whether or not it exists
    let as_file = |fmt: &str| {
        run(
            &d.0,
            &["--lint", "--output-format", fmt, "sub/build.gradle"],
            None,
        )
    };
    let as_stdin = |fmt: &str, path: &str| {
        let args = [
            "--lint",
            "--stdin",
            "--output-format",
            fmt,
            "--stdin-filepath",
            path,
        ];
        run(&d.0, &args, Some(gradle))
    };
    for fmt in ["text", "github", "json", "sarif"] {
        let (f, s) = (as_file(fmt), as_stdin(fmt, "sub/build.gradle"));
        assert_eq!(f.status.code(), Some(1), "{fmt}");
        assert!(stdout(&f).contains("GradleJcenter"), "{fmt}");
        assert_eq!(s, f, "{fmt}");
        let new = as_stdin(fmt, "sub/other.gradle");
        assert_eq!(
            stdout(&new).replace("other.gradle", "build.gradle"),
            stdout(&f),
            "{fmt}"
        );
    }

    // without a path: the working directory's config, and no rule that goes by a file's name
    let o = run(&d.0, &["--stdin", "--lint"], Some(gradle));
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(
        stdout(&o),
        "<stdin>:1:1: UnusedImport: The [a.b.Unused] import is never referenced (fixable)\n<stdin>:5:10: UnnecessarySemicolon: Semicolons as line endings can be removed safely (fixable)\n"
    );
    d.write(
        ".groovyfmt.toml",
        "[lint]\nClassNameSameAsFilename = true\n",
    );
    let lint =
        |args: &[&str], src: &str| run(&d.0, &[&["--lint", "--stdin"], args].concat(), Some(src));
    assert_eq!(lint(&[], "class A { }\n").status.code(), Some(0));
    let o = lint(&["--stdin-filepath", "B.groovy"], "class A { }\n");
    assert!(
        stdout(&o).contains("ClassNameSameAsFilename"),
        "{}",
        stdout(&o)
    );
}

#[test]
fn lint_stdin_skips_excludes_and_baselines_like_a_file() {
    let d = Dir::new("lint-stdin-edges");
    d.write(
        ".groovyfmt.toml",
        "exclude = [\"gen/**\"]\nbaseline = \"b.json\"\n",
    );
    d.write("A.groovy", LINTED);
    let o = run(&d.0, &["--lint", "--write-baseline"], None);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    let lint =
        |args: &[&str], src: &str| run(&d.0, &[&["--lint", "--stdin"], args].concat(), Some(src));
    // the buffer is newer than the file: only what is new in it is reported
    let o = lint(
        &["--stdin-filepath", "A.groovy"],
        &format!("{LINTED}def b = 2;\n"),
    );
    assert_eq!(stdout(&o).lines().count(), 1, "{}", stdout(&o));
    assert!(stdout(&o).starts_with("A.groovy:3:10: "), "{}", stdout(&o));
    assert_eq!(d.read("A.groovy"), LINTED);

    let o = lint(&["--stdin-filepath", "gen/A.groovy", "--strict"], LINTED);
    assert_eq!((o.status.code(), stdout(&o)), (Some(0), String::new()));
    let o = lint(
        &["--stdin-filepath", "gen/A.groovy", "--output-format=json"],
        LINTED,
    );
    assert!(stdout(&o).contains("\"files\":[\n]"), "still a document");

    // one that doesn't parse is skipped, as a file is, and --strict says where
    let broken = "def x = {\n";
    let o = lint(&[], broken);
    assert_eq!(o.status.code(), Some(0));
    assert!(stderr(&o).contains("1 skipped"), "{}", stderr(&o));
    let o = lint(&["--strict"], broken);
    assert_eq!(o.status.code(), Some(1));
    assert!(
        stderr(&o).contains("skipped <stdin>: parse error"),
        "{}",
        stderr(&o)
    );
    let o = lint(&["--output-format", "json"], broken);
    assert!(
        stdout(&o).contains("\"rule\":\"ParseError\""),
        "{}",
        stdout(&o)
    );
    assert_eq!(lint(&["--strict"], "").status.code(), Some(0), "empty");

    for (args, msg) in [
        (&["--lint", "--stdin", "--fix"][..], "only reports"),
        (&["--lint", "--stdin", "--write-baseline"], "only reports"),
        (
            &["--lint", "--stdin", "--changed-since", "HEAD"],
            "only reports",
        ),
        (&["--lint", "--stdin", "A.groovy"], "takes no paths"),
        (&["--lint", "--stdin-filepath", "A.groovy"], "needs --stdin"),
        (&["--check", "--stdin"], "can't be combined"),
        (&["--stdin", "--rules"], "can't be combined"),
    ] {
        let o = run(&d.0, args, Some(LINTED));
        assert_eq!(o.status.code(), Some(2), "{args:?}");
        assert!(stderr(&o).contains(msg), "{args:?}: {}", stderr(&o));
    }
}

#[test]
fn checkstyle_gitlab_and_html_reports() {
    let d = Dir::new("ci-reports");
    d.write(
        ".groovyfmt.toml",
        "[lint]\nUnusedImport = \"error\"\nUnnecessarySemicolon = \"info\"\n",
    );
    d.write("A.groovy", LINTED);
    d.write("Broken.groovy", "def x = {\n");
    d.write("Fine.groovy", PRETTY);
    let lint = |args: &[&str]| run(&d.0, &[&["--lint", "--output-format"], args].concat(), None);
    let o = lint(&["checkstyle"]);
    let skipped = "groovyfmt: 1 skipped (the text output with -v shows why)\n".to_string();
    assert_eq!((o.status.code(), stderr(&o)), (Some(1), skipped.clone()));
    assert_eq!(
        stdout(&o),
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<checkstyle version="groovyfmt {}">
<file name="A.groovy">
<error line="1" column="1" severity="error" message="The [a.b.Unused] import is never referenced" source="groovyfmt.UnusedImport"/>
<error line="2" column="10" severity="info" message="Semicolons as line endings can be removed safely" source="groovyfmt.UnnecessarySemicolon"/>
</file>
<file name="Broken.groovy">
<error line="1" column="10" severity="warning" message="expected `}}` to close the `{{` on line 1" source="groovyfmt.ParseError"/>
</file>
</checkstyle>
"#,
            env!("CARGO_PKG_VERSION")
        )
    );
    let o = lint(&["gitlab", "."]);
    assert_eq!((o.status.code(), stderr(&o)), (Some(1), skipped));
    let s = stdout(&o);
    assert_eq!(s.lines().count(), 5, "{s}");
    assert!(s.contains(r#"{"description":"UnusedImport: The [a.b.Unused] import is never referenced","check_name":"UnusedImport","fingerprint":""#), "{s}");
    assert!(
        s.contains(
            r#","severity":"major","location":{"path":"A.groovy","lines":{"begin":1,"end":1}}}"#
        ),
        "{s}"
    );
    let o = lint(&["html"]);
    assert_eq!((o.status.code(), stderr(&o)), (Some(1), String::new()));
    let s = stdout(&o);
    assert!(
        s.starts_with("<!DOCTYPE html>") && s.ends_with("</html>\n"),
        "{s}"
    );
    for part in [
        r#"<tr><td>1:1</td><td class="error">error</td><td><a href="https://github.com/costajohnt/groovyfmt/blob/main/docs/lint.md#rules">UnusedImport</a></td><td>The [a.b.Unused] import is never referenced</td></tr>"#,
        "<h2>Broken.groovy</h2>\n<p>skipped: parse error</p>",
        "<p>2 violations in 3 files (UnnecessarySemicolon 1, UnusedImport 1), 1 error, 1 info, 1 skipped</p>",
    ] {
        assert!(s.contains(part), "{part}\n{s}");
    }
    assert!(!s.contains("Fine.groovy"), "{s}");

    // nothing to report is still a document
    for (fmt, want) in [
        ("checkstyle", "</checkstyle>\n"),
        ("gitlab", "[\n]\n"),
        ("html", "</html>\n"),
    ] {
        let o = lint(&[fmt, "Fine.groovy"]);
        assert_eq!(o.status.code(), Some(0), "{fmt}");
        assert!(stdout(&o).ends_with(want), "{fmt}: {}", stdout(&o));
        let o = run(&d.0, &["--syntax", "--output-format", fmt], None);
        assert!(stdout(&o).contains("ParseError"), "{fmt}: {}", stdout(&o));
        let o = run(&d.0, &["--check", "--output-format", fmt], None);
        assert_eq!(o.status.code(), Some(2), "{fmt}");
        assert!(
            stderr(&o).contains(&format!(
                "--output-format {fmt} works with --lint and --syntax"
            )),
            "{}",
            stderr(&o)
        );
    }
}

#[test]
fn fingerprints_follow_a_violation_however_lines_and_the_baseline_move() {
    let d = Dir::new("fingerprints");
    let prints = |fmt: &str| -> Vec<String> {
        let o = run(&d.0, &["--lint", "--output-format", fmt], None);
        let key = if fmt == "sarif" {
            r#""groovyfmtLine/v1":""#
        } else {
            r#""fingerprint":""#
        };
        stdout(&o)
            .split(key)
            .skip(1)
            .map(|s| s.split('"').next().unwrap().to_string())
            .collect()
    };
    for fmt in ["sarif", "gitlab"] {
        d.write(".groovyfmt.toml", "");
        // the same line twice
        d.write("A.groovy", "foo(1);\nfoo(1);\n");
        let before = prints(fmt);
        assert_eq!(before.len(), 2, "{fmt}");
        assert_ne!(before[0], before[1], "{fmt}");
        d.write(
            "A.groovy",
            "// moved down\n\nfoo(1);\ndef b = 2\n    foo(1);\n",
        );
        assert_eq!(prints(fmt), before, "{fmt}");
        // with the first in a baseline, the second is still the second
        d.write(".groovyfmt.toml", "baseline = \"b.json\"\n");
        d.write("A.groovy", "foo(1);\n");
        run(&d.0, &["--lint", "--write-baseline"], None);
        d.write("A.groovy", "foo(1);\nfoo(1);\n");
        assert_eq!(prints(fmt), before[1..], "{fmt}");
    }
}

#[test]
fn rules_with_several_settings() {
    let d = Dir::new("settings");
    d.write(
        ".groovyfmt.toml",
        "max_line_length = 40\n[lint]\nextends = []\nLineLength = true\nUnnecessarySemicolon = true\nIllegalRegex = [\n    { regex = '\\bprintln\\b', violationMessage = \"use the logger\" },\n    { regex = 'sleep', applyToFileNames = \"*Test.groovy\", severity = \"error\" },\n]\nIllegalString = true\n",
    );
    let src = format!(
        "println 1;\nsleep 2\ndef s = '{}'; sleep 3\n",
        "x".repeat(40)
    );
    d.write("A.groovy", &src);
    d.write("ATest.groovy", &src);
    let o = run(&d.0, &["--lint"], None);
    let long = ":3:41: LineLength: the line has 59 characters (at most 40)\n";
    let print = ":1:1: IllegalRegex: use the logger (error)\n";
    let sleep = ": IllegalRegex: this matches sleep, which isn't allowed (error)\n";
    let semicolon =
        ":1:10: UnnecessarySemicolon: Semicolons as line endings can be removed safely (fixable)\n";
    let test = "ATest.groovy";
    let want = [
        format!("A.groovy{print}A.groovy{semicolon}A.groovy{long}"),
        format!("{test}{print}{test}{semicolon}{test}:2:1{sleep}"),
        format!("{test}{long}{test}:3:53{sleep}"),
    ];
    assert_eq!(stdout(&o), want.concat(), "{}", stderr(&o));
    // a fix goes through whatever these say of the line
    let o = run(&d.0, &["--lint", "--fix"], None);
    assert!(!stdout(&o).contains("Semicolon"), "{}", stdout(&o));
    let rules = stdout(&run(&d.0, &["--rules"], None));
    let line = |rule: &str| {
        rules
            .lines()
            .find(|l| l.contains(rule))
            .unwrap()
            .to_string()
    };
    assert!(line(" LineLength ").contains("{ length = 40, "), "{rules}");
    assert!(
        line(" IllegalRegex ").ends_with(
            " { regex = \"sleep\", applyToFileNames = \"*Test.groovy\" }] [error, config]"
        ),
        "{}",
        line(" IllegalRegex ")
    );
    let o = stdout(&run(&d.0, &["--explain", "IllegalString"], None));
    assert!(o.contains("IllegalString = { string = "), "{o}");
}

#[test]
fn rule_options_reach_every_mode() {
    let d = Dir::new("options");
    d.write(
        ".groovyfmt.toml",
        "[lint]\nextends = []\nUnnecessarySemicolon = { doNotApplyToFileNames = \"B*\", violationMessage = \"no ;\" }\nEmptyCatchBlock = { ignoreRegex = 'ok\\d', severity = \"error\" }\n",
    );
    let src = "a();\ntry { a() } catch (E ok1) { }\n";
    let (a, b) = (d.write("A.groovy", src), d.write("B.groovy", src));
    let o = run(&d.0, &["--lint"], None);
    assert_eq!(
        stdout(&o),
        "A.groovy:1:4: UnnecessarySemicolon: no ; (fixable)\n",
        "{}",
        stderr(&o)
    );
    let o = run(
        &d.0,
        &["--lint", "--stdin", "--stdin-filepath", "B.groovy"],
        Some(src),
    );
    assert_eq!((stdout(&o).as_str(), o.status.code()), ("", Some(0)));
    let o = run(&d.0, &["--lint", "--fix"], None);
    assert_eq!(o.status.code(), Some(0), "{}", stdout(&o));
    assert!(!std::fs::read_to_string(a).unwrap().contains(';'));
    assert_eq!(std::fs::read_to_string(b).unwrap(), src, "left alone");

    let rules = stdout(&run(&d.0, &["--rules"], None));
    for (rule, end) in [
        (
            "on   EmptyCatchBlock ",
            " { ignoreRegex = 'ok\\d' } [error, config]",
        ),
        (
            "off  BuilderMethodWithSideEffects ",
            " { methodNameRegex = \"create.*|make.*|build.*\" } [in no preset used]",
        ),
    ] {
        let line = rules.lines().find(|l| l.starts_with(rule)).unwrap();
        assert!(line.ends_with(end), "{line}");
    }
    let o = stdout(&run(&d.0, &["--explain", "EmptyCatchBlock"], None));
    assert!(
        o.contains("\nOptions:\n    ignoreRegex: leave out a catch whose")
            && o.contains(
                "\nIts options here:\n    EmptyCatchBlock = { ignoreRegex = 'ok\\d' }\n\nTurn it off"
            ),
        "{o}"
    );
    d.write(
        ".groovyfmt.toml",
        "[lint]\nEmptyCatchBlock = { ignoreRegex = '(?!a)' }\n",
    );
    let o = run(&d.0, &["--lint"], None);
    assert_eq!(o.status.code(), Some(2));
    assert!(
        stderr(&o).contains(".groovyfmt.toml: `lint.EmptyCatchBlock.ignoreRegex`: lookahead"),
        "{}",
        stderr(&o)
    );
}
