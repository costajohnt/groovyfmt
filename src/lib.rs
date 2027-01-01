//! groovyfmt, a formatter and linter for Groovy, Gradle build scripts and Jenkinsfiles.
//!
//! The `groovyfmt` binary is the only supported interface. The modules here are public only
//! so the binary can use them; they are hidden from the docs and may change in any release.

#[doc(hidden)]
pub mod baseline;
#[doc(hidden)]
pub mod codenarc;
mod codenarc_data;
#[doc(hidden)]
pub mod config;
#[doc(hidden)]
pub mod diff;
#[doc(hidden)]
pub mod equiv;
#[doc(hidden)]
pub mod fileio;
#[doc(hidden)]
pub mod fix;
#[doc(hidden)]
pub mod format;
#[doc(hidden)]
pub mod git;
#[doc(hidden)]
pub mod json;
#[doc(hidden)]
pub mod lint;
#[doc(hidden)]
pub mod lsp;
#[doc(hidden)]
pub mod nav;
#[doc(hidden)]
pub mod nextflow;
#[doc(hidden)]
pub mod output;
#[doc(hidden)]
pub mod report;
mod spacing;
#[doc(hidden)]
pub mod syntax;
#[doc(hidden)]
pub mod walk;
mod work;
#[doc(hidden)]
pub mod wrap;
mod yaml;

use std::path::Path;
use tree_sitter::{Node, Parser, Tree};
use tree_sitter_language::LanguageFn;

/// Files larger than this are skipped: generated or vendored code, and a guard against
/// a crafted input exhausting memory. `--lsp` leaves documents this large alone too.
pub const MAX_FILE_BYTES: u64 = 10 * 1024 * 1024;

unsafe extern "C" {
    fn tree_sitter_groovy() -> *const ();
}

// SAFETY: tree_sitter_groovy is the entry point of grammar/parser.c, compiled by build.rs. It
// takes no arguments and returns a pointer to the grammar's static TSLanguage, which is what
// from_raw requires. Outside the tests, the only other unsafe code is in `work`.
const GROOVY: LanguageFn = unsafe { LanguageFn::from_raw(tree_sitter_groovy) };

// one parser per thread, reused: a file is parsed two to four times
thread_local! {
    static PARSER: std::cell::RefCell<Parser> = std::cell::RefCell::new({
        work::count();
        let mut p = Parser::new();
        p.set_language(&GROOVY.into())
            .expect("grammar ABI mismatch");
        p
    });
}

pub fn parse(src: &str) -> Tree {
    // The grammar's lexer reads a NUL byte as the end of input, so a string holding one, which
    // Groovy 2.4, 3 and 4 accept, didn't parse (#184). A copy with each NUL as U+0001, also one
    // byte and taken by the same rules, is parsed instead, so every node's range is the same
    // in `src`.
    let src = if src.contains('\0') {
        std::borrow::Cow::Owned(src.replace('\0', "\u{1}"))
    } else {
        std::borrow::Cow::Borrowed(src)
    };
    PARSER.with_borrow_mut(|p| {
        parse_within(p, &src, &Limits::of(&src)).unwrap_or_else(|| {
            // A tree that is one ERROR over the first character, so that callers treat the
            // file as any other that doesn't parse and no range splits a character (`gave_up`)
            let first = src.chars().next().map_or(1, char::len_utf8);
            p.parse("\u{1}".repeat(first), None)
                .expect("no limit was set")
        })
    })
}

/// Whether `tree` stands in for the tree of `src`, which took more work than `parse` allows:
/// it ends after the first character, where any other tree reaches the end of the file. No file
/// of up to 500 bytes can take that much.
pub(crate) fn gave_up(src: &str, tree: &Tree) -> bool {
    tree.root_node().end_byte() <= 4 && src.len() > 500
}

/// How much work parsing a file may take. All of it is counted and none of it timed, so that a
/// file parses, or doesn't, the same way on every machine.
struct Limits {
    /// Where two readings of the code stay open, the parser can redo work that grows with the
    /// nesting, so chained casts or lambdas (`(a) -> (a) -> ...`) took quadratic time: hours for
    /// a 1 MB file (#312). Of 55,000 real files none needs over 2.4 steps per byte.
    steps: usize,
    /// Lists of nodes made (`work::lists`). A step is a small one only where the code parses. At
    /// each syntax error the parser tries to close everything still open, a node each, so 4 KB
    /// of `}-` took seconds in 14,000 steps (#411). Of 39,550 real files none needs over 7,000.
    lists: usize,
    /// What syntax errors leave open (`work::open`), for the work after them that takes little
    /// memory at first. The readings they leave are compared at the end of the file, in one step
    /// that no limit can stop once it has begun and that took 1.7 GB for 8 KB of `{!}`, about
    /// 100 bytes for each one counted here. And at each error the parser looks back over those
    /// before (`%$<`). In those files it stays under 4,000.
    open: usize,
}

impl Limits {
    fn of(src: &str) -> Self {
        Limits {
            steps: 1_000_000 + 5 * src.len(),
            lists: 1_000_000 + src.len(),
            open: 2_000_000,
        }
    }
}

/// `src` parsed within `limits`, or None.
fn parse_within(p: &mut Parser, src: &str, limits: &Limits) -> Option<Tree> {
    work::reset();
    let over = || work::lists() > limits.lists || work::open() > limits.open;
    // tree-sitter calls back once per 100 steps (OP_COUNT_PER_PARSER_CALLBACK_CHECK)
    let mut left = limits.steps / 100;
    let mut count = |_: &tree_sitter::ParseState| {
        if left == 0 || over() {
            return std::ops::ControlFlow::Break(());
        }
        left -= 1;
        std::ops::ControlFlow::Continue(())
    };
    let options = tree_sitter::ParseOptions::new().progress_callback(&mut count);
    // With much code open, 100 steps can hold dozens of errors that take a second each. So then
    // the parser gets its text in pieces of a token or two, and past a limit it is told that the
    // text ends. A piece holds at least one whole character.
    let bytes = src.as_bytes();
    let mut cut = false;
    let mut read = |from: usize, _| {
        cut |= over();
        let most = match work::nodes() {
            _ if cut => 0,
            0..5_000 => 32_768,
            _ => 4,
        };
        let rest = bytes.get(from..).unwrap_or_default();
        &rest[..most.min(rest.len())]
    };
    let tree = p.parse_with_options(&mut read, None, Some(options));
    if cut || tree.is_none() {
        // else the next parse would resume this one
        p.reset();
        return None;
    }
    tree
}

/// Visit every node in document order. Iterative, so deeply nested input can't overflow the
/// stack; `f` returns false to skip a node's children.
pub fn preorder<'a>(root: Node<'a>, mut f: impl FnMut(Node<'a>) -> bool) {
    preorder_depth(root, |n, _| f(n));
}

/// `preorder`, with each node's depth below `root`.
pub fn preorder_depth<'a>(root: Node<'a>, mut f: impl FnMut(Node<'a>, usize) -> bool) {
    let mut c = root.walk();
    let mut depth = 0;
    loop {
        if f(c.node(), depth) && c.goto_first_child() {
            depth += 1;
            continue;
        }
        while !c.goto_next_sibling() {
            if !c.goto_parent() {
                return;
            }
            depth -= 1;
        }
    }
}

/// Looks up the node at each of a rising series of byte positions, with the nodes above it.
/// `Node::descendant_for_byte_range` and `Node::parent` both start from the root every time,
/// which is quadratic on deeply nested code.
pub(crate) struct Locator<'a> {
    cursor: tree_sitter::TreeCursor<'a>,
    path: Vec<Node<'a>>,
}

impl<'a> Locator<'a> {
    pub fn new(root: Node<'a>) -> Self {
        Locator {
            cursor: root.walk(),
            path: vec![root],
        }
    }

    /// The nodes holding the byte at `i`, the smallest first. `i` is never less than in the
    /// call before.
    pub fn at(&mut self, i: usize) -> impl Iterator<Item = Node<'a>> + '_ {
        while self.path.len() > 1 && self.path.last().is_some_and(|n| n.end_byte() <= i) {
            self.path.pop();
            self.cursor.goto_parent();
        }
        while self.cursor.goto_first_child_for_byte(i).is_some() {
            let n = self.cursor.node();
            if n.start_byte() > i {
                self.cursor.goto_parent();
                break;
            }
            self.path.push(n);
        }
        self.path.iter().rev().copied()
    }
}

