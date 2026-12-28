//! What the command line prints: report lines, `--diff` patches, the documents of the other
//! formats (through `report`), and fatal errors.

use crate::lint::Severity;
use crate::report::{self, Diagnostic, FileReport};
use crate::syntax::{self, SyntaxError};
use crate::{diff, display_path, lint, printable, unsafe_char};
use std::io::Write;
use std::path::Path;
use std::time::Instant;
/// `--output-format`: report lines as text or as GitHub Actions workflow commands, or one
/// document on stdout instead.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum OutputFormat {
    #[default]
    Text,
    Github,
    Json,
    Sarif,
    Checkstyle,
    Gitlab,
    Html,
}

impl OutputFormat {
    pub const ALL: [(&str, OutputFormat); 7] = [
        ("text", OutputFormat::Text),
        ("github", OutputFormat::Github),
        ("json", OutputFormat::Json),
        ("sarif", OutputFormat::Sarif),
        ("checkstyle", OutputFormat::Checkstyle),
        ("gitlab", OutputFormat::Gitlab),
        ("html", OutputFormat::Html),
    ];

    pub fn name(self) -> &'static str {
        Self::ALL.iter().find(|f| f.1 == self).map_or("", |f| f.0)
    }

    /// Whether it prints what tells a violation from the others, however lines move.
    pub fn fingerprints(self) -> bool {
        matches!(self, OutputFormat::Sarif | OutputFormat::Gitlab)
    }
}

pub fn die(msg: impl std::fmt::Display) -> ! {
    eprintln!("groovyfmt: {}", printable(&msg.to_string()));
    std::process::exit(2);
}

/// One line to stdout. Write errors are ignored, so `groovyfmt --check | head -1` stops
/// printing quietly instead of panicking; the exit status still reflects the results.
pub fn say(line: &str) {
    let _ = writeln!(std::io::stdout().lock(), "{line}");
}

/// A path for display. A leading `:` gets `./` in front, so no report line can start
/// with `::` and be taken as a GitHub Actions workflow command.
pub fn shown(p: &Path) -> String {
    let s = printable(&display_path(p));
    // after any leading whitespace too, in case the log reader trims it
    if s.trim_start().starts_with(':') {
        format!("./{s}")
    } else {
        s
    }
}

/// Where a file failed to parse: the first places, and how many there are in all.
pub type Diag = (Vec<SyntaxError>, usize);

/// `diag` for a skipped file whose reasons are listed (`-v`, `--strict`), else nothing.
pub fn diag_if(listed: bool, src: &str) -> Diag {
    if listed {
        syntax::check(src)
    } else {
        Diag::default()
    }
}

/// One line per place a file failed to parse, and a count of any not shown. To stdout for
/// `--syntax`, else to stderr below the file's `skipped` line.
pub fn report_syntax(name: &str, (shown_errs, total): &Diag, github: bool, out: fn(&str)) {
    for e in shown_errs {
        let message = printable(&e.message);
        out(&if github {
            let at = Some((e.line, e.col));
            report::github("warning", name, at, Some("could not parse"), &message)
        } else {
            format!("{name}:{}:{}: could not parse: {message}", e.line, e.col)
        });
    }
    let more = total - shown_errs.len();
    if more > 0 {
        out(&if github {
            let message = format!("{more} more places not shown");
            report::github("warning", name, None, Some("could not parse"), &message)
        } else {
            format!("{name}: {more} more places groovyfmt could not parse")
        });
    }
}

pub fn to_stderr(line: &str) {
    eprintln!("{line}");
}

/// Text to stdout as it is, errors ignored as in `say`.
pub fn print_raw(s: &str) {
    let _ = std::io::stdout().lock().write_all(s.as_bytes());
}

