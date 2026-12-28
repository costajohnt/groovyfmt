//! The documents of `--output-format`: JSON (schema in docs/output-formats.md, versioned by
//! `JSON_VERSION`), SARIF 2.1.0, Checkstyle XML, GitLab Code Quality JSON and an HTML page.
//! Written by hand to stay free of dependencies. File names and messages, which quote source
//! text, are untrusted: every one goes through `string` in JSON and `xml` in XML and HTML.

use crate::lint::{RULES, Severity};
use std::fmt::Write;

/// Bumped on any change to the JSON document that could break a reader.
pub const JSON_VERSION: u32 = 1;

/// The rule name of a place a file could not be parsed.
pub const PARSE_RULE: &str = "ParseError";

const PARSE_RULE_DESCRIPTION: &str = "a place groovyfmt could not parse; the file was not formatted or linted (the grammar is not the compiler, so valid code can fail too)";

pub struct Diagnostic {
    pub rule: &'static str,
    pub severity: Severity,
    pub message: String,
    pub line: usize,
    pub col: usize,
    pub end_line: usize,
    pub end_col: usize,
    pub fixable: bool,
    /// The baseline's fingerprint and index of a lint violation (`baseline::keys`).
    pub fingerprint: Option<(String, usize)>,
}

pub struct FileReport {
    /// As the text output names the file, unescaped.
    pub path: String,
    /// unchanged, would_reformat, reformatted, fixed, skipped or error
    pub status: &'static str,
    /// Why the file was skipped, the error, or (`--fix`) why it was not fixed.
    pub reason: Option<String>,
    pub diagnostics: Vec<Diagnostic>,
}

/// A JSON string literal. Every control character (C0, DEL and C1, which terminals act on)
/// and bidi control (`unsafe_char`) is escaped, and so is the `[` of `##[`, which the GitHub Actions runner takes as a
/// workflow command anywhere in a log line. All of it decodes back to the original text.
pub fn string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    let mut hashes = 0;
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '[' if hashes >= 2 => out.push_str("\\u005b"),
            c if crate::unsafe_char(c) => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
        hashes = if c == '#' { hashes + 1 } else { 0 };
    }
    out.push('"');
    out
}

fn opt(s: Option<&str>) -> String {
    s.map_or_else(|| "null".into(), string)
}

/// The `--output-format json` document: one line per file between the head and the summary.
pub fn json(files: &[FileReport]) -> String {
    json_with(files, &[])
}

/// `json`, with more counts at the end of the summary (`--lint` with a baseline).
pub fn json_with(files: &[FileReport], extra: &[(&str, usize)]) -> String {
    let mut s = format!("{{\"version\":{JSON_VERSION},\"files\":[");
    let count = |st: &str| files.iter().filter(|f| f.status == st).count();
    let mut diagnostics = 0;
    for (i, f) in files.iter().enumerate() {
        s.push_str(if i == 0 { "\n" } else { ",\n" });
        let _ = write!(
            s,
            "{{\"path\":{},\"status\":{},\"skip_reason\":{},\"diagnostics\":[",
            string(&f.path),
            string(f.status),
            opt(f.reason.as_deref())
        );
        for (j, d) in f.diagnostics.iter().enumerate() {
            diagnostics += 1;
            if j > 0 {
                s.push(',');
            }
            let _ = write!(
                s,
                "{{\"rule\":{},\"severity\":\"{}\",\"message\":{},\"line\":{},\"column\":{},\"end_line\":{},\"end_column\":{},\"fixable\":{}}}",
                string(d.rule),
                d.severity.name(),
                string(&d.message),
                d.line,
                d.col,
                d.end_line,
                d.end_col,
                d.fixable
            );
        }
        s.push_str("]}");
    }
    let extra: String = extra
        .iter()
        .map(|(k, n)| format!(",{}:{n}", string(k)))
        .collect();
    let _ = writeln!(
        s,
        "\n],\"summary\":{{\"files\":{},\"unchanged\":{},\"would_reformat\":{},\"reformatted\":{},\"fixed\":{},\"skipped\":{},\"errors\":{},\"diagnostics\":{diagnostics}{extra}}}}}",
        files.len(),
        count("unchanged"),
        count("would_reformat"),
        count("reformatted"),
        count("fixed"),
        count("skipped"),
        count("error"),
    );
    s
}