/// What a node's kind is named after, for the checks made on every node of a file: `STRING` a
/// string, `COMMENT` a comment, `MODIFIER` a modifier or an annotation. Searching the kind's
/// name for a word costs more than everything else those passes do, so it is done once per kind.
pub(crate) mod kind {
    use tree_sitter::{Language, Node};

    pub const STRING: u8 = 1;
    pub const COMMENT: u8 = 2;
    pub const MODIFIER: u8 = 4;
    pub const EXPRESSION_STATEMENT: u8 = 8;

    /// Whether `n` is of one of the kinds in `of`.
    pub fn is(n: Node, of: u8) -> bool {
        static TABLE: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
        let table = TABLE.get_or_init(|| {
            let lang = Language::new(crate::GROOVY);
            let bits = |id| {
                let kind = lang.node_kind_for_id(id).unwrap_or("");
                let named = |bit, words: &[&str]| {
                    if words.iter().any(|w| kind.contains(w)) {
                        bit
                    } else {
                        0
                    }
                };
                named(STRING, &["string"])
                    // `groovydoc_comment`
                    | named(COMMENT, &["comment", "doc"])
                    | named(MODIFIER, &["annotation", "modifier"])
                    | (u8::from(kind == "expression_statement") * EXPRESSION_STATEMENT)
            };
            (0..lang.node_kind_count())
                .map(|id| u16::try_from(id).map_or(0, bits))
                .collect()
        });
        // an ERROR node's id is past the table, and it is none of these
        table
            .get(usize::from(n.kind_id()))
            .is_some_and(|k| k & of != 0)
    }
}

/// Source text of a node.
pub fn text<'a>(n: Node, src: &'a str) -> &'a str {
    // not `utf8_text`, which checks again that the text is UTF-8
    src.get(n.byte_range()).unwrap_or("")
}

/// First ERROR or MISSING node in document order, if any, and the node it is in, for which
/// `Node::parent` can overflow the stack (see `syntax::describe`).
pub fn first_error(tree: &Tree) -> Option<(Node<'_>, Option<Node<'_>>)> {
    if !tree.root_node().has_error() {
        return None;
    }
    let mut c = tree.walk();
    loop {
        let n = c.node();
        if n.is_error() || n.is_missing() {
            return Some((n, c.goto_parent().then(|| c.node())));
        }
        if n.has_error() && c.goto_first_child() {
            continue;
        }
        while !c.goto_next_sibling() {
            if !c.goto_parent() {
                return None;
            }
        }
    }
}

/// A path as groovyfmt prints it (reports, JSON, SARIF, patch headers, errors): on Windows
/// with `/` between components, so output and patches are the same on every platform. A
/// name that isn't valid Unicode shows U+FFFD in place of the bad part.
pub fn display_path(p: &Path) -> String {
    let s = p.display().to_string();
    // `\` can't be part of a file name on Windows, so this changes only separators
    #[cfg(windows)]
    let s = s.replace('\\', "/");
    s
}

/// The characters in `prefix`, line `row` (0-based) up to a byte column: a column as editors
/// count it, so without a UTF-8 BOM at the start of the file, which they don't show.
pub fn chars_before(prefix: &str, row: usize) -> usize {
    let prefix = match row {
        0 => prefix.strip_prefix('\u{feff}').unwrap_or(prefix),
        _ => prefix,
    };
    prefix.chars().count()
}

/// A character no message prints as it is: a control character, or one that reorders or breaks
/// the text around it (the bidi controls and marks, U+2028 and U+2029), which can make a file
/// name read as another. Zero-width characters stay: emoji and several scripts need them.
pub fn unsafe_char(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// Unsafe characters (`unsafe_char`) escaped, so a crafted file name or file content (lint messages quote
/// source text) can't break a report line or inject CI workflow commands such as `::set-env`.
/// The GitHub Actions runner also takes the older `##[command]` form anywhere in a line, so
/// `##[` becomes `##\[`; nothing printed after this (`gh_escape`, `shown`) adds or removes
/// a `\` or `[`, so the sequence can't come back.
pub fn printable(s: &str) -> String {
    s.chars()
        .map(|c| {
            if unsafe_char(c) {
                c.escape_debug().to_string()
            } else {
                c.to_string()
            }
        })
        .collect::<String>()
        .replace("##[", "##\\[")
}

/// Groovy sources, Gradle build scripts, and Jenkinsfiles: the names a directory walk takes.
/// The same names the editor plugins treat as Groovy, and an extensionless `Jenkinsfile<Name>`
/// (`JenkinsfileBase`), except a backup (`Jenkinsfile~`) or a
/// `Jenkinsfile.*`, `Jenkinsfile_*` or `Jenkinsfile-*` with a suffix that says it is something
/// else (`Jenkinsfile.md`, `Jenkinsfile_k8s.j2`). A walk also reads the pipeline names other
/// than `Jenkinsfile` and `*.jenkinsfile` first, and takes an extensionless script by its
/// shebang (`is_walked_file`).
pub fn is_groovy_file(path: &Path) -> bool {
    let name = &*path
        .file_name()
        .map_or(std::borrow::Cow::Borrowed(""), |n| n.to_string_lossy());
    [".groovy", ".gradle", ".gvy", ".gy", ".gsh"]
        .iter()
        .any(|ext| name.ends_with(ext))
        || (is_jenkinsfile(name)
            && !name.ends_with('~')
            && !jenkinsfile_suffix(name)
                .and_then(|s| s.rsplit_once('.'))
                .is_some_and(|(_, ext)| NOT_GROOVY.contains(&ext.to_ascii_lowercase().as_str())))
}

/// Whether a directory walk takes the file at `path`: a name `is_groovy_file` takes, and for
/// a `Jenkinsfile.*`, `Jenkinsfile_*`, `Jenkinsfile-*`, `Jenkinsfile<Name>`, `*-Jenkinsfile`,
/// `*_Jenkinsfile` or `*.jenkins` not ending in `.groovy`, contents that are Groovy.
/// Such a name may be a template, a Dockerfile or a note (`Jenkinsfile_template`,
/// `Dockerfile.jenkins`) that would only fail the run, or a pipeline with a syntax error,
/// which the run should report (#222). So one that doesn't parse is still taken unless it
/// reads as something else (`not_groovy`) or is a hidden file (a `.jenkins` marker file);
/// then it is left out without a word, as a `.txt` is.
/// Any other file with no extension (and not ending in `~`) is taken when its first line is a
/// groovy shebang (`is_groovy_shebang`); only its first 256 bytes are read, and files with
/// other extensions are never opened.
/// A `.gsh` is also a GLSL geometry shader: one that starts with a `#version`, `#include`,
/// `#define`, `#ifdef`, `#ifndef` or `#extension` directive, after any blank lines and `//` or
/// `/* */` comments (a license header), is left out (#230, #236, #242).
/// A file named on the command line is not read here, and is taken whatever it holds.
pub fn is_walked_file(path: &Path) -> bool {
    let name = &*path
        .file_name()
        .map_or(std::borrow::Cow::Borrowed(""), |n| n.to_string_lossy());
    if !is_groovy_file(path) {
        return Path::new(name).extension().is_none()
            && !name.ends_with('~')
            && has_groovy_shebang(path);
    }
    if name.ends_with(".gsh") {
        return !glsl_shader(path);
    }
    let parse_gated = (jenkinsfile_suffix(name).is_some()
        || name.ends_with("-Jenkinsfile")
        || name.ends_with("_Jenkinsfile")
        || ends_with_ignore_case(name, ".jenkins"))
        && !name.ends_with(".groovy");
    if !parse_gated {
        return true;
    }
    // too large or not UTF-8 is reported when it is read again, as for any other file
    match std::fs::metadata(path) {
        Ok(m) if m.len() <= MAX_FILE_BYTES => {}
        _ => return true,
    }
    match std::fs::read(path).map(String::from_utf8) {
        Ok(Ok(src)) => {
            let tree = parse(&src);
            !tree.root_node().has_error()
                || gave_up(&src, &tree)
                || !(name.starts_with('.') || not_groovy(&src, &tree))
        }
        _ => true,
    }
}

/// Whether `src`, which doesn't parse, reads as something other than Groovy: a first line
/// that is a `#!` for another program (a shell script), or a syntax error (of the first
/// `syntax::MAX_REPORTED`) on a line starting with `#` (a Dockerfile, shell or YAML comment)
/// or a template tag (Jinja `{%`, `{#`, ERB/JSP `<%`, Mustache `{{#`, `{{/`, FreeMarker `<#`),
/// or a first line, past blank lines and `#` comments, that starts a Dockerfile (`FROM `,
/// `ARG `). A pipeline with a typo fails on Groovy code, so it is still reported.
fn not_groovy(src: &str, tree: &Tree) -> bool {
    if src.starts_with("#!") && !is_groovy_shebang(src.as_bytes()) {
        return true;
    }
    if src
        .lines()
        .map(str::trim_start)
        .find(|l| !l.is_empty() && !l.starts_with('#'))
        .is_some_and(|l| l.starts_with("FROM ") || l.starts_with("ARG "))
    {
        return true;
    }
    let (errors, _) = syntax::errors(src, tree);
    errors
        .iter()
        .filter_map(|e| src.lines().nth(e.line - 1))
        .any(|l| {
            let l = l.trim_start();
            ["#", "{%", "{#", "{{#", "{{/", "<%", "<#"]
                .iter()
                .any(|m| l.starts_with(m))
        })
}

/// Whether the first line of the file at `path` is a groovy shebang, reading at most 256 bytes.
fn has_groovy_shebang(path: &Path) -> bool {
    head(path, 256).is_some_and(|h| is_groovy_shebang(&h))
}

/// Whether the file at `path` starts with a GLSL preprocessor directive (`#version`,
/// `#include`, `#define`, `#ifdef`, `#ifndef`, `#extension`) after any whitespace and
/// `//` or `/* */` comments, reading at most 64 KiB. Groovy has no `#` there, so such a file
/// is never a Groovy script.
fn glsl_shader(path: &Path) -> bool {
    let Some(h) = head(path, 64 * 1024) else {
        return false;
    };
    let mut rest = &h[..];
    loop {
        rest = rest.trim_ascii_start();
        if let Some(r) = rest.strip_prefix(b"//") {
            rest = r
                .iter()
                .position(|&b| b == b'\n')
                .map_or(&[][..], |i| &r[i + 1..]);
        } else if let Some(r) = rest.strip_prefix(b"/*") {
            let Some(end) = r.windows(2).position(|w| w == b"*/") else {
                return false;
            };
            rest = &r[end + 2..];
        } else {
            // a Veil shader starts with `#include veil:camera` (#242)
            return [
                &b"#version"[..],
                b"#include",
                b"#define",
                b"#ifdef",
                b"#ifndef",
                b"#extension",
            ]
            .iter()
            .any(|d| rest.starts_with(d));
        }
    }
}

/// The first `max` bytes of the file at `path`.
fn head(path: &Path, max: u64) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut head = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(max).read_to_end(&mut head))
        .ok()
        .map(|_| head)
}