/// `--diff`: the patch turning `old` into `new`, or a `#` line saying why it isn't shown.
/// A patch has to print the file name and content as they are, so it is withheld when
/// either could act on a terminal, a CI log or the patch itself:
/// - the name goes into the `---` / `+++` headers before anything else is looked at: any
///   `unsafe_char` there (a line break would start a header of its own, naming
///   another file), or a `"` or `\`, which git would quote, withholds it;
/// - the patch is then scanned as a whole, not line by line (splitting into lines would
///   hide a CR): no control character but a tab, a line feed, and a CR right before a line
///   feed (CR LF files diff as they are; that CR ends a line, so nothing can follow it on
///   that line); no bidi embedding, override or isolate, which reorder the code shown (the
///   marks U+200E and U+200F are common in right-to-left text); no `##[` anywhere; no line starting `::` after leading whitespace.
///
/// `git apply` and `patch` skip a `#` line between files, so the rest still applies.
pub fn patch_for(path: &Path, old: &str, new: &str) -> String {
    let name = display_path(path);
    let withheld = || {
        format!(
            "# groovyfmt: {}: diff not shown, as the file name or a changed line holds a control character, a text direction control or a CI workflow command\n",
            shown(path)
        )
    };
    if name
        .chars()
        .any(|c| unsafe_char(c) || c == '"' || c == '\\')
    {
        return withheld();
    }
    let patch = diff::unified(&name, old, new);
    let mut chars = patch.chars().peekable();
    while let Some(c) = chars.next() {
        let crlf = c == '\r' && chars.peek() == Some(&'\n');
        let reorders = matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
        if reorders || (c.is_control() && !matches!(c, '\t' | '\n') && !crlf) {
            return withheld();
        }
    }
    if patch.contains("##[") || patch.split('\n').any(|l| l.trim_start().starts_with("::")) {
        withheld()
    } else {
        patch
    }
}

/// The reason given for a file that doesn't parse.
pub const PARSE_ERROR: &str = "parse error";

pub fn parse_diagnostics((errs, _): Diag) -> Vec<Diagnostic> {
    errs.into_iter()
        .map(|e| Diagnostic {
            rule: report::PARSE_RULE,
            severity: Severity::Warning,
            message: e.message,
            line: e.line,
            col: e.col,
            end_line: e.end_line,
            end_col: e.end_col,
            fixable: false,
            fingerprint: None,
        })
        .collect()
}

/// `fingerprint`: the violation's baseline fingerprint and index, for a format that has them.
pub fn lint_diagnostic(
    v: lint::Violation,
    severity: Severity,
    fingerprint: Option<(String, usize)>,
) -> Diagnostic {
    Diagnostic {
        rule: v.rule,
        severity,
        message: v.message,
        line: v.line,
        col: v.col,
        end_line: v.end_line,
        end_col: v.end_col,
        fixable: v.fix.is_some(),
        fingerprint,
    }
}

/// Where a run's results go. As text (or GitHub lines), each mode prints its own lines as it
/// goes and the summary line here; with any other `--output-format`, the files are
/// collected and printed as one document on stdout instead, with no summary line (errors
/// still go to stderr).
pub struct Out {
    format: OutputFormat,
    files: Vec<FileReport>,
    /// More counts for the JSON summary
    pub extra: Vec<(&'static str, usize)>,
    /// Name each skipped file, with where it failed to parse (`-v` or `--strict`, as text)
    pub listed: bool,
    pub skipped: usize,
    /// A file couldn't be read or written, so the run fails with 2
    pub failed: bool,
}

impl Out {
    pub fn new(format: OutputFormat, listed: bool) -> Out {
        let mut out = Out {
            format,
            files: Vec::new(),
            extra: Vec::new(),
            listed: false,
            skipped: 0,
            failed: false,
        };
        out.listed = listed && out.text();
        out
    }

    /// Report lines, as text or GitHub workflow commands, rather than one document.
    pub fn text(&self) -> bool {
        matches!(self.format, OutputFormat::Text | OutputFormat::Github)
    }

    pub fn file(
        &mut self,
        path: &Path,
        status: &'static str,
        reason: Option<&str>,
        diagnostics: Vec<Diagnostic>,
    ) {
        if !self.text() {
            self.files.push(FileReport {
                path: display_path(path),
                status,
                reason: reason.map(String::from),
                diagnostics,
            });
        }
    }