/// GitHub Actions workflow-command escaping for property values and messages.
fn gh_escape(s: &str, property: bool) -> String {
    let s = s
        .replace('%', "%25")
        .replace('\r', "%0D")
        .replace('\n', "%0A");
    if property {
        s.replace(':', "%3A").replace(',', "%2C")
    } else {
        s
    }
}

/// One `--output-format github` line, a GitHub Actions workflow command:
/// `::{command} file=F[,line=L,col=C][,title=T]::{message}`, each part escaped as the runner
/// reads it. `file` and `message` come as the text output shows them (`crate::printable`),
/// which keeps control characters and `##[` out.
pub fn github(
    command: &str,
    file: &str,
    at: Option<(usize, usize)>,
    title: Option<&str>,
    message: &str,
) -> String {
    let mut s = format!("::{command} file={}", gh_escape(file, true));
    if let Some((line, col)) = at {
        let _ = write!(s, ",line={line},col={col}");
    }
    if let Some(title) = title {
        let _ = write!(s, ",title={}", gh_escape(title, true));
    }
    let _ = write!(s, "::{}", gh_escape(message, false));
    s
}

/// A path as a SARIF `artifactLocation.uri`, a relative (or absolute-path) URI reference:
/// every byte other than unreserved characters and `/` percent-encoded.
fn uri(path: &str) -> String {
    let mut out = String::new();
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
            out.push(b as char);
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

/// A SARIF message, in which `[text](url)` is a link, so quoted source can't place one. A space
/// between the two is enough, and unlike a `\` reads well in a viewer that shows it as it is.
fn sarif_text(message: &str) -> String {
    message.replace("](", "] (")
}

/// The part of docs/lint.md about a rule.
fn help_uri(rule: &str) -> String {
    let page = match rule {
        PARSE_RULE => "usage.md#parse-errors",
        r if r.starts_with("Gradle") => "lint.md#gradle-build-scripts",
        r if r.starts_with("Jenkins") => "lint.md#jenkinsfiles",
        r if r.starts_with("Spock") => "lint.md#spock-specifications",
        _ => "lint.md#rules",
    };
    format!("https://github.com/costajohnt/groovyfmt/blob/main/docs/{page}")
}

/// `text`, or its first sentences that fit the 1,024 characters GitHub takes.
fn full_description(text: &str) -> &str {
    match text.char_indices().nth(1024) {
        None => text,
        Some((end, _)) => match text[..end].rfind(". ") {
            Some(dot) => &text[..=dot],
            None => &text[..end],
        },
    }
}

/// The `--output-format sarif` log: lint violations and parse errors as results, for
/// GitHub code scanning (`github/codeql-action/upload-sarif`) and other SARIF readers.
pub fn sarif(files: &[FileReport], version: &str) -> String {
    let rules: Vec<(&str, &str, &str, bool)> = RULES
        .iter()
        .map(|r| (r.name, r.description, r.why, r.default))
        .chain([(
            PARSE_RULE,
            PARSE_RULE_DESCRIPTION,
            PARSE_RULE_DESCRIPTION,
            true,
        )])
        .collect();
    let mut s = String::from(
        "{\"$schema\":\"https://json.schemastore.org/sarif-2.1.0.json\",\"version\":\"2.1.0\",\"runs\":[{\"tool\":{\"driver\":{\"name\":\"groovyfmt\",",
    );
    let _ = write!(
        s,
        "\"version\":{},\"informationUri\":\"https://github.com/costajohnt/groovyfmt\",\"rules\":[",
        string(version)
    );
    for (i, (id, description, why, on)) in rules.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let _ = write!(
            s,
            "\n{{\"id\":{},\"shortDescription\":{{\"text\":{}}},\"fullDescription\":{{\"text\":{}}},\"helpUri\":{},\"defaultConfiguration\":{{\"level\":\"warning\",\"enabled\":{on}}}}}",
            string(id),
            string(description),
            string(full_description(why)),
            string(&help_uri(id))
        );
    }
    s.push_str("]}},\"columnKind\":\"unicodeCodePoints\",\"results\":[");
    let mut first = true;
    for f in files {
        for d in &f.diagnostics {
            let index = rules.iter().position(|r| r.0 == d.rule).unwrap_or(0);
            s.push_str(if first { "\n" } else { ",\n" });
            first = false;
            // a name of its own: GitHub works out its `primaryLocationLineHash` when a log
            // has none, and another value for it would reopen every alert
            let fingerprint = d.fingerprint.as_ref().map_or(String::new(), |(fp, i)| {
                format!(
                    ",\"partialFingerprints\":{{\"groovyfmtLine/v1\":{}}}",
                    string(&format!("{fp}:{i}"))
                )
            });
            let _ = write!(
                s,
                "{{\"ruleId\":{},\"ruleIndex\":{index},\"level\":\"{}\",\"message\":{{\"text\":{}}},\"locations\":[{{\"physicalLocation\":{{\"artifactLocation\":{{\"uri\":{}}},\"region\":{{\"startLine\":{},\"startColumn\":{},\"endLine\":{},\"endColumn\":{}}}}}}}]{fingerprint}}}",
                string(d.rule),
                d.severity.sarif(),
                string(&sarif_text(&d.message)),
                string(&uri(&f.path)),
                d.line,
                d.col,
                d.end_line,
                d.end_col
            );
        }
    }
    s.push_str("\n]}]}\n");
    s
}