/// Whether `src` starts with a shebang line that runs groovy: `#!groovy`, `#!/usr/bin/groovy`,
/// `#!/usr/bin/env groovy`, with or without arguments (`#!/usr/bin/env -S groovy -cp lib`).
/// A first line that isn't UTF-8 (a binary) isn't one.
pub fn is_groovy_shebang(src: &[u8]) -> bool {
    let line = src.split(|&b| b == b'\n').next().unwrap_or_default();
    let Some(Ok(rest)) = line.strip_prefix(b"#!").map(std::str::from_utf8) else {
        return false;
    };
    let program = |w: &str, name: &str| w.rsplit('/').next() == Some(name);
    let mut words = rest.split_whitespace();
    let mut first = words.next();
    if first.is_some_and(|w| program(w, "env")) {
        // `env` options and `NAME=value` assignments come before the program
        first = words.find(|w| !w.starts_with('-') && !w.contains('='));
    }
    first.is_some_and(|w| program(w, "groovy"))
}

/// Suffixes of `Jenkinsfile.*` (and `Jenkinsfile_*.*`, `Jenkinsfile-*.*`) names that a directory walk leaves alone without reading them:
/// docs, data, templates, patches and backup copies, which would not survive being formatted
/// as Groovy.
const NOT_GROOVY: &[&str] = &[
    "md",
    "txt",
    "adoc",
    "rst",
    "html",
    "orig",
    "rej",
    "bak",
    "swp",
    "tmp",
    "yml",
    "yaml",
    "json",
    "xml",
    "properties",
    "sh",
    "bat",
    "ps1",
    "py",
    "j2",
    "tpl",
    "tmpl",
    "template",
    "erb",
    "mustache",
    "hbs",
    "ftl",
    "patch",
    "diff",
    "cfg",
    "ini",
    "env",
    "toml",
    "log",
];

/// A pipeline by its name: `Jenkinsfile`, `Jenkinsfile.*`, `Jenkinsfile_*`, `Jenkinsfile-*`
/// (`Jenkinsfile_k8s`), an extensionless `Jenkinsfile<Name>` (`JenkinsfileBase`),
/// `*-Jenkinsfile`, `*_Jenkinsfile` (`rstan-Jenkinsfile`), `*.jenkinsfile` or `*.jenkins` (those two in any case: `ci/release.Jenkinsfile`).
pub fn is_jenkinsfile(name: &str) -> bool {
    name == "Jenkinsfile"
        || jenkinsfile_suffix(name).is_some()
        || name.ends_with("-Jenkinsfile")
        || name.ends_with("_Jenkinsfile")
        || ends_with_ignore_case(name, ".jenkinsfile")
        || ends_with_ignore_case(name, ".jenkins")
}

fn ends_with_ignore_case(name: &str, end: &str) -> bool {
    name.len()
        .checked_sub(end.len())
        .and_then(|i| name.get(i..))
        .is_some_and(|tail| tail.eq_ignore_ascii_case(end))
}

/// What follows `Jenkinsfile` in `Jenkinsfile.*`, `Jenkinsfile_*` or `Jenkinsfile-*`,
/// separator included (`.release`, `_k8s`), or in an extensionless `Jenkinsfile*` going on
/// with a capital (`JenkinsfileSnykScan`, #212; not `Jenkinsfiles`).
fn jenkinsfile_suffix(name: &str) -> Option<&str> {
    name.strip_prefix("Jenkinsfile").filter(|rest| {
        rest.starts_with(['.', '_', '-'])
            || (rest.starts_with(|c: char| c.is_ascii_uppercase()) && !rest.contains('.'))
    })
}

/// Directories skipped while walking: hidden ones (except the CI ones in `CI_DIRS`) and common
/// build/vendor output.
/// A directory named explicitly on the command line is always entered.
///
/// `out` and `target` follow the rule for `build` below, except that they are output in a
/// project with only a `.git` too: under a source root they are packages (#195).
///
/// `build` is Gradle's output directory, but also a fine package name
/// (`src/main/groovy/org/acme/build`) or a plain directory (`jobs/build/x/Jenkinsfile`). Its
/// project is the nearest directory above it holding a Gradle or Maven build file
/// (`BUILD_FILES`) or a `.git`. It is output, and skipped, only when that project has a build
/// file and no source root (`SOURCE_ROOTS`: `src`, a Jenkins library's `vars`, a source set's
/// `groovy`) lies between them. So `sub/build` is skipped even in a subproject with no build
/// file of its own, `lib/src/main/groovy/build`, `test/groovy/org/acme/build` (a source set
/// outside `src`) and `vars/build` are entered, a checkout kept under `~/src` doesn't count,
/// and in a repository with a `.git` but no build file (a Jenkins job repository) `build` is
/// an ordinary directory. Outside any project (no build file or `.git` above it), a source
/// root anywhere in its absolute path makes it a package.
/// A project may also keep its sources in a `build` beside its build file: see `holds_sources`.
/// The path is absolute so a walk started inside `src` (`cd src/main/groovy; groovyfmt .`)
/// counts.
pub fn is_skipped_dir(path: &Path) -> bool {
    skipped_dir(path).is_some()
}