    /// A file that couldn't be handled. `e` names it first (`read` errors) or not (write
    /// errors); the line on stderr always does, and the record doesn't.
    pub fn error(&mut self, path: &Path, e: &str) {
        let name = format!("{}: ", shown(path));
        let why = e.strip_prefix(&name).unwrap_or(e);
        eprintln!("groovyfmt: {name}{why}");
        self.failed = true;
        self.file(path, "error", Some(why), Vec::new());
    }

    /// A file left alone, and where it failed to parse if that is why.
    pub fn skip(&mut self, path: &Path, why: &str, diag: Diag) {
        self.skipped += 1;
        if self.listed {
            eprintln!("skipped {}: {why}", shown(path));
            report_syntax(&shown(path), &diag, false, to_stderr);
        }
        self.file(path, "skipped", Some(why), parse_diagnostics(diag));
    }

    /// The summary line, with the files skipped and, given `since`, the time taken; and the
    /// exit status: 2 after an error, 1 when something was `found` or, if `strict`, skipped.
    pub fn finish(
        self,
        mut line: String,
        since: Option<Instant>,
        found: bool,
        strict: bool,
    ) -> i32 {
        let (failed, skipped) = (self.failed, self.skipped);
        if skipped > 0 {
            line += &format!(", {skipped} skipped");
            // the page says why itself
            if self.format != OutputFormat::Html {
                line += " (-v shows why)";
            }
        }
        if let Some(t) = since {
            line += &format!(" in {:.2}s", t.elapsed().as_secs_f64());
        }
        self.summary(&line);
        if failed {
            2
        } else {
            i32::from(found || (strict && skipped > 0))
        }
    }