/// Text for an XML or HTML text node or quoted attribute, as the text output shows it:
/// control characters, which XML can't hold even escaped, and bidi controls are `\u{..}`.
fn xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in crate::printable(s).chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            // not XML characters
            '\u{fffe}' | '\u{ffff}' => out.push('\u{fffd}'),
            c => out.push(c),
        }
    }
    out
}

/// The files with diagnostics.
fn reported(files: &[FileReport]) -> impl Iterator<Item = &FileReport> {
    files.iter().filter(|f| !f.diagnostics.is_empty())
}

/// The `--output-format checkstyle` report, which Jenkins' Warnings plugin and many other CI
/// tools read.
pub fn checkstyle(files: &[FileReport], version: &str) -> String {
    let mut s = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<checkstyle version=\"groovyfmt {}\">\n",
        xml(version)
    );
    for f in reported(files) {
        let _ = writeln!(s, "<file name=\"{}\">", xml(&f.path));
        for d in &f.diagnostics {
            let _ = writeln!(
                s,
                "<error line=\"{}\" column=\"{}\" severity=\"{}\" message=\"{}\" source=\"groovyfmt.{}\"/>",
                d.line,
                d.col,
                d.severity.name(),
                xml(&d.message),
                d.rule
            );
        }
        s.push_str("</file>\n");
    }
    s.push_str("</checkstyle>\n");
    s
}

/// The `--output-format gitlab` report: GitLab's Code Quality JSON.
pub fn gitlab(files: &[FileReport]) -> String {
    let mut s = String::from("[");
    let mut first = true;
    for f in reported(files) {
        // GitLab wants the repository's name for the file, without `./`
        let path = f.path.strip_prefix("./").unwrap_or(&f.path);
        for (n, d) in f.diagnostics.iter().enumerate() {
            s.push_str(if first { "\n" } else { ",\n" });
            first = false;
            // a parse error has no line to go by: the nth of its file
            let (line, i) = match &d.fingerprint {
                Some((fp, i)) => (fp.as_str(), *i),
                None => ("", n),
            };
            let fingerprint = crate::baseline::hash(&format!("{path}\n{}\n{line}\n{i}", d.rule));
            let severity = match d.severity {
                Severity::Error => "major",
                Severity::Warning => "minor",
                Severity::Info => "info",
            };
            let _ = write!(
                s,
                "{{\"description\":{},\"check_name\":{},\"fingerprint\":\"{fingerprint}\",\"severity\":\"{severity}\",\"location\":{{\"path\":{},\"lines\":{{\"begin\":{},\"end\":{}}}}}}}",
                string(&format!("{}: {}", d.rule, d.message)),
                string(d.rule),
                string(path),
                d.line,
                d.end_line
            );
        }
    }
    s.push_str("\n]\n");
    s
}