/// Why `is_skipped_dir` skips `path`, for `-v`.
pub fn skipped_dir(path: &Path) -> Option<&'static str> {
    let name = &*path
        .file_name()
        .map_or(std::borrow::Cow::Borrowed(""), |n| n.to_string_lossy());
    if matches!(name, "build" | "out" | "target") {
        let full = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let mut in_src = false;
        let mut output = true;
        for a in full.ancestors().skip(1) {
            let build_file = BUILD_FILES.iter().any(|f| a.join(f).is_file());
            if build_file || a.join(".git").exists() {
                // `out` (IntelliJ) and `target` (Maven) are output in any project
                output = build_file || name != "build";
                if name == "build" && output && !in_src {
                    output = !holds_sources(&full);
                }
                break;
            }
            in_src |= a
                .file_name()
                .is_some_and(|n| SOURCE_ROOTS.iter().any(|r| n == *r));
        }
        return (output && !in_src).then_some("build output");
    }
    if name.starts_with('.') && !CI_DIRS.contains(&name) {
        Some("hidden")
    } else if name == "node_modules" {
        Some("dependencies")
    } else {
        None
    }
}

/// Whether `build`, where a build's output would be, is a directory of sources: it holds a
/// Groovy file itself, where Gradle makes only directories, or only Maven builds the project,
/// whose output is in `target`. And it is in a git repository whose `.gitignore` files leave no
/// `build` out, as nearly every one does that has output there. A repository without a
/// `.gitignore` says nothing about it.
fn holds_sources(build: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(build) else {
        return false;
    };
    let mut files = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()));
    let own_file = files.any(|e| is_walked_file(&e.path()));
    let mut told = false;
    for dir in build.ancestors().skip(1) {
        // a Gradle build further up can have this Maven project as a subproject
        if !own_file && GRADLE_FILES.iter().any(|f| dir.join(f).is_file()) {
            return false;
        }
        match ignores_build(&dir.join(".gitignore")) {
            Some(true) => return false,
            Some(false) => told = true,
            None => {}
        }
        if dir.join(".git").exists() {
            return told;
        }
    }
    false
}

/// Whether the `.gitignore` at `path` names some `build` directory, whichever that is: `build/`,
/// `/build`, `**/build/*`, `app/build`. One that can't be read may. `None` where there is none.
fn ignores_build(path: &Path) -> Option<bool> {
    use std::io::Read;
    const MOST: u64 = 1 << 20;
    if !path.is_file() {
        return path.symlink_metadata().is_ok().then_some(true);
    }
    let mut text = Vec::new();
    let read = std::fs::File::open(path).and_then(|f| f.take(MOST).read_to_end(&mut text));
    Some(
        read.is_err()
            || text.len() as u64 == MOST
            || String::from_utf8_lossy(&text).lines().any(|l| {
                let l = l.trim().trim_end_matches(['/', '*']);
                !l.starts_with(['#', '!']) && l.rsplit('/').next() == Some("build")
            }),
    )
}

/// Hidden directories a walk enters anyway: where projects keep their CI pipelines and
/// scripts (`.jenkins/ci.jenkins`, `.ci/jenkins/*.groovy`, `.github/scripts/*.groovy`), which
/// are the project's own code (#202). Every other hidden directory is a VCS's, a tool's or a
/// cache (`.git`, `.gradle`, `.idea`, `.m2`), so it stays skipped.
const CI_DIRS: &[&str] = &[
    ".ci",
    ".jenkins",
    ".github",
    ".gitlab",
    ".circleci",
    ".buildkite",
    ".pipelines",
    ".azure-pipelines",
];

/// Directories whose `build`, `out` and `target` packages are source, not output: `src`, a Jenkins shared
/// library's `vars`, and the language directory of a source set (`test/groovy`,
/// `integrationTest/groovy`, `src/main/groovy`), where Gradle never writes its output (#173).
const SOURCE_ROOTS: &[&str] = &["src", "vars", "groovy"];

/// Files that mark a project's root directory, whose `build/` is its output.
const BUILD_FILES: &[&str] = &[
    "build.gradle",
    "build.gradle.kts",
    "settings.gradle",
    "settings.gradle.kts",
    "pom.xml",
];

/// Those of `BUILD_FILES` that are Gradle's.
const GRADLE_FILES: &[&str] = BUILD_FILES.split_at(4).0;

/// The memory this thread holds, for the tests that bound it.
#[cfg(test)]
pub(crate) mod memory {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;

    thread_local! {
        static LIVE: Cell<isize> = const { Cell::new(0) };
    }

    struct Counting;

    #[global_allocator]
    static ALLOCATOR: Counting = Counting;

    fn add(bytes: usize, sign: isize) {
        // a thread that ends frees memory after its counter is gone
        let _ = LIVE.try_with(|l| l.set(l.get() + sign * bytes.cast_signed()));
    }

    // SAFETY: the system's allocator does all of it; the counter allocates nothing. `realloc`
    // is the default one, which calls these two.
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            add(layout.size(), 1);
            // SAFETY: as the caller promises
            unsafe { System.alloc(layout) }
        }

        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            add(layout.size(), -1);
            // SAFETY: as the caller promises
            unsafe { System.dealloc(ptr, layout) }
        }
    }

    /// In bytes. Less than zero where it freed more of what others allocated.
    pub fn live() -> isize {
        LIVE.get()
    }
}

/// For the tests that guard against quadratic (or worse) blow-ups: how cost grows with input
/// size, measured so that a loaded machine doesn't fail them. A fixed limit in seconds did:
/// on a shared box at load 15 the linear tests took 3 to 4 times longer, in parallel with the
/// rest of the suite.
#[cfg(test)]
pub(crate) mod scaling {
    use std::time::{Duration, Instant};