    fn summary(self, line: &str) {
        let doc = match self.format {
            OutputFormat::Text | OutputFormat::Github => return eprintln!("{line}"),
            OutputFormat::Json => report::json_with(&self.files, &self.extra),
            OutputFormat::Sarif => report::sarif(&self.files, env!("CARGO_PKG_VERSION")),
            OutputFormat::Checkstyle => report::checkstyle(&self.files, env!("CARGO_PKG_VERSION")),
            OutputFormat::Gitlab => report::gitlab(&self.files),
            OutputFormat::Html => report::html(&self.files, line),
        };
        let _ = std::io::stdout().lock().write_all(doc.as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn printable_neutralizes_line_breaks() {
        assert_eq!(
            printable("a\n::set-env name=X::y\r"),
            "a\\n::set-env name=X::y\\r"
        );
        assert_eq!(printable("plain é"), "plain é");
        // #310: text that reads in another order; an emoji's joiner stays
        assert_eq!(
            printable("a\u{202e}b\u{2066}c\u{2028}"),
            "a\\u{202e}b\\u{2066}c\\u{2028}"
        );
        assert_eq!(printable("👩\u{200d}💻"), "👩\u{200d}💻");
    }

    #[test]
    fn printable_neutralizes_legacy_workflow_commands() {
        assert_eq!(
            printable("x##[error]y ###[add-mask]z ##[##[w"),
            "x##\\[error]y ###\\[add-mask]z ##\\[##\\[w"
        );
        assert_eq!(printable("#\n#[x"), "#\\n#[x");
        for s in ["a##[b", "##[stop-commands]t%:,\r"] {
            let p = printable(s);
            for out in [
                shown(Path::new(s)),
                report::github("warning", &p, None, Some("t"), &p),
            ] {
                assert!(!out.contains("##["), "{out}");
            }
        }
    }

    #[test]
    fn shown_never_starts_a_line_with_a_colon() {
        assert_eq!(
            shown(Path::new("::warning title=x::y.groovy")),
            "./::warning title=x::y.groovy"
        );
        assert_eq!(shown(Path::new("src/A.groovy")), "src/A.groovy");
        assert_eq!(shown(Path::new(" \u{a0}::x.groovy")), "./ \u{a0}::x.groovy");
    }

    #[cfg(windows)]
    #[test]
    fn windows_paths_print_with_forward_slashes() {
        assert_eq!(shown(Path::new(r"src\a\A.groovy")), "src/a/A.groovy");
        assert_eq!(shown(Path::new(r"C:\x\A.groovy")), "C:/x/A.groovy");
        let p = patch_for(Path::new(r"src\A.groovy"), "x  \n", "x\n");
        assert!(
            p.starts_with("--- a/src/A.groovy\n+++ b/src/A.groovy\n"),
            "{p}"
        );
        // an unpaired surrogate can't be printed; it shows as U+FFFD
        use std::os::windows::ffi::OsStringExt;
        let bad = std::path::PathBuf::from(std::ffi::OsString::from_wide(&[0x61, 0xD800, 0x62]));
        assert_eq!(shown(&bad), "a\u{FFFD}b");
    }

    #[test]
    fn patches_are_withheld_for_unsafe_names_and_content() {
        const UGLY: &str = "class A {\ndef f() {}\n}\n";
        const PRETTY: &str = "class A {\n    def f() {}\n}\n";
        let withheld = |p: &str| patch_for(Path::new(p), UGLY, PRETTY).starts_with("# groovyfmt: ");
        // a name is checked before it reaches a header
        for name in [
            "x\n+++ b/other.groovy",
            "x\r\n+++ b/other.groovy",
            "a\rb.groovy",
            "a\tb.groovy",
            "a\x1b[31m.groovy",
            "a\u{85}b.groovy",
            "q\"x.groovy",
            "b\\s.groovy",
            "x##[error]y.groovy",
        ]
        .into_iter()
        // on Windows `\` separates directories and prints as `/` (windows_paths_print_with_forward_slashes)
        .filter(|n| cfg!(unix) || !n.contains('\\'))
        {
            assert!(withheld(name), "{name:?}");
            let out = patch_for(Path::new(name), UGLY, PRETTY);
            assert_eq!(out.lines().count(), 1, "{name:?}: one notice line");
            assert!(
                out.starts_with("# groovyfmt: ") && !out.contains("##["),
                "{out:?}"
            );
        }
        // a leading `::` in a name lands after `--- a/`, never at a line start
        // #310: text shown in another order; a right-to-left mark in the code is common
        assert!(withheld("a\u{202e}b.groovy"));
        let code = |c: char| {
            let old = format!("x = 1  // {c}\n");
            patch_for(Path::new("A.groovy"), &old, &old.replace("  ", " "))
        };
        assert!(code('\u{202e}').starts_with("# groovyfmt: "));
        assert!(code('\u{2066}').starts_with("# groovyfmt: "));
        assert!(code('\u{200f}').starts_with("--- a/A.groovy"));
        let p = patch_for(Path::new("::warning::x.groovy"), UGLY, PRETTY);
        assert!(p.starts_with("--- a/::warning::x.groovy\n"), "{p}");
        assert!(p.split('\n').all(|l| !l.trim_start().starts_with("::")));
        assert!(!withheld("src/A b-c.groovy"));

        // content: CR LF is kept as it is; a CR anywhere else, ESC, `##[` or a `::` line is not
        let crlf = patch_for(
            Path::new("A.groovy"),
            "class A {\r\ndef f() {}\r\n}\r\n",
            "class A {\r\n    def f() {}\r\n}\r\n",
        );
        assert!(
            crlf.contains("\n-def f() {}\r\n+    def f() {}\r\n"),
            "{crlf:?}"
        );
        for line in [
            "def s = 'a\rb'",
            "def s = '\x1b[2J'",
            "def s = '##[error]'",
            "// x\n::set-output x",
        ] {
            let old = format!("class A {{\n{line}\ndef f() {{}}\n}}\n");
            let new = format!("class A {{\n{line}\n    def f() {{}}\n}}\n");
            assert!(
                patch_for(Path::new("A.groovy"), &old, &new).starts_with("# groovyfmt: "),
                "{line:?}"
            );
        }
    }
}