/// The `--output-format html` report: one page with no script and nothing to load, which its
/// Content-Security-Policy also forbids. `summary` is the text output's last line.
pub fn html(files: &[FileReport], summary: &str) -> String {
    let mut s = String::from(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'\">\n<meta name=\"viewport\" content=\"width=device-width\">\n<title>groovyfmt report</title>\n<style>\n:root{color-scheme:light dark}\nbody{font:15px/1.5 system-ui,sans-serif;margin:2em auto;max-width:75em;padding:0 1em}\nh2{font:600 1em ui-monospace,monospace;margin:2em 0 .5em;overflow-wrap:anywhere}\ntable{border-collapse:collapse;width:100%}\ntd{border-top:1px solid #8884;padding:.3em .8em .3em 0;vertical-align:top}\ntd:last-child{overflow-wrap:anywhere;width:100%}\n.error{color:#d1242f;font-weight:600}\n</style>\n</head>\n<body>\n<h1>groovyfmt report</h1>\n",
    );
    let _ = writeln!(s, "<p>{}</p>", xml(summary));
    let skipped = |f: &&FileReport| matches!(f.status, "skipped" | "error");
    for f in files
        .iter()
        .filter(|f| skipped(f) || !f.diagnostics.is_empty())
    {
        let _ = writeln!(s, "<h2>{}</h2>", xml(&f.path));
        if let Some(why) = f.reason.as_deref().filter(|_| skipped(&f)) {
            let _ = writeln!(s, "<p>{}: {}</p>", f.status, xml(why));
        }
        if f.diagnostics.is_empty() {
            continue;
        }
        s.push_str("<table>\n");
        for d in &f.diagnostics {
            let severity = d.severity.name();
            let _ = writeln!(
                s,
                "<tr><td>{}:{}</td><td class=\"{severity}\">{severity}</td><td><a href=\"{}\">{}</a></td><td>{}</td></tr>",
                d.line,
                d.col,
                xml(&help_uri(d.rule)),
                d.rule,
                xml(&d.message)
            );
        }
        s.push_str("</table>\n");
    }
    s.push_str("</body>\n</html>\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(path: &str, message: &str, severity: Severity) -> FileReport {
        FileReport {
            path: path.into(),
            status: "unchanged",
            reason: None,
            diagnostics: vec![Diagnostic {
                rule: "DeadCode",
                severity,
                message: message.into(),
                line: 2,
                col: 3,
                end_line: 4,
                end_col: 5,
                fixable: false,
                fingerprint: Some(("00ff".into(), 1)),
            }],
        }
    }

    #[test]
    fn checkstyle_and_html_escape_names_and_messages() {
        let evil = "\"'><script>&amp;]]></file>\n\x1b##[error]\u{202e}\u{ffff}";
        let files = [report(evil, evil, Severity::Error)];
        let want = "&quot;&#39;&gt;&lt;script&gt;&amp;amp;]]&gt;&lt;/file&gt;\\n\\u{1b}##\\[error]\\u{202e}\u{fffd}";
        let c = checkstyle(&files, "1");
        assert_eq!(
            c,
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<checkstyle version=\"groovyfmt 1\">\n<file name=\"{want}\">\n<error line=\"2\" column=\"3\" severity=\"error\" message=\"{want}\" source=\"groovyfmt.DeadCode\"/>\n</file>\n</checkstyle>\n"
            )
        );
        let h = html(&files, evil);
        assert_eq!(h.matches(want).count(), 3, "{h}");
        assert!(!h.contains("<script"), "{h}");
        // the page loads nothing: every link is a rule's documentation
        assert_eq!(
            h.matches("href=").count(),
            h.matches("href=\"https://github.com/costajohnt/").count()
        );
        assert!(!h.contains("src=") && !h.contains("@import") && !h.contains("url("));
    }

    #[test]
    fn gitlab_reports_have_paths_severities_and_distinct_fingerprints() {
        let mut two = report("./src/A \"b\".groovy", "##[x]\u{202e}", Severity::Warning);
        let mut again = report("x", "m", Severity::Info).diagnostics.remove(0);
        again.fingerprint = Some(("00ff".into(), 2));
        two.diagnostics.push(again);
        let doc = gitlab(&[two, report("B.groovy", "m", Severity::Error)]);
        let crate::json::Value::Arr(all) = crate::json::parse(&doc).unwrap() else {
            panic!("{doc}")
        };
        let field = |k: &str| -> Vec<_> { all.iter().map(|v| v.get(k).str().unwrap()).collect() };
        assert_eq!(field("severity"), ["minor", "info", "major"]);
        assert_eq!(field("check_name"), ["DeadCode"; 3]);
        assert_eq!(field("description")[0], "DeadCode: ##[x]\u{202e}");
        assert!(!doc.contains("##[") && !doc.contains('\u{202e}'), "{doc}");
        let mut prints = field("fingerprint");
        prints.sort_unstable();
        prints.dedup();
        assert_eq!(prints.len(), 3, "{doc}");
        let at = all[0].get("location");
        assert_eq!(at.get("path").str(), Some("src/A \"b\".groovy"));
        assert_eq!(at.get("lines").get("begin").u32(), Some(2));
        assert_eq!(gitlab(&[]), "[\n]\n");
    }

    #[test]
    fn sarif_descriptions_fit_and_link_to_the_docs() {
        for r in RULES {
            let d = full_description(r.why);
            assert!(!d.is_empty() && d.chars().count() <= 1024, "{}", r.name);
            assert!(
                r.why.starts_with(d) && d.ends_with(['.', ')']),
                "{}: {d}",
                r.name
            );
        }
        assert_eq!(full_description("short"), "short");
        let long = format!("One. {}", "\u{e9}".repeat(2000));
        assert_eq!(full_description(&long), "One.");
        // the headings the links name
        let docs = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("docs");
        if docs.is_dir() {
            for rule in [
                "GradleJcenter",
                "JenkinsStageName",
                "SpockBlockOrder",
                "DeadCode",
                PARSE_RULE,
            ] {
                let uri = help_uri(rule);
                let (page, anchor) = uri.rsplit('/').next().unwrap().split_once('#').unwrap();
                let text = std::fs::read_to_string(docs.join(page)).unwrap();
                let found = text.lines().filter_map(|l| l.strip_prefix('#')).any(|l| {
                    l.trim_start_matches('#')
                        .trim()
                        .to_lowercase()
                        .replace(' ', "-")
                        == anchor
                });
                assert!(found, "{uri}");
            }
        }
    }

    #[test]
    fn strings_escape_quotes_controls_and_workflow_commands() {
        assert_eq!(string("a\"b\\c"), r#""a\"b\\c""#);
        assert_eq!(
            string("\n\r\t\x00\x1b\x7f\u{9b}"),
            r#""\n\r\t\u0000\u001b\u007f\u009b""#
        );
        assert_eq!(string("é ✓ 😀"), "\"é ✓ 😀\"");
        assert_eq!(string("a\u{202e}b"), r#""a\u202eb""#);
        // `[` is `[`
        let lb = "\\u005b";
        assert_eq!(
            string("x##[error]##[#[ ###["),
            format!("\"x##{lb}error]##{lb}#[ ###{lb}\"")
        );
        assert!(!string("##[a]").contains("##["));
    }

    #[test]
    fn sarif_messages_hold_no_links() {
        assert_eq!(
            sarif_text("Stage name 'see [a](https://x.example)' is used twice"),
            "Stage name 'see [a] (https://x.example)' is used twice"
        );
        let plain = "The [a.B] import is never referenced";
        assert_eq!(sarif_text(plain), plain);
        let file = FileReport {
            path: "A".into(),
            status: "violations",
            reason: None,
            diagnostics: vec![Diagnostic {
                rule: "DeadCode",
                severity: Severity::Info,
                fingerprint: None,
                message: "[a](b)".into(),
                line: 1,
                col: 1,
                end_line: 1,
                end_col: 2,
                fixable: false,
            }],
        };
        let s = sarif(&[file], "1");
        assert!(
            s.contains(r#""level":"note","message":{"text":"[a] (b)""#),
            "{s}"
        );
    }

    #[test]
    fn gh_escape_properties_and_messages() {
        assert_eq!(gh_escape("a:b,c%\r\n", true), "a%3Ab%2Cc%25%0D%0A");
        assert_eq!(gh_escape("a:b,c%\n", false), "a:b,c%25%0A");
    }

    #[test]
    fn github_lines_escape_properties_and_messages() {
        assert_eq!(
            github(
                "warning",
                "a:b,c%\r\n.groovy",
                Some((3, 4)),
                Some("Rule"),
                "x: y, 50%\r\nz"
            ),
            "::warning file=a%3Ab%2Cc%25%0D%0A.groovy,line=3,col=4,title=Rule::x: y, 50%25%0D%0Az"
        );
        assert_eq!(
            github(
                "error",
                "A.groovy",
                None,
                None,
                "Not formatted: parse error"
            ),
            "::error file=A.groovy::Not formatted: parse error"
        );
        // as main passes them: through `printable`, which escapes controls and `##[`
        let (name, message) = ("::x##[e]\x1b.groovy", "m ::warning::##[error]\x07\n");
        let line = github(
            "warning",
            &crate::printable(name),
            Some((1, 2)),
            Some("could not parse"),
            &crate::printable(message),
        );
        assert_eq!(
            line,
            "::warning file=%3A%3Ax##\\[e]\\u{1b}.groovy,line=1,col=2,title=could not parse::m ::warning::##\\[error]\\u{7}\\n"
        );
    }

    #[test]
    fn json_and_sarif_escape_names_and_messages() {
        let files = [FileReport {
            path: "::x##[e]\n\x1b.groovy".into(),
            status: "skipped",
            reason: Some("::warning::##[error]\r".into()),
            diagnostics: vec![Diagnostic {
                rule: PARSE_RULE,
                severity: Severity::Warning,
                fingerprint: None,
                message: "::error::##[e]\x07\n".into(),
                line: 1,
                col: 1,
                end_line: 1,
                end_col: 2,
                fixable: false,
            }],
        }];
        for doc in [
            json(&files),
            sarif(&files, "0"),
            checkstyle(&files, "0"),
            gitlab(&files),
            html(&files, "::warning::##[x]"),
        ] {
            assert!(!doc.contains("##["), "{doc}");
            assert!(!doc.contains('\x1b') && !doc.contains('\x07') && !doc.contains('\r'));
            assert!(
                doc.lines().all(|l| !l.trim_start().starts_with("::")),
                "{doc}"
            );
        }
        let j = json(&files);
        assert!(
            j.contains(r#""path":"::x##\u005be]\n\u001b.groovy""#),
            "{j}"
        );
        assert!(
            j.contains(r#""message":"::error::##\u005be]\u0007\n""#),
            "{j}"
        );
        let s = sarif(&files, "0");
        assert!(
            s.contains(r#""uri":"%3A%3Ax%23%23%5Be%5D%0A%1B.groovy""#),
            "{s}"
        );
    }

    #[test]
    fn uris_percent_encode_everything_but_unreserved_and_slashes() {
        assert_eq!(uri("src/A-b_c.~1.groovy"), "src/A-b_c.~1.groovy");
        assert_eq!(uri("a b/%#?é.groovy"), "a%20b/%25%23%3F%C3%A9.groovy");
    }
}