    /// The CPU time this thread has used, so other tests and processes don't count:
    /// `clock_gettime` on Linux and macOS, `GetThreadTimes` on Windows (which Wine answers
    /// from the host's per-thread counters). Wall time would count a loaded machine too.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn thread_cpu() -> Option<Duration> {
        use std::ffi::{c_int, c_long};
        #[repr(C)]
        struct Timespec(c_long, c_long);
        unsafe extern "C" {
            fn clock_gettime(clock: c_int, t: *mut Timespec) -> c_int;
        }
        // CLOCK_THREAD_CPUTIME_ID
        const CLOCK: c_int = if cfg!(target_os = "linux") { 3 } else { 16 };
        let mut t = Timespec(0, 0);
        // SAFETY: clock_gettime writes only the timespec it is given.
        (unsafe { clock_gettime(CLOCK, &mut t) } == 0)
            .then(|| Duration::new(t.0 as u64, t.1 as u32))
    }

    #[cfg(windows)]
    fn thread_cpu() -> Option<Duration> {
        unsafe extern "system" {
            fn GetCurrentThread() -> isize;
            fn GetThreadTimes(h: isize, c: *mut u64, e: *mut u64, k: *mut u64, u: *mut u64) -> i32;
        }
        // creation, exit, kernel and user time: FILETIMEs, two u32 halves read here as one
        // little-endian u64, in 100 ns units
        let mut t = [0u64; 4];
        let p = t.as_mut_ptr();
        // SAFETY: GetThreadTimes writes only the four FILETIMEs it is given, and
        // GetCurrentThread's pseudo-handle needs no closing.
        let ok = unsafe { GetThreadTimes(GetCurrentThread(), p, p.add(1), p.add(2), p.add(3)) };
        (ok != 0).then(|| Duration::from_nanos((t[2] + t[3]) * 100))
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    fn thread_cpu() -> Option<Duration> {
        None
    }

    /// How long `reps` calls of `f(n)` take: this thread's CPU time where available, else
    /// wall time, which counts whatever else the machine is doing too, so the fastest of
    /// three tries.
    pub fn cost(f: &impl Fn(usize), n: usize, reps: usize) -> Duration {
        let run = || (0..reps).for_each(|_| f(n));
        let (cpu, wall) = (thread_cpu(), Instant::now());
        run();
        match (cpu, thread_cpu()) {
            (Some(a), Some(b)) => b.saturating_sub(a),
            _ => (0..2)
                .map(|_| {
                    let t = Instant::now();
                    run();
                    t.elapsed()
                })
                .fold(wall.elapsed(), Duration::min),
        }
    }

    /// The least the smaller measurement may cost: several ticks of the coarsest clock used
    /// (Windows' thread CPU time counts in ticks of up to 15.6 ms), so a tick either way is
    /// noise, not a ratio.
    const MIN_COST: Duration = Duration::from_millis(100);

    /// Assert that `f` on `k` times the input costs at most `bound` times what it costs on
    /// the input: under 8x for 4x the input passes anything linear (or n log n) and fails
    /// anything quadratic (16x). The input starts at `n` and doubles until a run costs
    /// `MIN_COST`, so the comparison is between costs the clock measures well, however fast
    /// the machine, and the growing part of the cost outweighs the fixed one. A failure is
    /// measured again once, so a burst of noise in either run can't fail it.
    pub fn assert_scales(what: &str, f: impl Fn(usize), n: usize, k: usize, bound: u32) {
        assert_scales_up_to(what, f, n, usize::MAX, k, bound);
    }

    /// `assert_scales` for a workload with a hard limit: the input grows only while `k`
    /// times it stays within `max`; past that, each measurement repeats the call until the
    /// smaller one costs `MIN_COST`.
    pub fn assert_scales_up_to(
        what: &str,
        f: impl Fn(usize),
        n: usize,
        max: usize,
        k: usize,
        bound: u32,
    ) {
        scales_up_to(what, &f, n, max, k, bound, cost);
    }

    /// `assert_scales_up_to` with the measurement passed in, so the self-tests below can
    /// count work instead of timing it.
    fn scales_up_to<F: Fn(usize)>(
        what: &str,
        f: &F,
        mut n: usize,
        max: usize,
        k: usize,
        bound: u32,
        cost: impl Fn(&F, usize, usize) -> Duration,
    ) {
        assert!(n * k <= max, "{what}: {k} x {n} is over the limit {max}");
        while n * k * 2 <= max && cost(f, n, 1) < MIN_COST {
            n *= 2;
        }
        let mut reps = 1;
        while cost(f, n, reps) < MIN_COST {
            reps *= 2;
        }
        let mut seen = (Duration::ZERO, Duration::ZERO);
        for _ in 0..2 {
            let small = cost(f, n, reps);
            let big = cost(f, n * k, reps);
            if big <= small * bound {
                return;
            }
            seen = (small, big);
        }
        panic!(
            "{what}: {k}x the input ({n} to {}, {reps} runs each) took {:?} against {:?}, over {bound}x",
            n * k,
            seen.1,
            seen.0
        );
    }

    /// The harness on work that is counted, not timed: `work(n)` nanoseconds for each call. It
    /// takes the first measurement under the bound, so a single noisy one let real 16x work
    /// pass, on macOS CI and on a busy Linux machine.
    fn judge(work: fn(u64) -> u64, max: usize) {
        let cost = |_: &fn(usize), n: usize, reps: usize| {
            Duration::from_nanos(work(n as u64) * reps as u64)
        };
        let f: fn(usize) = |_| {};
        scales_up_to("counted work", &f, 1, max, 4, 8, cost);
    }

    #[test]
    fn linear_work_passes() {
        judge(|n| n * 1_000, usize::MAX);
        judge(|n| n * 1_000, 8);
    }

    #[test]
    #[should_panic(expected = "over 8x")]
    fn quadratic_work_fails() {
        // from a size far below `MIN_COST`
        judge(|n| n * n * 100, usize::MAX);
    }

    #[test]
    #[should_panic(expected = "over 8x")]
    fn quadratic_work_at_a_hard_limit_fails() {
        // can't grow: the repeated calls still show 16x
        judge(|n| n * n * 100, 32);
    }
}

#[cfg(test)]
mod tests {
    /// `kind::is` says what searching the kind's name would.
    #[test]
    fn kinds_by_name() {
        use super::kind::{COMMENT, MODIFIER, STRING, is};
        let src = "/** d */\n@A private x = \"a${b}\" + 'c' // e\n/* f */ def ) }";
        let tree = super::parse(src);
        let mut seen = 0;
        super::preorder(tree.root_node(), |n| {
            let k = n.kind();
            let string = k.contains("string");
            let comment = k.contains("comment") || k.contains("doc");
            let modifier = k.contains("annotation") || k.contains("modifier");
            assert_eq!(is(n, STRING), string, "{k}");
            assert_eq!(is(n, COMMENT), comment, "{k}");
            assert_eq!(is(n, MODIFIER), modifier, "{k}");
            assert_eq!(is(n, STRING | COMMENT), string || comment, "{k}");
            seen |= u8::from(string) | u8::from(comment) << 1 | u8::from(modifier) << 2;
            seen |= u8::from(n.is_error()) << 3;
            true
        });
        assert_eq!(seen, 15, "a kind of each, and an error");
    }

    /// `Node::parent` of an empty node looks through all levels by recursion.
    #[test]
    fn a_missing_node_far_down_has_a_parent() {
        for (unit, parent) in [
            ("!", "unary_expression"),
            ("if (a) ", "expression_statement"),
        ] {
            let src = format!("x = 1\n{}", unit.repeat(30_000));
            let kinds = std::thread::Builder::new()
                .stack_size(2 << 20)
                .spawn(move || {
                    let tree = super::parse(&src);
                    let (n, parent) = super::first_error(&tree).unwrap();
                    (n.is_missing(), parent.unwrap().kind().to_string())
                });
            let kinds = kinds.unwrap().join().unwrap();
            assert_eq!(kinds, (true, parent.to_string()), "{unit}");
        }
    }

    /// The scanner's lookaheads past a `{…}` or `(…)` stop after a fixed number of steps, so
    /// lines that each start one and never close it (or hide its close in a slashy string,
    /// which the lookahead doesn't know) parse in linear time, not quadratic.
    #[test]
    fn scanner_lookahead_is_linear() {
        for line in [
            "pipeline {\n",
            "pipeline { x = /{/ }\n",
            "p.accept f(",
            "p.accept f(/'/)\n",
            "foo (/'/)\n",
            "def x = new int @A(",
            // a parenthesized command's lookahead past `=` for a lambda's `->`, and its
            // gap before an operator (#261)
            "(a b = (",
            "(a b \\\n",
            "x = (a b // c\n",
            // the look for a type parameter's `extends` after a line's `<` (#345)
            "x = 1\n<T, U\n",
            // each unclosed `/*` scanned to the end of the input (#278)
            "x /*\n",
            "(a /*",
            "f(/*",
            // each operand read the rest of the line for an `else` after it (#312)
            "if (x) o.f a - ",
            // each `#` counted its column from the start of the line, or, after a lone
            // carriage return, from the start of the file
            "a#",
            "a # ",
            "\r#include a",
            "\rin#include a",
            // each `/` looked for the end of a slashy string past every escaped one
            "\\/",
            // a declaration's names, and the first value to the end of its line
            "Foo a, b, ",
            "Foo a, b = ",
            "x { Foo a, b = (",
        ] {
            let run = |n: usize| {
                std::hint::black_box(super::parse(&line.repeat(n)));
            };
            crate::scaling::assert_scales_up_to(&format!("{line:?}"), run, 2_000, 256_000, 4, 8);
        }
        // each `@` looked past all that follow for an array dimension
        let run = |n: usize| {
            std::hint::black_box(super::parse(&format!("f({}", "@".repeat(n))));
        };
        crate::scaling::assert_scales_up_to("f(@", run, 2_000, 256_000, 4, 8);
    }

    /// The scanner looks past a closure, an argument list or an index for what follows it, up
    /// to 4,000 steps. Nested ones make it look again at each level, so a level takes from
    /// those steps: within them the time doesn't grow with the square of the depth either.
    #[test]
    fn scanner_lookahead_is_linear_in_the_nesting() {
        for open in ["a{", "${", "a.b f(", "(a?[", "Foo a, b = {"] {
            let run = |n: usize| {
                std::hint::black_box(super::parse(&open.repeat(n)));
            };
            crate::scaling::assert_scales_up_to(&format!("{open:?}"), run, 200, 800, 4, 8);
        }
    }

    /// What follows a command's argument on its line, spaces or a comment, doesn't change how
    /// the call goes on on the next line (#312); nor does `else` read as an argument.
    #[test]
    fn a_command_argument_reads_the_same_with_text_after_it_on_its_line() {
        for (first, next) in [
            ("x.url isSnapshot", "    ? 'a'\n    : 'b'\n"),
            ("x.url y", "    .z()\n"),
            ("x.url y", "z()\n"),
            ("if (c) x.y else", "    z()\n"),
        ] {
            let shape = |after: &str| {
                let tree = super::parse(&format!("{first}{after}\n{next}"));
                assert!(!tree.root_node().has_error(), "{first}{after}");
                tree.root_node().to_sexp().replace(" (line_comment)", "")
            };
            for after in [" ", "\t ", " // c", "// c"] {
                assert_eq!(shape(after), shape(""), "{first}{after:?}");
            }
        }
    }

    /// Where a line reads as one statement or as two side by side, the grammar scores the
    /// two lower. Without that the shape of the tree decided, and a comment on the line before
    /// changed it.
    #[test]
    fn a_comment_does_not_change_how_the_next_line_reads() {
        for next in [
            "void f() { }\n",
            "String f()\n{\n  1\n}\n",
            "byte[] f(x) { }\n",
            "proguardFiles getDefaultProguardFile('x'), 'y'\n",
            "version gitVersion()\n",
            "label name(X)\n",
            "interface A {\n  int a() // c\n  @N String f()\n}\n",
            "p++ // c\nMap<S, O> r = [a: 1]\n",
        ] {
            let shape = |comment: &str| {
                let src = format!("a(){comment}\n{next}").replace(" // c", comment);
                let tree = super::parse(&src);
                assert!(!tree.root_node().has_error(), "{src}");
                tree.root_node().to_sexp().replace(" (line_comment)", "")
            };
            assert_eq!(shape(" // c"), shape(""), "{next}");
        }
    }

    /// Names after a type are a closure's parameters where a `->` follows them, wherever it is.
    #[test]
    fn names_before_an_arrow_are_parameters() {
        for names in [
            "Foo a, b",
            "int a, b",
            "Foo a, b\n ",
            "Foo a, b /* c */\n /* c */ ",
            "Foo a,\n b // c\n",
            "Foo a, b = 2",
            "Foo a, b = 2\n ",
            "Foo a, b = 2,\n c",
            "Foo a, b = [\n 1], c",
            "Foo a, b = { x -> 1 }, c",
            "Foo a, b = 1 +\n 2",
        ] {
            let src = format!("x {{ {names} -> a }}\n");
            let tree = super::parse(&src);
            assert!(!tree.root_node().has_error(), "{src}");
            let shape = tree.root_node().to_sexp();
            assert!(shape.contains("(closure_parameters"), "{src}{shape}");
        }
    }

    /// The statements of a file: the kind of each, and of what an expression statement holds.
    fn statement_kinds(src: &str) -> String {
        let tree = super::parse(src);
        assert!(!tree.root_node().has_error(), "{src}");
        let mut c = tree.root_node().walk();
        let kinds = tree
            .root_node()
            .named_children(&mut c)
            .filter(|n| !n.kind().ends_with("comment"))
            .map(|n| match n.kind() {
                "expression_statement" => n.named_child(0).unwrap().kind(),
                kind => kind,
            });
        kinds.collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn a_command_call_in_an_argument_list_takes_an_operator() {
        for src in [
            "foo(a b + c)",
            "x.foo(a b * c, d)",
            "over(orderby n in desc, m)",
        ] {
            let tree = super::parse(src);
            let shape = tree.root_node().to_sexp();
            assert!(!tree.root_node().has_error(), "{shape}");
            assert!(shape.contains("(argument_list (command_chain"), "{shape}");
        }
    }

    /// #345: a command call whose first argument starts with a name is one statement. It read
    /// as two, or with a closure after it as the declaration of a method. Each compared with
    /// Groovy 2.4, 3, 4 and 5.
    #[test]
    fn a_command_call_of_names_is_one_statement() {
        for src in [
            "println x",
            "delete fileTree(dir) { include y }",
            "task clean() { x }",
            "a.foo b.c",
            "a?.foo b",
            "this.Foo bar",
            "Foo.bar baz(x)",
            "_Foo bar",
            "foo a + b",
            "foo a as B",
            "foo a in b",
            "foo a[0]",
            "foo a { b }.c()",
            "foo a(b), c",
            "foo a, b",
            "foo a, b = 1",
            "Foo.bar a, b",
            "_Foo a, b",
            "this.Foo a, b",
            "Foo a, 1",
            "Foo a, b.c",
            "Foo a, b + 1",
            "Foo a, b\n  .c()",
        ] {
            assert_eq!(statement_kinds(src), "command_chain", "{src}");
        }
        // the type of a declaration is a primitive or starts with a capital letter
        for src in [
            "Foo a",
            "java.util.List a",
            "int a",
            "Foo a // c",
            "Foo a, b",
            "int a, b, c",
            "double a,\n  b // c",
            "java.util.List a, b",
            "Foo a, b = 1",
            "int a, b = f(1, 2), c",
            "int a, b = { c -> c }",
            "Foo a /* c */, /* c */ b // c",
            "Foo a, // c\n  b /* c */",
        ] {
            assert_eq!(statement_kinds(src), "local_variable_declaration", "{src}");
        }
        for (src, kinds) in [
            // methods, a value, a call of another line
            ("Foo bar(dir) { x }", "method_declaration"),
            ("void bar(dir) { x }", "method_declaration"),
            ("int bar(dir) { x }", "method_declaration"),
            ("def bar(dir) { x }", "method_declaration"),
            ("foo a = 1", "local_variable_declaration"),
            ("foo\nbar(x) { y }", "identifier method_invocation"),
            ("foo\nbar", "identifier identifier"),
            ("foo; bar", "identifier identifier"),
            ("a.b c\n-1", "command_chain unary_expression"),
            ("a.b c\n++i", "command_chain unary_update_expression"),
            // `foo(a).b(c)`, which still reads as a statement for each name
            ("foo a b c", "identifier identifier identifier identifier"),
        ] {
            assert_eq!(statement_kinds(src), kinds, "{src}");
        }
        let kinds = |src: &str| super::parse(src).root_node().to_sexp();
        assert!(!kinds("x { foo a -> b }").contains("command_chain (identifier) argument: (id"));
        assert!(kinds("x { Foo a, Bar b -> c }").contains("closure_parameters"));
    }

    /// #345: `f { }.g()` calls `g` on what `f` returns, not on the closure.
    #[test]
    fn what_follows_a_closure_is_done_to_the_calls_result() {
        for (src, kind) in [
            ("f { x }.g()", "method_invocation"),
            ("f { x }\n    .g()", "method_invocation"),
            ("f { x }.y", "field_access"),
            ("f { x } == 1", "binary_expression"),
            ("f { x }[0]", "subscript_expression"),
            ("f { x }", "command_chain"),
            ("f { x }, y", "command_chain"),
            ("f { x }\n[1]", "command_chain list_literal"),
        ] {
            assert_eq!(statement_kinds(src), kind, "{src}");
        }
    }

    /// #399: a line that starts with a sign is a statement, but not in parentheses or brackets
    /// or after an operator.
    #[test]
    fn a_line_that_starts_with_a_sign_is_a_statement() {
        for (src, kinds) in [
            ("a || b\n-5 || 0", "binary_expression binary_expression"),
            ("a = b\n+ 'c'", "assignment_expression unary_expression"),
            ("foo a\n- b", "command_chain unary_expression"),
            ("a\n++b", "identifier unary_update_expression"),
            ("a\n\n// c\n--b", "identifier unary_update_expression"),
            ("a = (b\n- c)", "assignment_expression"),
            ("a = [b\n- c, d\n+ e]", "assignment_expression"),
            ("f(a\n- b)", "method_invocation"),
            ("a = b +\n-c", "assignment_expression"),
            ("a \\\n- b", "binary_expression"),
            ("a\n-= b", "assignment_expression"),
        ] {
            assert_eq!(statement_kinds(src), kinds, "{src}");
        }
        let parses = |src: &str| !super::parse(src).root_node().has_error();
        assert!(parses("f { a, b\n-> c }"));
        // Groovy rejects this one in every version
        assert!(parses("class A { def a = 1 }"));
        assert!(!parses("class A {\n  def a = 1\n  - 2\n}"));
        assert!(parses("class A {\n  def a = (1\n  - 2)\n}"));
    }

    /// #345: a block comment between two statements reads as spaces would.
    #[test]
    fn a_block_comment_before_a_statement_ends_the_one_before_it() {
        for (comment, kinds) in [
            ("a()\n/* c */ foo (x)", 2),
            ("a()\n/* c */ (x)", 2),
            ("a()\n/** c */ foo (x)", 2),
            ("a()\n/* c\n */ [x]", 2),
            ("a = b\n/* c */ foo", 2),
            ("a()\n/* c */ .foo (x)", 1),
            ("a()\n/* c */ as Foo", 1),
            ("a(b)\n/* c */ + c", 2),
            ("a(b)\n/* c */ * c", 1),
        ] {
            let from = comment.find("/*").unwrap();
            let to = comment.find("*/").unwrap() + 2;
            let blank: String = comment[from..to]
                .chars()
                .map(|c| if c == '\n' { c } else { ' ' })
                .collect();
            let blank = format!("{}{blank}{}", &comment[..from], &comment[to..]);
            let read = statement_kinds(comment);
            assert_eq!(read, statement_kinds(&blank), "{comment}");
            assert_eq!(read.split(' ').count(), kinds, "{comment}");
        }
    }

    /// A `;` after a whole statement changes nothing: each of these lines could also have
    /// been read together with the next one, or its `{ }` as a closure.
    #[test]
    fn a_statement_reads_the_same_with_a_semicolon_after_it() {
        for (first, next) in [
            ("if (a) return", "[1].each { b }"),
            ("def x = (a)", "[k: x]"),
            ("def x = (a)", "!x"),
            ("p++", "Map<A, B> f(x) { x }"),
            ("p++", "Map<A, B> r = [:]"),
            ("if (k) {\n  F<A> f = a -> a.b()", "  b(f)\n}"),
            ("def k() {\n  println x", "  (a)\n}"),
            ("k {\n  delete tree(d) { f ->\n    a()", "    b()\n  }\n}"),
        ] {
            let shape = |end: &str| {
                let src = format!("{first}{end}\n{next}\n");
                let tree = super::parse(&src);
                assert!(!tree.root_node().has_error(), "{src}");
                tree.root_node().to_sexp()
            };
            assert_eq!(shape(""), shape(";"), "{first} | {next}");
        }
    }

    #[test]
    fn a_file_past_the_step_limit_does_not_parse() {
        // each cast or lambda redoes the ones around it (#312)
        for link in ["(int) ", "(a) -> "] {
            assert!(
                !super::parse(&format!("x = {}1\n", link.repeat(500)))
                    .root_node()
                    .has_error()
            );
            // starts with a character of several bytes, which the ERROR covers whole
            let src = format!("\u{e9} = {}1\n", link.repeat(8_000));
            let tree = super::parse(&src);
            assert!(tree.root_node().has_error(), "{link}");
            let (errors, total) = crate::syntax::check(std::path::Path::new(""), &src);
            assert_eq!(total, 1, "{link}");
            assert_eq!(errors[0].message, crate::syntax::GAVE_UP);
            let (dir, name) = (std::env::temp_dir(), std::process::id());
            // a walk still takes it: the shebang isn't where the error is
            for name in [
                format!("Jenkinsfile_{name}"),
                format!(".{name}-Jenkinsfile"),
            ] {
                let path = dir.join(name);
                std::fs::write(&path, format!("#!/usr/bin/env groovy\n{src}")).unwrap();
                let walked = crate::is_walked_file(&path);
                std::fs::remove_file(&path).unwrap();
                assert!(walked, "{}", path.display());
            }
            assert!(crate::lint::lint(&src).is_err(), "{link}");
        }
        // and the parser starts afresh on the next file
        assert!(!super::parse("x = 1\n").root_node().has_error());
    }

    #[test]
    fn a_file_of_endless_errors_does_not_parse() {
        // (#411) Two that run into the limit on lists, and two into the one on what errors
        // leave open, with few lists by then. If those fail after an update of tree-sitter,
        // look at the sizes in work.rs.
        for (signs, by_lists) in [("}-", true), (",+", true), ("{!}", false), ("%$<", false)] {
            let src = signs.repeat(65_536 / signs.len());
            let (errors, total) = crate::syntax::check(std::path::Path::new(""), &src);
            assert_eq!((total, errors[0].line), (1, 1), "{signs}");
            assert_eq!(errors[0].message, crate::syntax::GAVE_UP, "{signs}");
            assert!(crate::lint::lint(&src).is_err(), "{signs}");
            let limits = super::Limits::of(&src);
            let (lists, open) = work(&src);
            assert_eq!(lists > limits.lists, by_lists, "{signs}");
            assert_eq!(open > limits.open, !by_lists, "{signs}");
            // it stopped soon after the limit
            assert!(lists < 2 * limits.lists, "{signs}");
            assert!(open < 2 * limits.open, "{signs}");
        }
    }

    #[test]
    fn the_shortest_file_past_a_limit_is_known_for_one() {
        // the two that make the most lists for their length
        for signs in [";-}", "};!"] {
            let of = |bytes: usize| {
                let src = signs.repeat(bytes / signs.len());
                let limits = super::Limits::of(&src);
                let whole = super::PARSER
                    .with_borrow_mut(|p| super::parse_within(p, &src, &limits).is_some());
                (whole, super::gave_up(&src, &super::parse(&src)))
            };
            assert_eq!(of(500), (true, false), "{signs}");
            assert_eq!(of(1_000), (false, true), "{signs}");
        }
    }

    /// The lists and what errors leave open, of one parse of `src`.
    fn work(src: &str) -> (usize, usize) {
        super::PARSER.with_borrow_mut(|p| super::parse_within(p, src, &super::Limits::of(src)));
        (crate::work::lists(), crate::work::open())
    }

    #[test]
    fn a_file_with_many_errors_keeps_their_positions() {
        let method = "  def f(int a) {\n    if (a) { return [a: 1, b: \"${a}\"] }\n    g(a)\n  }\n";
        // one error in a long file, and one in each of 2,000 methods
        let methods = method.repeat(2_000);
        let one = format!("class A {{\n{methods}  def x = = 1\n{methods}}}\n");
        let each = format!("class A {{\n{}}}\n", methods.replace("g(a)", "g(a"));
        for (src, line) in [(one, 8_002), (each, 4)] {
            let (errors, _) = crate::syntax::check(std::path::Path::new(""), &src);
            assert!(errors[0].line.abs_diff(line) <= 1, "{}", errors[0].line);
            let limits = super::Limits::of(&src);
            let (lists, open) = work(&src);
            assert!(lists * 10 < limits.lists, "{lists}");
            assert!(open * 5 < limits.open, "{open}");
        }
        // code without an error leaves nothing open
        assert_eq!(work(&method.repeat(100)).1, 0);
    }

    #[test]
    fn work_is_the_same_whatever_was_parsed_before() {
        let src = "{!}".repeat(500);
        let first = std::thread::scope(|s| s.spawn(|| work(&src).1).join().unwrap());
        assert!(first > 0);
        for before in ["foo { a(1) }\n", "}-", "(", "{!}"] {
            work(&before.repeat(1_000));
            assert_eq!(work(&src).1, first, "{before}");
        }
    }

    #[test]
    fn locator_finds_what_a_lookup_from_the_root_finds() {
        let src =
            "class A {\n  def f(x) { return [a: \"${x ? 1 : 'b\\n'}\", b: { y -> y }] }\n}\n// c\n";
        let tree = super::parse(src);
        let root = tree.root_node();
        let mut l = super::Locator::new(root);
        for i in 0..src.len() {
            let mut up = root.descendant_for_byte_range(i, i + 1);
            for n in l.at(i) {
                assert_eq!(Some(n), up, "at {i}");
                up = n.parent();
            }
            assert_eq!(up, None, "at {i}");
        }
    }

    #[test]
    fn paren_command_assignment_before_a_comment_ending_the_input_parses() {
        // no final line break after the comment (#261): Groovy 3 and 4 call `a(b = c)`
        for src in [
            "x = (a b = c) // c",
            "x = (a b = c)\n// tail",
            "x = (a b /* c */ - d) // c",
        ] {
            let tree = super::parse(src);
            assert!(
                !tree.root_node().has_error(),
                "{src:?}: {}",
                tree.root_node().to_sexp()
            );
        }
    }

    #[test]
    fn closure_parameter_default_call_with_arguments() {
        // the default is a call, not a lambda passed to `f` (#287), as Groovy 2.4, 3 and 4
        // read it
        for src in [
            "def c = { y = f(1, 2) -> y }",
            "def c = { x, y = helper(1, 2) -> x }",
            "def c = { y = f(a) -> y }",
            "def c = { Integer y = o.f(1, 'b') -> y }",
        ] {
            let tree = super::parse(src);
            let mut defaults = 0;
            let mut lambdas = 0;
            super::preorder(tree.root_node(), |n| {
                match n.kind() {
                    "closure_parameter" if n.child_by_field_name("default").is_some() => {
                        defaults += 1
                    }
                    "lambda_expression" => lambdas += 1,
                    _ => {}
                }
                true
            });
            assert!(
                defaults == 1 && lambdas == 0 && !tree.root_node().has_error(),
                "{src:?}: {}",
                tree.root_node().to_sexp()
            );
        }
    }

    #[test]
    fn closure_parameters_after_a_generic_first_parameter() {
        // not a declaration `Map<..> m, int` and a lambda `n -> ...` (#283), as Groovy
        // 2.4, 3 and 4 read them
        for (src, count) in [
            (
                "def a = { Map<String, List<Integer>> m, int n -> (String) m }",
                2,
            ),
            ("def a = { Map<String, Integer> m, int n -> m }", 2),
            ("def a = { String[] m, int n -> m }", 2),
            ("def a = { String m = 'x', int n -> m }", 2),
            ("def a = { final Map<K, V> m, a, def n -> m }", 3),
            ("def a = { Map<K, V> m,\n    int n ->\n    m\n}", 2),
        ] {
            let tree = super::parse(src);
            let mut params = Vec::new();
            let mut lambdas = 0;
            super::preorder(tree.root_node(), |n| {
                match n.kind() {
                    "closure_parameter" => params.push(super::text(n, src).to_string()),
                    "lambda_expression" => lambdas += 1,
                    _ => {}
                }
                true
            });
            assert!(
                params.len() == count && lambdas == 0 && !tree.root_node().has_error(),
                "{src:?}: {}",
                tree.root_node().to_sexp()
            );
        }
    }

    #[test]
    fn anonymous_class_body_of_many_fields_stays_a_class_body() {
        // each field weighed +1 for the closure reading, against -1000 (#283)
        let fields = "    int f = 1\n".repeat(2_000);
        let src = format!("def x = new Object() {{\n{fields}    void m() {{ f }}\n}}\n");
        let tree = super::parse(&src);
        let mut bodies = 0;
        super::preorder(tree.root_node(), |n| {
            bodies += usize::from(n.kind() == "class_body");
            true
        });
        assert!(bodies == 1 && !tree.root_node().has_error());
    }

    #[test]
    fn nul_byte_in_a_string_parses() {
        // in every string kind, and in a comment, which already parsed
        let src =
            "def k = 'a' + '\0' + 'b'\ndef j = \"x\0y${k}\"\ndef t = '''\0'''\n// c\0\nprintln k\n";
        let tree = super::parse(src);
        assert!(
            !tree.root_node().has_error(),
            "{}",
            tree.root_node().to_sexp()
        );
        let mut strings = Vec::new();
        super::preorder(tree.root_node(), |n| {
            if n.kind() == "string_literal" {
                strings.push(super::text(n, src).to_string());
            }
            true
        });
        assert_eq!(strings, ["'a'", "'\0'", "'b'", "\"x\0y${k}\"", "'''\0'''"]);
    }

    /// Every node kind and field name matched as a string in format.rs and lint.rs. A grammar
    /// update that renames one would otherwise silently turn a lint rule into a no-op.
    #[test]
    fn grammar_has_every_kind_and_field_we_match() {
        let lang: tree_sitter::Language = super::GROOVY.into();
        let named = [
            "source_file",
            "identifier",
            "block",
            "class_body",
            "enum_body",
            "closure",
            "method_invocation",
            "command_chain",
            "string_fragment",
            "switch_block",
            "switch_case",
            "labeled_statement",
            "import_declaration",
            "if_statement",
            "while_statement",
            "for_statement",
            "for_in_statement",
            "try_statement",
            "catch_clause",
            "finally_clause",
            "map_literal",
            "map_entry",
            "binary_expression",
            "assignment_expression",
            "parenthesized_expression",
            "string_literal",
            "number_literal",
            "boolean_literal",
            "null_literal",
            "line_comment",
            "block_comment",
            "groovydoc_comment",
            "annotation",
            "gstring_brace_interpolation",
            "gstring_dollar_interpolation",
            // lint/jenkins.rs, lint/gradle.rs, lint/spock.rs
            "pipeline_statement",
            "expression_statement",
            "closure_parameters",
            "named_argument",
            "local_variable_declaration",
            "for_in_statement",
            "do_while_statement",
            "switch_expression",
            "assignment_expression",
            "package_declaration",
            "class_declaration",
            "superclass",
            "method_declaration",
            "quoted_identifier",
            // spacing.rs
            "expression_statement",
            "named_argument",
            "argument_list",
            "formal_parameters",
            "formal_parameter",
            "closure_parameters",
            "type_arguments",
            "type_parameters",
            "array_type",
            "dimension",
            "dimension_expression",
            "method_reference_expression",
            "unary_expression",
            "update_expression",
            "unary_update_expression",
            "spread_arguments",
            "ternary_expression",
            "elvis_expression",
            "cast_expression",
            "parenthesized_type_cast",
            "object_creation_expression",
            "lambda_expression",
            "variable_declarator",
            "local_variable_declaration",
            "field_declaration",
            "multi_assignment_declaration",
            "multi_assignment_expression",
            "switch_default",
            "switch_arrow_case",
            "switch_expression",
            "quoted_identifier",
            "power_expression",
            "membership_expression",
            "instanceof_expression",
            "spaceship_expression",
            "regex_find_expression",
            "regex_match_expression",
            "identity_expression",
            "logical_implication_expression",
            "return_statement",
            "list_literal",
            "do_while_statement",
            "synchronized_statement",
            // lint/basic.rs, lint/imports.rs, lint/unused.rs
            "switch_default",
            "static_initializer",
            "instance_initializer",
            "cast_expression",
            "ternary_expression",
            "elvis_expression",
            "assert_statement",
            "throw_statement",
            "return_statement",
            "break_statement",
            "continue_statement",
            "unary_expression",
            "field_access",
            "subscript_expression",
            "field_declaration",
            "variable_declarator",
            "formal_parameters",
            "formal_parameter",
            "object_creation_expression",
            "list_literal",
            "constructor_declaration",
            "lambda_expression",
            "spread_arguments",
            "spread_map_entry",
            "interface_declaration",
            "enum_declaration",
            "trait_declaration",
            "record_declaration",
            "annotation_type_declaration",
        ];
        for k in named {
            assert_ne!(lang.id_for_node_kind(k, true), 0, "missing node kind {k}");
        }
        for k in [
            ";",
            "=",
            "==",
            "{",
            "}",
            "(",
            ")",
            "[",
            "]",
            ",",
            ":",
            "?",
            "->",
            "::",
            "<",
            ">",
            "|",
            "||",
            "else",
            "catch",
            "finally",
            "while",
            "if",
            "for",
            "switch",
            "synchronized",
            "<<",
            "&&",
            "!=",
            "%",
            "private",
            "static",
        ] {
            assert_ne!(lang.id_for_node_kind(k, false), 0, "missing token {k}");
        }
        let fields = [
            "name",
            "alias",
            "body",
            "parameter",
            "condition",
            "consequence",
            "alternative",
            "key",
            "value",
            "operator",
            "left",
            "right",
            "label",
            "receiver",
            "argument",
            "function",
            "arguments",
            "closure",
            "statement",
            "base",
            "type",
            "return_type",
            "parameters",
            "object",
            "field",
            "operand",
            "element",
        ];
        for f in fields {
            assert!(lang.field_id_for_name(f).is_some(), "missing field {f}");
        }
    }
}
