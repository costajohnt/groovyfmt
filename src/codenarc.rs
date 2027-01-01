//! `--import-codenarc`: reads CodeNarc configurations (ruleset XML, the Groovy ruleset DSL,
//! `codenarc.properties`) and npm-groovy-lint's `.groovylintrc.json`, and works out the
//! `[lint]` table that reproduces them, with a report of what groovyfmt can't carry over.
//!
//! Nothing is executed and nothing is fetched. The DSL is code, so it is read with
//! groovyfmt's own parser and only its declarative forms are understood; anything else is
//! reported, not guessed at. The XML reader knows only CodeNarc's ruleset schema and rejects
//! DTDs, entities other than XML's own, and anything it doesn't know. The rulesets CodeNarc
//! bundles and npm-groovy-lint's presets come from `codenarc_data.rs`, generated from their
//! sources by `scripts/codenarc-data.py`.

use crate::codenarc_data::{
    CODENARC_VERSION, NPM_GROOVY_LINT_VERSION, PRESET_PROPERTIES, PRESETS, RULES, RULESETS,
};
use crate::format::MapColon;
use crate::lint::pattern::Pattern;
use crate::lint::{OTHER_NAMES, Severity, options};
use crate::{display_path, printable, text};
use std::collections::{BTreeMap, BTreeSet};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use tree_sitter::Node;

/// Larger inputs are refused: real configurations are a few kilobytes.
pub const MAX_BYTES: u64 = 1 << 20;
/// Nesting deeper than this is refused (CodeNarc's schema nests four levels).
const MAX_XML_DEPTH: usize = 8;
/// How deep rulesets may reference other ruleset files.
const MAX_REFS: usize = 8;
/// For a whole import: ruleset references followed, distinct files read and bytes read.
/// Each file is read and interpreted once (`Import::cache`), and every rule list holds each
/// rule at most once per state and severity. A reference copies the rules it names, which counts
/// as so many bytes more.
const MAX_REF_COUNT: usize = 10_000;
/// The longest path a reference may have, in bytes. No system opens a longer one.
const MAX_PATH: usize = 4_096;
const MAX_FILES: usize = 256;
const MAX_TOTAL_BYTES: u64 = 16 << 20;
const NAMESPACE: &str = "http://codenarc.org/ruleset/1.0";

/// The file names npm-groovy-lint finds a configuration by, in its order: the first one in a
/// directory counts, and a `package.json` only with a `groovylintConfig`.
pub const NPM_NAMES: [&str; 7] = [
    ".groovylintrc.json",
    ".groovylintrc.js",
    ".groovylintrc.cjs",
    ".groovylintrc.yml",
    ".groovylintrc.yaml",
    ".groovylintrc",
    PACKAGE,
];
const PACKAGE: &str = "package.json";
const PACKAGE_KEY: &str = "groovylintConfig";

/// Why a configuration for npm-groovy-lint at `path` isn't read, for one of its forms that
/// groovyfmt doesn't read.
pub fn unread(path: &Path) -> Option<&'static str> {
    if ["js", "cjs", "mjs"].iter().any(|e| has_ext(path, e)) {
        Some("as groovyfmt doesn't run JavaScript")
    } else if path.file_name().is_some_and(|n| n == ".groovylintrc") {
        Some("as npm-groovy-lint 19 can't either: its name has to end in .json, .yml or .yaml")
    } else {
        None
    }
}

/// Whether `path`, not one of groovyfmt's own names, is a configuration for npm-groovy-lint.
pub fn for_npm(path: &Path) -> bool {
    has_ext(path, "json") || is_yaml(path) || unread(path).is_some()
}

fn is_yaml(path: &Path) -> bool {
    ["yml", "yaml"].iter().any(|e| has_ext(path, e))
}

/// The configuration npm-groovy-lint would use in `dir`, if there is one.
pub fn npm_file(dir: &Path) -> Option<PathBuf> {
    NPM_NAMES.iter().map(|n| dir.join(n)).find(|p| {
        // one that can't be read or parsed is passed over, as npm-groovy-lint does
        p.is_file()
            && (!p.ends_with(PACKAGE)
                || read(p).is_ok_and(|s| {
                    s.contains(PACKAGE_KEY)
                        && crate::json::parse(&strip_json_comments(&s))
                            .is_ok_and(|v| !v.get(PACKAGE_KEY).is_null())
                }))
    })
}

/// The CodeNarc formatting rules groovyfmt's formatter covers, and how. Only rules whose
/// violations formatting removes are here (checked against the formatter, not assumed from
/// the names); the others count as rules groovyfmt has no equivalent for.
const FORMATTER: &[(&str, &str)] = &[
    (
        "ConsecutiveBlankLines",
        "runs of blank lines always collapse to one",
    ),
    (
        "FileEndsWithoutNewline",
        "files always end with one newline",
    ),
    (
        "Indentation",
        "every line is re-indented (indent, continuation_indent, use_tabs)",
    ),
    (
        "TrailingWhitespace",
        "trailing whitespace is always removed",
    ),
    ("SpaceAfterCatch", SPACING),
    ("SpaceAfterClosingBrace", SPACING),
    ("SpaceAfterComma", SPACING),
    ("SpaceAfterFor", SPACING),
    ("SpaceAfterIf", SPACING),
    ("SpaceAfterMethodCallName", SPACING),
    ("SpaceAfterMethodDeclarationName", SPACING),
    ("SpaceAfterNotOperator", SPACING),
    ("SpaceAfterOpeningBrace", SPACING),
    ("SpaceAfterSemicolon", SPACING),
    ("SpaceAfterSwitch", SPACING),
    ("SpaceAfterWhile", SPACING),
    ("SpaceAroundClosureArrow", SPACING),
    (MAP_COLON, SPACING),
    ("SpaceAroundOperator", SPACING),
    ("SpaceBeforeClosingBrace", SPACING),
    ("SpaceBeforeOpeningBrace", SPACING),
    ("SpaceInsideParentheses", SPACING),
];
/// CodeNarc's rule that needs more than the code to run.
const COVERAGE: &str = "CrapMetric";
const SPACING: &str = "normalize_spacing = true";
/// The rule on the spaces around a map entry's colon, whose options say which it wants.
const MAP_COLON: &str = "SpaceAroundMapEntryColon";
/// The options that do, for before and after the colon. Both are `\S` out of the box, `key:value`.
const COLON_SIDES: [&str; 2] = ["characterBeforeColonRegex", "characterAfterColonRegex"];

/// The rules on spaces that bear on nearly every line. `normalize_spacing` is one style and has
/// no parts, so it is set for a source that has all of these on. For one with only some, it
/// would change spaces nobody asked it to, and it is left to the reader as a comment.
const MAIN_SPACING: [&str; 5] = [
    "SpaceAfterComma",
    "SpaceAfterOpeningBrace",
    "SpaceAroundOperator",
    "SpaceBeforeClosingBrace",
    "SpaceBeforeOpeningBrace",
];

/// A rule as CodeNarc would hold it after reading the configuration: CodeNarc runs each
/// instance, so a rule is on when any instance of it is.
#[derive(Clone)]
struct Inst {
    name: String,
    on: bool,
    /// The severity its `priority` or npm-groovy-lint severity gives it, if the source sets one.
    severity: Option<Severity>,
    /// The other properties the source sets, for a rule groovyfmt has.
    props: BTreeMap<String, Val>,
    /// Where it came from or was last switched, for `-v`.
    why: String,
}

impl Inst {
    /// About the memory it takes.
    fn size(&self) -> u64 {
        let text = |v: &Val| match v {
            Val::Lit(s) | Val::Code(s) => s.len(),
        };
        let props = self.props.iter().map(|(p, v)| 64 + p.len() + text(v));
        (128 + self.name.len() + self.why.len() + props.sum::<usize>()) as u64
    }

    fn new(name: &str, on: bool, severity: Option<Severity>, why: String) -> Inst {
        Inst {
            name: name.into(),
            on,
            severity,
            props: BTreeMap::new(),
            why,
        }
    }
}

/// A property value from the source: a literal, or code that isn't evaluated.
#[derive(Clone, PartialEq, Eq, Hash)]
enum Val {
    Lit(String),
    Code(String),
}

impl Val {
    fn text(&self) -> String {
        match self {
            Val::Lit(s) | Val::Code(s) => s.clone(),
        }
    }
    /// `enabled`'s value, if it is a literal boolean (CodeNarc reads "true" and "false").
    fn bool(&self) -> Option<bool> {
        match self {
            Val::Lit(s) if s.eq_ignore_ascii_case("true") => Some(true),
            Val::Lit(s) if s.eq_ignore_ascii_case("false") => Some(false),
            _ => None,
        }
    }
}

/// npm-groovy-lint's setting for a rule: whether it is on, and the severity it names.
fn setting(s: &str) -> (bool, Option<Severity>) {
    match s {
        "error" | "err" => (true, Some(Severity::Error)),
        "warning" | "warn" => (true, Some(Severity::Warning)),
        "info" | "audi" => (true, Some(Severity::Info)),
        s => (s != "off", None),
    }
}

/// The severity of CodeNarc's `priority`, which is 1 to 3, as npm-groovy-lint pairs them.
/// Only for a rule groovyfmt has: on any other it stays a property.
fn priority(rule: &str, prop: &str, val: &str) -> Option<Severity> {
    if prop != "priority" || !ours(rule) {
        return None;
    }
    match val {
        "1" => Some(Severity::Error),
        "2" => Some(Severity::Warning),
        "3" => Some(Severity::Info),
        _ => None,
    }
}

/// Whether groovyfmt has CodeNarc's `rule`, by that name or another.
fn ours(rule: &str) -> bool {
    let name = crate::lint::our_name(rule);
    crate::lint::RULES.iter().any(|r| r.name == name)
}

/// CodeNarc's name for a rule of groovyfmt's.
fn theirs(rule: &str) -> &str {
    let other = OTHER_NAMES.iter().find(|(_, ours)| *ours == rule);
    other.map_or(rule, |(theirs, _)| theirs)
}

/// The settings a ruleset reference applies to its rules: CodeNarc applies the configs,
/// then keeps the rules matching an include (all if none) and no exclude.
#[derive(Default)]
struct Filter {
    includes: Vec<String>,
    excludes: Vec<(String, String)>,
    /// rule, property, value, where
    configs: Vec<(String, String, Val, String)>,
}

pub struct Import {
    insts: Vec<Inst>,
    /// Some input defines a set of rules; `codenarc.properties` alone only adjusts one.
    defines_set: bool,
    /// Rule, property and value of each property set in the source, other than `enabled`.
    props: BTreeSet<(String, String, String)>,
    /// What couldn't be read or interpreted, as `file:line: what`.
    notes: Vec<String>,
    /// The sets of rules that couldn't be read, among the notes.
    lost: Vec<String>,
    /// Rulesets read, for `-v`.
    rulesets: Vec<String>,
    /// The input files as named, for the header.
    inputs: Vec<String>,
    /// The directory of the input being read: referenced files are read only inside it.
    root: PathBuf,
    /// Files being read, outermost first, so a reference cycle stops.
    reading: Vec<PathBuf>,
    /// The rules of each file read, by canonical path.
    cache: HashMap<PathBuf, Vec<Inst>>,
    refs: usize,
    bytes: u64,
    /// The size of the rules that references copied, and of `looked`.
    copied: u64,
    /// Each file asked for, read or not there, and how it was then (`crate::lint::stamp`).
    pub(crate) looked: HashMap<PathBuf, Option<crate::lint::Stamp>>,
    /// A whole-import limit was reached; the import fails with this.
    fatal: Option<String>,
}

/// What an instance does: its rule, state, severity and properties.
type Key = (String, bool, Option<Severity>, BTreeMap<String, Val>);

/// The rules read so far, one instance for each rule, state, severity and set of properties:
/// one that differs in nothing adds nothing.
#[derive(Default)]
struct Merged {
    insts: Vec<Inst>,
    seen: HashSet<Key>,
    /// How many of each rule there are.
    of: HashMap<String, usize>,
}

/// The most instances of one rule kept. Real configurations have up to about 20 of
/// `IllegalRegex`, and rulesets that reference each other can make up any number.
const MAX_INSTANCES: usize = 64;
const _: () = assert!(MAX_INSTANCES <= options::MOST_SETTINGS);

impl Merged {
    fn add(&mut self, more: Vec<Inst>) {
        for i in more {
            let n = self.of.entry(i.name.clone()).or_default();
            let key = (i.name.clone(), i.on, i.severity, i.props.clone());
            if *n < MAX_INSTANCES && self.seen.insert(key) {
                *n += 1;
                self.insts.push(i);
            }
        }
    }
}

/// What becomes of a configuration (`Import::carry`).
struct Carried {
    indent: Option<usize>,
    /// Whether to set `normalize_spacing`, and `map_entry_colon` with it.
    spacing: bool,
    colon: MapColon,
    /// The lines of the `[lint]` table.
    lint: String,
    /// Rules that are on and that groovyfmt doesn't have, and those that need types.
    missing: Vec<String>,
    typed: Vec<String>,
    /// Rules that are on and that the formatter covers, and how.
    formatter: Vec<(&'static str, &'static str)>,
    /// Settings that aren't carried over, and why.
    left: Vec<String>,
}

/// Reads each file in turn. An error is a file that can't be read or isn't a configuration
/// this understands; what can't be carried over from one that is goes in the report.
pub fn import(files: &[PathBuf]) -> Result<Import, String> {
    let mut im = Import {
        insts: Vec::new(),
        defines_set: false,
        props: BTreeSet::new(),
        notes: Vec::new(),
        lost: Vec::new(),
        rulesets: Vec::new(),
        inputs: files.iter().map(|f| printable(&display_path(f))).collect(),
        root: PathBuf::new(),
        reading: Vec::new(),
        cache: HashMap::new(),
        refs: 0,
        bytes: 0,
        copied: 0,
        looked: HashMap::new(),
        fatal: None,
    };
    // rulesets first: codenarc.properties adjusts the rules they define, as in CodeNarc
    let (props, sets): (Vec<_>, Vec<_>) = files.iter().partition(|f| has_ext(f, "properties"));
    let mut all = Merged::default();
    for f in sets {
        let real = std::fs::canonicalize(f).map_err(|e| format!("{}: {e}", display_path(f)))?;
        im.root = real.parent().map(Path::to_path_buf).unwrap_or_default();
        let src = read(f)?;
        im.count(&real, src.len())
            .map_err(|e| format!("{}: {e}", display_path(f)))?;
        let insts = im
            .load(f, &real, &src)
            .map_err(|e| format!("{}: {e}", display_path(f)))?;
        all.add(insts);
        im.defines_set = true;
        if let Some(e) = im.fatal.take() {
            return Err(format!("{}: {e}", display_path(f)));
        }
    }
    im.insts = all.insts;
    for f in props {
        let src = read(f)?;
        im.properties(f, &src);
    }
    Ok(im)
}

/// `file:line`, or just the file for line 0 (a JSON configuration's notes have no line).
fn place(file: &Path, line: usize) -> String {
    match line {
        0 => printable(&display_path(file)),
        n => format!("{}:{n}", printable(&display_path(file))),
    }
}

fn has_ext(p: &Path, ext: &str) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

/// A configuration file's text. A directory, FIFO or device is refused before it is opened,
/// and the opened handle is checked again and read only up to the limit, as the formatter
/// reads source files (a path swapped for a FIFO in between is the same accepted race).
fn read(p: &Path) -> Result<String, String> {
    use std::io::Read;
    let shown = printable(&display_path(p));
    let not_file = || format!("{shown}: not a regular file");
    if !std::fs::metadata(p)
        .map_err(|e| format!("{shown}: {e}"))?
        .is_file()
    {
        return Err(not_file());
    }
    let f = std::fs::File::open(p).map_err(|e| format!("{shown}: {e}"))?;
    let meta = f.metadata().map_err(|e| format!("{shown}: {e}"))?;
    if !meta.is_file() {
        return Err(not_file());
    }
    if meta.len() > MAX_BYTES {
        return Err(format!("{shown}: larger than {MAX_BYTES} bytes"));
    }
    let mut bytes = Vec::new();
    f.take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("{shown}: {e}"))?;
    // checked again on what was read, in case the file grew
    if bytes.len() as u64 > MAX_BYTES {
        return Err(format!("{shown}: larger than {MAX_BYTES} bytes"));
    }
    let s = String::from_utf8(bytes).map_err(|_| format!("{shown}: not valid UTF-8"))?;
    Ok(s.strip_prefix('\u{feff}').unwrap_or(&s).to_string())
}

fn known(name: &str) -> bool {
    RULES.binary_search_by(|(n, ..)| n.cmp(&name)).is_ok()
}

fn needs_types(name: &str) -> bool {
    RULES
        .binary_search_by(|(n, ..)| n.cmp(&name))
        .is_ok_and(|i| RULES[i].1)
}

/// The severity npm-groovy-lint shows for a rule its configuration gives none: CodeNarc's own.
fn default_severity(name: &str) -> Option<Severity> {
    let i = RULES.binary_search_by(|(n, ..)| n.cmp(&name)).ok()?;
    match RULES[i].2 {
        1 => Some(Severity::Error),
        2 => Some(Severity::Warning),
        _ => Some(Severity::Info),
    }
}

/// CodeNarc's WildcardPattern: a comma-separated list of names in which `*` and `?` match
/// any run of characters and any one character.
fn matches(patterns: &str, name: &str) -> bool {
    // the usual greedy match, going back only to the last `*`: linear in practice and never
    // exponential, whatever the pattern
    fn glob(p: &[u8], s: &[u8]) -> bool {
        let (mut i, mut j, mut star) = (0, 0, None);
        while j < s.len() {
            if i < p.len() && (p[i] == b'?' || p[i] == s[j]) {
                i += 1;
                j += 1;
            } else if i < p.len() && p[i] == b'*' {
                star = Some((i, j));
                i += 1;
            } else if let Some((si, sj)) = star {
                i = si + 1;
                j = sj + 1;
                star = Some((si, sj + 1));
            } else {
                return false;
            }
        }
        p[i..].iter().all(|&c| c == b'*')
    }
    patterns
        .split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .any(|p| glob(p.as_bytes(), name.as_bytes()))
}

impl Import {
    /// The rules a ruleset file defines, by its format.
    /// Counts a file about to be interpreted against the whole-import limits.
    fn count(&mut self, real: &Path, len: usize) -> Result<(), String> {
        self.bytes += len as u64;
        if self.cache.len() >= MAX_FILES || self.bytes > MAX_TOTAL_BYTES {
            let e = format!(
                "the rulesets it references add up to more than {MAX_FILES} files or {MAX_TOTAL_BYTES} bytes ({})",
                printable(&display_path(real))
            );
            self.fatal.get_or_insert(e.clone());
            return Err(e);
        }
        Ok(())
    }

    fn load(&mut self, shown: &Path, real: &Path, src: &str) -> Result<Vec<Inst>, String> {
        if self.reading.len() >= MAX_REFS {
            return Err(format!(
                "rulesets reference each other more than {MAX_REFS} deep"
            ));
        }
        if self.reading.iter().any(|r| r == real) {
            return Err("a ruleset that references itself, directly or through others".into());
        }
        self.reading.push(real.to_path_buf());
        let name = shown.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let r = if let Some(why) = unread(shown) {
            Err(format!("not read, {why}"))
        } else if has_ext(shown, "xml") {
            xml(src).and_then(|root| self.xml_ruleset(shown, &root))
        } else if is_yaml(shown) {
            crate::yaml::parse(src).and_then(|v| self.groovylintrc(shown, &v))
        } else if has_ext(shown, "json") {
            crate::json::parse(&strip_json_comments(src)).and_then(|v| match name {
                PACKAGE => match v.get(PACKAGE_KEY) {
                    crate::json::Value::Null => Err(format!("has no `{PACKAGE_KEY}`")),
                    v => self.groovylintrc(shown, v),
                },
                _ => self.groovylintrc(shown, &v),
            })
        } else {
            self.dsl(shown, src)
        };
        self.reading.pop();
        if let Ok(v) = &r {
            self.cache.insert(real.to_path_buf(), v.clone());
        }
        r
    }

    /// Notes, properties and everything else taken from a configuration go through these, so
    /// no line break or CI workflow command in a file can leave the comment it is printed in.
    fn push_note(&mut self, s: String) {
        self.notes.push(printable(&s));
    }

    fn add_prop(&mut self, (r, p, v): (String, String, String)) {
        self.props
            .insert((printable(&r), printable(&p), printable(&v)));
    }

    fn note(&mut self, file: &Path, line: usize, what: impl std::fmt::Display) {
        self.push_note(format!("{}: {what}", place(file, line)));
    }

    /// `note`, on a whole set of rules that is missing for it.
    fn lose(&mut self, file: &Path, line: usize, what: String) {
        self.lost.push(printable(&shorten_to(&what, 160)));
        self.note(file, line, what);
    }

    /// The rules of the ruleset at `path`, referenced from `from`: one CodeNarc bundles, or a
    /// file inside the input's directory. `None`, with a note, for one that can't be read.
    fn ruleset(&mut self, path: &str, from: &Path, line: usize) -> Option<Vec<Inst>> {
        if self.fatal.is_some() {
            return None;
        }
        let rules = self.referenced(path, from, line)?;
        self.copied += rules.iter().map(Inst::size).sum::<u64>();
        (!self.copies_too_much()).then_some(rules)
    }

    fn copies_too_much(&mut self) -> bool {
        let over = self.copied > MAX_TOTAL_BYTES;
        if over {
            self.fatal = Some(format!(
                "its ruleset references, with the rules they copy, take more than {MAX_TOTAL_BYTES} bytes"
            ));
        }
        over
    }

    fn referenced(&mut self, path: &str, from: &Path, line: usize) -> Option<Vec<Inst>> {
        self.refs += 1;
        if self.refs > MAX_REF_COUNT {
            self.fatal = Some(format!(
                "more than {MAX_REF_COUNT} ruleset references in all"
            ));
            return None;
        }
        let bare = path.strip_prefix("classpath:").unwrap_or(path);
        if let Some((p, members)) = RULESETS.iter().find(|(p, _)| *p == bare) {
            self.rulesets
                .push(format!("{p} from {}", place(from, line)));
            return Some(
                members
                    .iter()
                    .map(|&(n, on)| {
                        let why = format!("{} {p}", if on { "in" } else { "off in" });
                        Inst::new(n, on, None, why)
                    })
                    .collect(),
            );
        }
        let rel = bare.strip_prefix("file:").unwrap_or(bare);
        let scheme = rel.split_once(':').is_some_and(|(s, _)| {
            s.len() > 1
                && s.chars()
                    .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
        });
        if scheme {
            self.lose(
                from,
                line,
                format!("{path}: not read, only local files are"),
            );
            return None;
        }
        // `/etc/x` is rooted on Windows too, and `C:x` names a drive's current directory
        let r = Path::new(rel);
        if r.has_root()
            || r.components()
                .next()
                .is_some_and(|c| matches!(c, std::path::Component::Prefix(_)))
        {
            self.lose(from, line, format!("{path}: not read, an absolute path"));
            return None;
        }
        if rel.len() > MAX_PATH {
            self.lose(
                from,
                line,
                format!("not read, a path of over {MAX_PATH} bytes"),
            );
            return None;
        }
        // relative to the referencing file's directory, or to a directory above it (CodeNarc
        // reads `file:` paths from where the build runs), but only ever inside the input's
        // own directory. Each place looked in counts.
        let mut outside = false;
        let here = self.reading.last().cloned().unwrap_or_default();
        for d in here.ancestors().skip(1) {
            let at = d.join(rel);
            self.copied += 128 + at.as_os_str().len() as u64;
            // before the read, so a change after it is seen
            let seen = self.looked.entry(at.clone());
            seen.or_insert_with(|| crate::lint::stamp(&at));
            if self.copies_too_much() {
                return None;
            }
            let Ok(real) = std::fs::canonicalize(&at) else {
                continue;
            };
            if !real.is_file() {
                continue;
            }
            if !real.starts_with(&self.root) {
                outside = true;
                continue;
            }
            self.rulesets
                .push(format!("{} from {}", printable(rel), place(from, line)));
            if let Some(v) = self.cache.get(&real) {
                return Some(v.clone());
            }
            let r = match read(&real) {
                // read's message names the file by its full path; the note names it as written
                Err(e) => Err(e.rsplit(": ").next().unwrap_or("").to_string()),
                Ok(src) => self
                    .count(&real, src.len())
                    .and_then(|()| self.load(Path::new(rel), &real, &src)),
            };
            return match r {
                Ok(v) => Some(v),
                Err(e) => {
                    self.lose(from, line, format!("{path}: {e}"));
                    None
                }
            };
        }
        let why = if outside {
            "not read, it is outside the input file's directory"
        } else {
            "not found (a ruleset on the classpath, or a path relative to another directory)"
        };
        self.lose(from, line, format!("{path}: {why}"));
        None
    }

    /// Applies a ruleset reference's configs and filters to its rules.
    fn filter(&mut self, mut rules: Vec<Inst>, f: Filter) -> Vec<Inst> {
        for (rule, prop, val, at) in f.configs {
            if !rules.iter().any(|r| r.name == rule) {
                self.push_note(format!(
                    "{at}: {rule} isn't in the ruleset it configures (CodeNarc stops with an error)"
                ));
                continue;
            }
            if prop == "enabled" {
                match val.bool() {
                    Some(on) => {
                        for r in rules.iter_mut().filter(|r| r.name == rule) {
                            r.on = on;
                            r.why = format!("{} at {at}", if on { "enabled" } else { "disabled" });
                        }
                    }
                    None => self.push_note(format!(
                        "{at}: {rule}.enabled = {}: not a literal true or false",
                        val.text()
                    )),
                }
            } else if let Some(s) = priority(&rule, &prop, &val.text()) {
                for r in rules.iter_mut().filter(|r| r.name == rule) {
                    r.severity = Some(s);
                }
            } else {
                self.add_prop((rule.clone(), prop.clone(), val.text()));
                for r in rules.iter_mut().filter(|r| r.name == rule) {
                    r.props.insert(prop.clone(), val.clone());
                }
            }
        }
        let mut kept = Vec::new();
        for r in rules {
            let included = f.includes.is_empty() || f.includes.iter().any(|p| matches(p, &r.name));
            let excluded = f.excludes.iter().find(|(p, _)| matches(p, &r.name));
            match (included, excluded) {
                (true, None) => kept.push(r),
                (_, Some((_, at))) => kept.push(Inst {
                    on: false,
                    why: format!("excluded at {at}"),
                    ..r
                }),
                (false, None) => kept.push(Inst {
                    on: false,
                    why: "not included".into(),
                    ..r
                }),
            }
        }
        kept
    }

    fn xml_ruleset(&mut self, file: &Path, root: &El) -> Result<Vec<Inst>, String> {
        let at = |e: &El| place(file, e.line);
        let mut out = Merged::default();
        for e in &root.kids {
            match e.name.as_str() {
                "description" => {}
                "ruleset-ref" => {
                    let path = e.need("path")?;
                    let mut f = Filter::default();
                    for k in &e.kids {
                        match k.name.as_str() {
                            "include" => f.includes.push(k.need("name")?.into()),
                            "exclude" => f.excludes.push((k.need("name")?.into(), at(k))),
                            "rule-config" => {
                                let rule = k.need("name")?;
                                for p in &k.kids {
                                    p.expect("property")?;
                                    f.configs.push((
                                        rule.into(),
                                        p.need("name")?.into(),
                                        Val::Lit(p.need("value")?.into()),
                                        at(p),
                                    ));
                                }
                            }
                            other => return Err(format!("line {}: unexpected <{other}>", k.line)),
                        }
                    }
                    if let Some(rules) = self.ruleset(path, file, e.line) {
                        out.add(self.filter(rules, f));
                    }
                }
                "rule" => {
                    let class = e.need("class")?;
                    let name = class.rsplit('.').next().unwrap_or(class);
                    let name = name.strip_suffix("Rule").unwrap_or(name);
                    if !class.starts_with("org.codenarc.rule.") || !known(name) {
                        self.note(
                            file,
                            e.line,
                            format!("<rule class=\"{class}\">: a custom rule"),
                        );
                        continue;
                    }
                    let mut inst = Inst::new(name, true, None, format!("named at {}", at(e)));
                    for p in &e.kids {
                        p.expect("property")?;
                        let (prop, val) = (p.need("name")?, p.need("value")?);
                        self.rule_prop(&mut inst, prop, Val::Lit(val.into()), &at(p));
                    }
                    out.add(vec![inst]);
                }
                "rule-script" => {
                    self.note(
                        file,
                        e.line,
                        format!("<rule-script path=\"{}\">: a custom rule", e.need("path")?),
                    );
                }
                other => return Err(format!("line {}: unexpected <{other}>", e.line)),
            }
        }
        Ok(out.insts)
    }

    /// A property set on a rule named on its own (not through a ruleset).
    fn rule_prop(&mut self, inst: &mut Inst, prop: &str, val: Val, at: &str) {
        if let Some(s) = priority(&inst.name, prop, &val.text()) {
            inst.severity = Some(s);
            return;
        }
        if prop != "enabled" {
            self.add_prop((inst.name.clone(), prop.into(), val.text()));
            inst.props.insert(prop.into(), val);
            return;
        }
        match val.bool() {
            Some(on) => {
                inst.on = on;
                if !on {
                    inst.why = format!("disabled at {at}");
                }
            }
            None => self.push_note(format!(
                "{at}: {}.enabled = {}: not a literal true or false",
                inst.name,
                val.text()
            )),
        }
    }

    /// The Groovy ruleset DSL: `ruleset { ... }` holding `ruleset('path') { ... }`, rule names
    /// and rule settings.
    fn dsl(&mut self, file: &Path, src: &str) -> Result<Vec<Inst>, String> {
        let tree = crate::parse(src);
        if let Some((e, _)) = crate::first_error(&tree) {
            return Err(format!(
                "line {}: doesn't parse as Groovy",
                e.start_position().row + 1
            ));
        }
        let mut out = Merged::default();
        let mut found = false;
        let root = tree.root_node();
        for n in named(root) {
            match n.kind() {
                "package_declaration" | "import_declaration" => continue,
                _ => {}
            }
            match call(n, src) {
                Some(c) if c.name == "ruleset" && c.args.is_empty() && c.closure.is_some() => {
                    found = true;
                    let body = c.closure.unwrap_or(n);
                    self.dsl_top(file, src, body, &mut out);
                }
                _ => self.note(
                    file,
                    line(n),
                    format!("not interpreted: {}", snippet(n, src)),
                ),
            }
        }
        if !found {
            return Err("no `ruleset { }` block: not a CodeNarc ruleset".into());
        }
        Ok(out.insts)
    }

    fn dsl_top(&mut self, file: &Path, src: &str, body: Node, out: &mut Merged) {
        let at = |n: Node| place(file, line(n));
        for n in named(body) {
            let Some(c) = call(n, src) else {
                self.note(
                    file,
                    line(n),
                    format!("not interpreted: {}", snippet(n, src)),
                );
                continue;
            };
            match c.name.as_str() {
                "description" => {}
                "ruleset" => {
                    let path = match c.args.as_slice() {
                        [a] => literal(*a, src),
                        _ => None,
                    };
                    let Some(path) = path else {
                        self.note(file, line(n), format!("not interpreted: {}", snippet(n, src)));
                        continue;
                    };
                    let mut f = Filter::default();
                    let mut extra = Vec::new();
                    if let Some(cl) = c.closure {
                        self.dsl_ruleset_body(file, src, cl, &mut f, &mut extra);
                    }
                    if let Some(rules) = self.ruleset(&path, file, line(n)) {
                        out.add(self.filter(rules, f));
                    }
                    out.add(extra);
                }
                "rule" => self.note(
                    file,
                    line(n),
                    format!("{}: a custom rule", snippet(n, src)),
                ),
                name if known(name) => {
                    let mut inst = Inst::new(name, true, None, format!("named at {}", at(n)));
                    for (prop, val, pn) in self.settings(file, src, &c) {
                        self.rule_prop(&mut inst, &prop, val, &at(pn));
                    }
                    out.add(vec![inst]);
                }
                name => self.note(
                    file,
                    line(n),
                    format!("{name}: not a CodeNarc {CODENARC_VERSION} rule (CodeNarc stops with an error)"),
                ),
            }
        }
    }

    /// The body of `ruleset('path') { ... }`: excludes, includes, rule settings, and bare rule
    /// names, which Groovy resolves to the enclosing `ruleset { }`, so they add the rule.
    fn dsl_ruleset_body(
        &mut self,
        file: &Path,
        src: &str,
        body: Node,
        f: &mut Filter,
        extra: &mut Vec<Inst>,
    ) {
        let at = |n: Node| place(file, line(n));
        for n in named(body) {
            let c = call(n, src);
            match c {
                Some(c)
                    if matches!(c.name.as_str(), "exclude" | "include") && c.closure.is_none() =>
                {
                    let pats: Option<Vec<String>> =
                        c.args.iter().map(|a| literal(*a, src)).collect();
                    match pats {
                        Some(pats) if pats.len() == 1 => {
                            if c.name == "exclude" {
                                f.excludes.push((pats[0].clone(), at(n)));
                            } else {
                                f.includes.push(pats[0].clone());
                            }
                        }
                        _ => self.note(
                            file,
                            line(n),
                            format!("not interpreted: {}", snippet(n, src)),
                        ),
                    }
                }
                Some(c) if c.bare && known(&c.name) => {
                    extra.push(Inst::new(
                        &c.name,
                        true,
                        None,
                        format!("named at {}", at(n)),
                    ));
                }
                Some(c) if !c.bare && known(&c.name) => {
                    for (prop, val, pn) in self.settings(file, src, &c) {
                        f.configs.push((c.name.clone(), prop, val, at(pn)));
                    }
                }
                _ => self.note(
                    file,
                    line(n),
                    format!("not interpreted: {}", snippet(n, src)),
                ),
            }
        }
    }

    /// The properties a rule call sets: `Rule(a: 1)` or `Rule { a = 1 }`.
    fn settings<'t>(
        &mut self,
        file: &Path,
        src: &str,
        c: &Call<'t>,
    ) -> Vec<(String, Val, Node<'t>)> {
        let mut out = Vec::new();
        for &a in &c.args {
            match a.kind() {
                "named_argument" => {
                    let key = a.child_by_field_name("key").and_then(|k| name_of(k, src));
                    let val = a.child_by_field_name("value");
                    match (key, val) {
                        (Some(k), Some(v)) => out.push((k, value(v, src), a)),
                        _ => self.note(
                            file,
                            line(a),
                            format!("not interpreted: {}", snippet(a, src)),
                        ),
                    }
                }
                _ => self.note(
                    file,
                    line(a),
                    format!("not interpreted: {}", snippet(a, src)),
                ),
            }
        }
        if let Some(cl) = c.closure {
            for n in named(cl) {
                let assign = (n.kind() == "expression_statement")
                    .then(|| n.named_child(0))
                    .flatten()
                    .filter(|e| e.kind() == "assignment_expression")
                    .filter(|e| {
                        e.child_by_field_name("operator")
                            .is_some_and(|o| o.kind() == "=")
                    });
                let left = assign
                    .and_then(|e| e.child_by_field_name("left"))
                    .filter(|l| l.kind() == "identifier");
                match (left, assign.and_then(|e| e.child_by_field_name("right"))) {
                    (Some(l), Some(r)) => out.push((text(l, src).into(), value(r, src), n)),
                    _ => self.note(
                        file,
                        line(n),
                        format!("not interpreted: {}", snippet(n, src)),
                    ),
                }
            }
        }
        out
    }

    /// `.groovylintrc.json`, or its YAML form, as npm-groovy-lint reads it: `extends` presets, then `rules`,
    /// where a rule is off as "off" or with `enabled: false`, `disabled: true` or
    /// `severity: "off"`. With `codenarcRulesets`, those files replace `rules`. A rule without a
    /// severity has the one npm-groovy-lint shows for it.
    fn groovylintrc(&mut self, file: &Path, v: &crate::json::Value) -> Result<Vec<Inst>, String> {
        let mut insts = self.groovylintrc_rules(file, v)?;
        for i in insts.iter_mut().filter(|i| i.on) {
            i.severity = i.severity.or_else(|| default_severity(&i.name));
        }
        Ok(insts)
    }

    fn groovylintrc_rules(
        &mut self,
        file: &Path,
        v: &crate::json::Value,
    ) -> Result<Vec<Inst>, String> {
        let crate::json::Value::Obj(top) = v else {
            return Err("not a configuration for npm-groovy-lint (not a JSON object)".into());
        };
        let shown = printable(&display_path(file));
        if let Some(sets) = v.get("codenarcRulesets").str() {
            if !v.get("rules").is_null() {
                self.note(
                    file,
                    0,
                    "rules: ignored, as npm-groovy-lint does when codenarcRulesets is set",
                );
            }
            let mut out = Merged::default();
            for s in sets.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                if let Some(r) = self.ruleset(s, file, 0) {
                    out.add(r);
                }
            }
            return Ok(out.insts);
        }
        for (k, _) in top {
            if !matches!(k.as_str(), "extends" | "rules") {
                self.note(file, 0, format!("{k}: not about rules, ignored"));
            }
        }
        // each rule once, in the order npm-groovy-lint merges them: a later one replaces it
        let mut rules: BTreeMap<String, Inst> = BTreeMap::new();
        let ext: Vec<&str> = match v.get("extends") {
            crate::json::Value::Str(s) => vec![s.as_str()],
            e => e.arr().iter().filter_map(|x| x.str()).collect(),
        };
        for e in ext {
            if !self.preset(e, &mut rules, 0) {
                self.lose(
                    file,
                    0,
                    format!("extends {e}: not an npm-groovy-lint {NPM_GROOVY_LINT_VERSION} preset"),
                );
            }
        }
        if let crate::json::Value::Obj(rs) = v.get("rules") {
            for (k, val) in rs {
                // npm-groovy-lint drops the category: `basic.DeadCode` is DeadCode
                let name = k.rsplit('.').next().unwrap_or(k);
                if !known(name) {
                    self.note(
                        file,
                        0,
                        format!("rules.{k}: not a CodeNarc {CODENARC_VERSION} rule"),
                    );
                    continue;
                }
                use crate::json::Value::{Arr, Bool, Obj, Str};
                let (mut on, mut severity) = match val {
                    Str(s) => setting(s),
                    _ => setting(val.get("severity").str().unwrap_or("")),
                };
                let mut props = BTreeMap::new();
                if let Obj(m) = val {
                    on &= *val.get("disabled") != Bool(true) && *val.get("enabled") != Bool(false);
                    for (p, pv) in m {
                        // a priority of its own wins over the one the severity stands for
                        if let Some(s) = priority(name, p, &json_text(pv)) {
                            severity = Some(s);
                        } else if !matches!(p.as_str(), "enabled" | "disabled" | "severity") {
                            self.add_prop((name.into(), p.clone(), json_text(pv)));
                            let v = match pv {
                                Obj(_) => Val::Code(json_text(pv)),
                                Arr(a) => json_list(name, p, a)
                                    .map_or_else(|| Val::Code(json_text(pv)), Val::Lit),
                                _ => Val::Lit(json_text(pv)),
                            };
                            props.insert(p.clone(), v);
                        }
                    }
                }
                let why = if on {
                    format!("named in {shown}")
                } else {
                    format!("disabled in {shown}")
                };
                let mut inst = Inst::new(name, on, severity, why);
                inst.props = props;
                rules.insert(name.to_string(), inst);
            }
        }
        Ok(rules.into_values().collect())
    }

    /// Merges npm-groovy-lint's preset `name` (and the ones it extends) into `rules`.
    fn preset(&mut self, name: &str, rules: &mut BTreeMap<String, Inst>, depth: usize) -> bool {
        let Some((_, ext, rs)) = PRESETS.iter().find(|(n, _, _)| *n == name) else {
            return false;
        };
        if depth < MAX_REFS {
            for e in *ext {
                self.preset(e, rules, depth + 1);
            }
        }
        for &(r, how) in *rs {
            let (on, severity) = setting(how);
            let why = if on {
                format!("in preset {name}")
            } else {
                format!("off in preset {name}")
            };
            let mut inst = Inst::new(r, on, severity, why);
            for (_, _, p, v) in PRESET_PROPERTIES.iter().filter(|o| (o.0, o.1) == (name, r)) {
                self.add_prop((r.into(), (*p).into(), (*v).into()));
                inst.props.insert((*p).into(), Val::Lit((*v).into()));
            }
            rules.insert(r.to_string(), inst);
        }
        true
    }

    /// `codenarc.properties`: `Rule.property=value` lines that configure the rules the
    /// rulesets define.
    fn properties(&mut self, file: &Path, src: &str) {
        let mut lines = src.lines().enumerate();
        while let Some((i, l)) = lines.next() {
            let mut l = l.trim_start().to_string();
            if l.is_empty() || l.starts_with('#') || l.starts_with('!') {
                continue;
            }
            // a line ending in an odd number of backslashes continues on the next
            while l.chars().rev().take_while(|&c| c == '\\').count() % 2 == 1 {
                l.pop();
                match lines.next() {
                    Some((_, next)) => l.push_str(next.trim_start()),
                    None => break,
                }
            }
            let cut = l.find(['=', ':']).unwrap_or(l.len());
            let (key, val) = (l[..cut].trim(), l.get(cut + 1..).unwrap_or("").trim());
            let Some((rule, prop)) = key.split_once('.') else {
                continue;
            };
            if !rule
                .chars()
                .chain(prop.chars())
                .all(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                continue;
            }
            let at = place(file, i + 1);
            if !known(rule) {
                self.push_note(format!(
                    "{at}: {rule}: not a CodeNarc {CODENARC_VERSION} rule"
                ));
                continue;
            }
            if let Some(s) = priority(rule, prop, val)
                && self.insts.iter().any(|r| r.name == rule)
            {
                for r in self.insts.iter_mut().filter(|r| r.name == rule) {
                    r.severity = Some(s);
                }
                continue;
            }
            if prop != "enabled" {
                let val = unescape_java(val);
                self.add_prop((rule.into(), prop.into(), val.clone()));
                for r in self.insts.iter_mut().filter(|r| r.name == rule) {
                    r.props.insert(prop.into(), Val::Lit(val.clone()));
                }
                continue;
            }
            let Some(on) = Val::Lit(val.into()).bool() else {
                self.notes
                    .push(format!("{at}: {rule}.enabled = {val}: not true or false"));
                continue;
            };
            let why = format!("{} at {at}", if on { "enabled" } else { "disabled" });
            let mut found = false;
            for r in self.insts.iter_mut().filter(|r| r.name == rule) {
                (r.on, r.why, found) = (on, why.clone(), true);
            }
            if !found && self.defines_set {
                self.push_note(format!(
                    "{at}: {rule} isn't in the rulesets, so this does nothing (as in CodeNarc)"
                ));
            } else if !found {
                self.insts.push(Inst::new(rule, on, None, why));
            }
        }
    }

    /// Each CodeNarc rule the source mentions: on when any instance of it is.
    fn states(&self) -> BTreeMap<&str, bool> {
        let mut m: BTreeMap<&str, bool> = BTreeMap::new();
        for i in &self.insts {
            *m.entry(&i.name).or_default() |= i.on;
        }
        m
    }

    /// The value for `rule` in the `[lint]` table, with the options that carry over the
    /// properties the source sets on it, and a line for each that can't be, with why.
    ///
    /// CodeNarc runs each instance of a rule. For the rules that can have several settings,
    /// so does groovyfmt; for another it is the last one's.
    fn setting(&self, rule: &str) -> (String, Vec<String>) {
        let mut all: Vec<(&BTreeMap<String, Val>, Severity)> = Vec::new();
        let repeats = options::repeats(rule);
        for i in (self.insts.iter()).filter(|i| i.on && i.name == theirs(rule)) {
            let severity = match i.severity {
                Some(s) if repeats => s,
                None if repeats => Severity::Warning,
                _ => self.severity(rule),
            };
            if !all.contains(&(&i.props, severity)) {
                all.push((&i.props, severity));
            }
        }
        let mut left = Vec::new();
        if !repeats && all.len() > 1 {
            left.push(format!(
                "{rule} is set up in {} ways, which CodeNarc runs one after another: only the last is carried over",
                all.len()
            ));
            all.drain(..all.len() - 1);
        }
        let mut tables: Vec<(Vec<String>, Severity)> = Vec::new();
        for (props, severity) in all {
            let mut set = Vec::new();
            // a rule's description isn't in a report
            for (p, v) in props.iter().filter(|(p, _)| *p != "description") {
                let to = match v {
                    Val::Lit(t) => options::from_codenarc(rule, p, t),
                    Val::Code(_) => Err("not a plain value, and a ruleset's code isn't run".into()),
                };
                match to {
                    Ok(to) => set.push(format!("{p} = {}", options::toml_text(&to))),
                    Err(why) => {
                        // text from the source, which goes in a comment
                        let of = printable(&format!("{rule}.{p} = {}", shorten(&v.text())));
                        left.push(format!("{of}: {}", printable(&why)));
                    }
                }
            }
            tables.push((set, severity));
        }
        // one that does nothing says no more than another
        if tables.len() > 1 && options::needs_option(rule) {
            tables.retain(|(set, _)| !set.is_empty());
        }
        let table = |(set, severity): &(Vec<String>, Severity)| {
            let mut set = set.clone();
            if *severity != Severity::Warning {
                set.push(format!("severity = \"{}\"", severity.name()));
            }
            match set.as_slice() {
                [] => "{}".to_string(),
                set => format!("{{ {} }}", set.join(", ")),
            }
        };
        let to = match tables.as_slice() {
            [] => "true".to_string(),
            [(set, Severity::Warning)] if set.is_empty() => "true".to_string(),
            [(set, severity)] if set.is_empty() => format!("\"{}\"", severity.name()),
            [one] => table(one),
            more => {
                let more = more.iter().map(|t| format!("    {},\n", table(t)));
                format!("[\n{}]", more.collect::<String>())
            }
        };
        (to, left)
    }

    /// The severity the source gives `rule`, the highest when instances of it differ (each
    /// reports the same places); a warning, as `true` is, for an instance without one.
    fn severity(&self, rule: &str) -> Severity {
        self.insts
            .iter()
            .filter(|i| i.on && i.name == theirs(rule))
            .map(|i| i.severity.unwrap_or(Severity::Warning))
            .max()
            .unwrap_or(Severity::Warning)
    }

    /// The spaces around a map entry's colon that satisfy the source's rule on them, if it is
    /// on, and its options that say nothing about spaces.
    fn colon(&self) -> (MapColon, Vec<String>) {
        let usual = MapColon::default();
        let last = self.insts.iter().rfind(|i| i.on && i.name == MAP_COLON);
        let Some(last) = last else {
            return (usual, Vec::new());
        };
        let mut left = Vec::new();
        let mut side = |option: &str, usual: bool| {
            let (text, regex) = match last.props.get(option) {
                None => return false,
                Some(Val::Code(t)) => (t, None),
                Some(Val::Lit(t)) => (t, Pattern::new(t).ok().filter(|p| p.check().is_ok())),
            };
            let takes = |c: &str| regex.as_ref().is_some_and(|r| r.matches(c));
            // the end of a key and the start of a value
            let other = ["a", "'", "\"", ")", "1"].iter().all(|c| takes(c));
            match (takes(" "), other) {
                (true, true) => usual,
                (true, false) => true,
                (false, true) => false,
                (false, false) => {
                    left.push(format!("{MAP_COLON}.{option} = {}", shorten(text)));
                    usual
                }
            }
        };
        let [before, after] = COLON_SIDES;
        let colon = MapColon::new(side(before, usual.before), side(after, usual.after));
        (colon, left)
    }

    /// Whether the source has the rules on that make up most of `normalize_spacing`.
    fn spacing(&self) -> bool {
        let states = self.states();
        MAIN_SPACING.iter().all(|r| states.get(r) == Some(&true))
    }

    /// The spaces of a level that the source sets for Indentation, if `indent` can take them.
    fn indent(&self) -> Option<usize> {
        let last = self
            .insts
            .iter()
            .rfind(|i| i.on && i.name == "Indentation")?;
        let Some(Val::Lit(n)) = last.props.get("spacesPerIndentLevel") else {
            return None;
        };
        (1..=16).find(|i| i.to_string() == *n)
    }

    /// The rules and settings of the source, sorted by what groovyfmt does with them.
    fn carry(&self) -> Carried {
        let states = self.states();
        let on = || states.iter().filter(|(_, on)| **on).map(|(n, _)| *n);
        let formatter: Vec<(&'static str, &'static str)> = FORMATTER
            .iter()
            .filter(|(n, _)| states.get(n) == Some(&true))
            .copied()
            .collect();
        let names = |f: &dyn Fn(&str) -> bool| on().filter(|n| f(n)).map(String::from).collect();
        let typed = names(&|n| !ours(n) && needs_types(n));
        let missing =
            names(&|n| !ours(n) && !needs_types(n) && !formatter.iter().any(|(f, _)| *f == n));
        let (mut lint, mut left) = (String::new(), Vec::new());
        for r in crate::lint::RULES {
            let name = theirs(r.name);
            if name != r.name {
                // one of groovyfmt's own: it keeps its default unless the source has CodeNarc's on
                if states.get(name) == Some(&true) {
                    let (to, not) = self.setting(r.name);
                    left.extend(not);
                    lint += &format!("{} = {to} # {name} in CodeNarc\n", r.name);
                }
            } else if let Some(&on) = states.get(name) {
                if on {
                    let (to, not) = self.setting(r.name);
                    left.extend(not);
                    lint += &format!("{} = {to}\n", r.name);
                } else {
                    lint += &format!("{} = false\n", r.name);
                }
            } else if self.defines_set && known(r.name) {
                lint += &format!("{} = false\n", r.name);
            }
        }
        // of the rules that aren't carried over, only the formatter's have a use for them
        let indent = self.indent();
        let (colon, not) = self.colon();
        left.extend(not);
        left.extend(
            self.props
                .iter()
                .filter(|(r, p, _)| r != MAP_COLON || !COLON_SIDES.contains(&p.as_str()))
                .filter(|(r, p, _)| p != "priority" && formatter.iter().any(|(f, _)| f == r))
                .filter(|(_, p, _)| indent.is_none() || p != "spacesPerIndentLevel")
                .map(|(r, p, v)| format!("{r}.{p} = {}", shorten(v))),
        );
        Carried {
            indent,
            spacing: self.spacing(),
            colon,
            lint,
            missing,
            typed,
            formatter,
            left,
        }
    }

    /// The first set of rules that couldn't be read, if any.
    pub fn lost(&self) -> Option<&str> {
        self.lost.first().map(String::as_str)
    }

    /// One line on what a run with this configuration leaves out; `None` when that is nothing.
    pub fn unused(&self) -> Option<String> {
        let c = self.carry();
        // of the rules the formatter covers, those that take a setting which isn't made
        let spacing = match c.spacing {
            true => 0,
            false => c
                .formatter
                .iter()
                .filter(|(_, how)| *how == SPACING)
                .count(),
        };
        let rules = c.missing.len() + c.typed.len() + spacing;
        let mut parts = Vec::new();
        for (n, what) in [
            (rules, "of its rules"),
            (c.left.len(), "of its settings"),
            (self.notes.len(), "other parts of it"),
        ] {
            if n > 0 {
                parts.push(format!("{n} {what}"));
            }
        }
        let last = parts.pop()?;
        let parts = match parts.is_empty() {
            true => last,
            false => format!("{} and {last}", parts.join(", ")),
        };
        Some(match self.lost() {
            None => format!("{parts} not used"),
            Some(one) => format!("rules are missing ({one}); {parts} not used"),
        })
    }

    /// The rules on layout that are on and that formatting covers: `A, B and 3 rules on spaces`.
    /// Without `spacing`, those on spaces are among what `unused` counts.
    pub fn layout(&self) -> Option<String> {
        let c = self.carry();
        let (spaces, others): (Vec<_>, Vec<_>) =
            c.formatter.iter().partition(|(_, how)| *how == SPACING);
        let spaces = format!("{} rules on spaces", spaces.len());
        let mut names: Vec<&str> = others.iter().map(|(n, _)| *n).collect();
        if c.spacing {
            names.push(&spaces);
        }
        let (last, others) = names.split_last()?;
        Some(match others.join(", ") {
            o if o.is_empty() => last.to_string(),
            o => format!("{o} and {last}"),
        })
    }

    /// The `.groovyfmt.toml` text: formatter settings, the `[lint]` table, and the report of
    /// what isn't carried over, as comments.
    pub fn toml(&self) -> String {
        let states = self.states();
        let c = self.carry();
        let mut o = format!(
            "# groovyfmt --import-codenarc {}\n# (CodeNarc {CODENARC_VERSION} rulesets, npm-groovy-lint {NPM_GROOVY_LINT_VERSION} presets)\n",
            self.inputs.join(" ")
        );
        // formatter settings go before [lint]
        if let Some(n) = c.indent {
            o += &format!("\nindent = {n}\n");
        }
        if c.formatter.iter().any(|(_, how)| *how == SPACING) {
            let set = match c.spacing {
                true => {
                    o += "\n# for the rules on spaces the source turns on\n";
                    ""
                }
                false => {
                    o += "\n# This setting covers the few rules on spaces the source turns on, and changes other spaces too:\n";
                    "# "
                }
            };
            o += &format!("{set}{SPACING}\n");
            if c.colon != MapColon::default() {
                o += &format!("{set}map_entry_colon = \"{}\"\n", c.colon.name());
            }
        }
        o += "\n[lint]\n";
        o += &c.lint;
        if self.defines_set {
            o += "# groovyfmt's Jenkins, Gradle and Spock rules, UnusedSuppression, Groovy24EmptyElement, StringLeftShiftDiscarded, NegatedInCheck and the other rules CodeNarc doesn't have keep their defaults.\n";
        }

        let mut list = |title: &str, items: Vec<String>| {
            if items.is_empty() {
                return;
            }
            o += &format!("\n# {title} ({}):\n", items.len());
            o += &wrap(&items);
        };
        let (coverage, missing) = c.missing.into_iter().partition(|n| n == COVERAGE);
        list(
            "Enabled in the source, no groovyfmt equivalent yet",
            missing,
        );
        list(
            "Enabled in the source, needs a report on test coverage, which groovyfmt doesn't read",
            coverage,
        );
        list(
            "Enabled in the source, needs type information (CodeNarc compiles the code for it), out of scope",
            c.typed,
        );
        list(
            "Formatting rules groovyfmt's formatter covers",
            (c.formatter.iter())
                .map(|(n, how)| format!("{n}: {how}"))
                .collect(),
        );
        list("Rule properties not carried over", c.left);
        if !self.defines_set {
            // codenarc.properties alone: it doesn't say which rules run
            let other = self
                .props
                .iter()
                .filter(|(r, _, _)| !states.contains_key(r.as_str()));
            list(
                "Properties of rules it doesn't turn on (name the ruleset file as well to carry them over)",
                other
                    .map(|(r, p, v)| format!("{r}.{p} = {}", shorten(v)))
                    .collect(),
            );
        }
        list("Could not interpret", self.notes.clone());
        o
    }

    /// For `-v`: the rulesets read, each rule instance, and the properties set.
    pub fn details(&self) -> String {
        let mut o = String::new();
        for r in &self.rulesets {
            o += &format!("ruleset {r}\n");
        }
        for i in &self.insts {
            let severity = i
                .severity
                .filter(|_| i.on)
                .map_or(String::new(), |s| format!(" ({})", s.name()));
            o += &format!(
                "rule {} {}{severity}: {}\n",
                i.name,
                if i.on { "on" } else { "off" },
                i.why
            );
        }
        for (r, p, v) in &self.props {
            o += &format!("property {r}.{p} = {}\n", shorten(v));
        }
        o
    }
}

/// Rule names filled to about 90 columns, other items (with spaces) one per line; `#   ` first.
fn wrap(items: &[String]) -> String {
    if items.iter().any(|i| i.contains(' ')) {
        return items.iter().map(|i| format!("#   {i}\n")).collect();
    }
    let mut o = String::new();
    let mut line = String::new();
    for (k, i) in items.iter().enumerate() {
        let piece = if k + 1 < items.len() {
            format!("{i},")
        } else {
            i.clone()
        };
        if !line.is_empty() && line.len() + 1 + piece.len() > 86 {
            o += &format!("#   {line}\n");
            line.clear();
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line += &piece;
    }
    o + &format!("#   {line}\n")
}

/// A value on one line, at most 60 characters.
fn shorten(v: &str) -> String {
    shorten_to(v, 60)
}

fn shorten_to(v: &str, most: usize) -> String {
    let one: String = v.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() > most {
        format!("{}...", one.chars().take(most - 3).collect::<String>())
    } else {
        one
    }
}

fn json_text(v: &crate::json::Value) -> String {
    use crate::json::Value::*;
    match v {
        Null => "null".into(),
        Bool(b) => b.to_string(),
        Num(n) => n.clone(),
        Str(s) => s.clone(),
        Arr(a) => format!(
            "[{}]",
            a.iter().map(json_text).collect::<Vec<_>>().join(", ")
        ),
        Obj(_) => "{...}".into(),
    }
}

/// A JSON list as the text option `name` of `rule` takes: `[0, 1]` as `0,1`. CodeNarc makes `[0`
/// and `1]` of it, so it ignores neither, but what is meant is clear.
fn json_list(rule: &str, name: &str, list: &[crate::json::Value]) -> Option<String> {
    use crate::json::Value::{Num, Str};
    let plain = list.iter().all(|v| matches!(v, Num(_) | Str(_)));
    let items: Vec<String> = list.iter().map(json_text).collect();
    plain.then(|| options::joined(rule, name, &items)).flatten()
}

/// `//` and `/* */` comments outside strings removed, as npm-groovy-lint does.
fn strip_json_comments(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    let mut in_str = false;
    while let Some(c) = it.next() {
        if in_str {
            o.push(c);
            match c {
                '\\' => o.extend(it.next()),
                '"' => in_str = false,
                _ => {}
            }
        } else if c == '"' {
            in_str = true;
            o.push(c);
        } else if c == '/' && it.peek() == Some(&'/') {
            while it.next_if(|&c| c != '\n').is_some() {}
        } else if c == '/' && it.peek() == Some(&'*') {
            it.next();
            let mut prev = ' ';
            for c in it.by_ref() {
                if prev == '*' && c == '/' {
                    break;
                }
                // keep line breaks, so error positions stay meaningful
                if c == '\n' {
                    o.push('\n');
                }
                prev = c;
            }
        } else {
            o.push(c);
        }
    }
    o
}

// The DSL reader's view of statements.

fn line(n: Node) -> usize {
    n.start_position().row + 1
}

/// The statements (or arguments) of a node, without comments.
fn named(n: Node) -> Vec<Node> {
    let mut c = n.walk();
    n.named_children(&mut c)
        .filter(|k| !k.kind().contains("comment"))
        .collect()
}

/// The first line of a node's text, for a note.
fn snippet(n: Node, src: &str) -> String {
    shorten(text(n, src).lines().next().unwrap_or(""))
}

/// A call as the DSL writes one: `name`, `name(args)`, `name args`, `name { }`,
/// `name(args) { }`, with the name an identifier or a plain string.
struct Call<'t> {
    name: String,
    args: Vec<Node<'t>>,
    closure: Option<Node<'t>>,
    /// Just a name, no arguments or closure.
    bare: bool,
}

fn call<'t>(n: Node<'t>, src: &str) -> Option<Call<'t>> {
    let n = if n.kind() == "expression_statement" {
        n.named_child(0)?
    } else {
        n
    };
    match n.kind() {
        "identifier" => Some(Call {
            name: text(n, src).into(),
            args: Vec::new(),
            closure: None,
            bare: true,
        }),
        "method_invocation" => {
            let name = name_of(n.child_by_field_name("function")?, src)?;
            // `a.b(...)` has an object; only plain calls are DSL statements
            if n.child_by_field_name("object").is_some() {
                return None;
            }
            let args = n
                .child_by_field_name("arguments")
                .map(named)
                .unwrap_or_default();
            Some(Call {
                name,
                args,
                closure: n.child_by_field_name("closure"),
                bare: false,
            })
        }
        "command_chain" => {
            let name = name_of(n.child_by_field_name("receiver")?, src)?;
            let mut c = n.walk();
            let mut args: Vec<Node> = n.children_by_field_name("argument", &mut c).collect();
            // a command chain's arguments are its only other children
            if named(n).len() != args.len() + 1 {
                return None;
            }
            let closure = args.last().copied().filter(|a| a.kind() == "closure");
            if closure.is_some() {
                args.pop();
            }
            Some(Call {
                name,
                args,
                closure,
                bare: false,
            })
        }
        _ => None,
    }
}

/// An identifier, or a string without interpolation, as a name.
fn name_of(n: Node, src: &str) -> Option<String> {
    match n.kind() {
        "identifier" => Some(text(n, src).into()),
        _ => literal(n, src),
    }
}

/// The text a string literal without interpolation stands for.
fn literal(n: Node, src: &str) -> Option<String> {
    if n.kind() != "string_literal" || {
        let mut c = n.walk();
        n.named_children(&mut c)
            .any(|k| k.kind().starts_with("gstring_"))
    } {
        return None;
    }
    let t = text(n, src);
    let q = ["'''", "\"\"\"", "'", "\"", "/"]
        .iter()
        .find(|q| t.starts_with(**q) && t.ends_with(**q) && t.len() >= 2 * q.len())?;
    let t = &t[q.len()..t.len() - q.len()];
    if *q == "/" {
        // a slashy string escapes only its own quote
        return Some(t.replace("\\/", "/"));
    }
    Some(unescape_java(t))
}

/// `t` with the escapes of a Groovy or Java string, or of a properties file, worked out. A `\`
/// before any other character is dropped, as in a properties file; Groovy has none such.
fn unescape_java(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    let mut rest = t;
    while let Some(at) = rest.find('\\') {
        out += &rest[..at];
        rest = &rest[at + 1..];
        let Some(c) = rest.chars().next() else { break };
        let mut used = c.len_utf8();
        match c {
            'n' => out.push('\n'),
            't' => out.push('\t'),
            'r' => out.push('\r'),
            'f' => out.push('\u{c}'),
            'b' => out.push('\u{8}'),
            // a line that goes on after the break
            '\n' => {}
            'u' => {
                let hex = rest.trim_start_matches('u');
                let code = hex.get(..4).and_then(|h| u32::from_str_radix(h, 16).ok());
                match code.and_then(char::from_u32) {
                    Some(x) => {
                        out.push(x);
                        used = rest.len() - hex.len() + 4;
                    }
                    None => out.push('u'),
                }
            }
            c => out.push(c),
        }
        rest = &rest[used..];
    }
    out + rest
}

fn value(n: Node, src: &str) -> Val {
    let code = || Val::Code(text(n, src).into());
    match n.kind() {
        "boolean_literal" | "number_literal" => Val::Lit(text(n, src).into()),
        // `'A,B,' + 'C'`, one literal over several lines
        "binary_expression" => {
            let mut parts = Vec::new();
            let mut left = n;
            while left.kind() == "binary_expression" {
                let plus = left
                    .child_by_field_name("operator")
                    .is_some_and(|o| o.kind() == "+");
                let right = left.child_by_field_name("right").filter(|_| plus);
                match (
                    right.and_then(|r| literal(r, src)),
                    left.child_by_field_name("left"),
                ) {
                    (Some(r), Some(l)) => {
                        parts.push(r);
                        left = l;
                    }
                    _ => return code(),
                }
            }
            match literal(left, src) {
                Some(first) => {
                    parts.push(first);
                    parts.reverse();
                    Val::Lit(parts.concat())
                }
                None => code(),
            }
        }
        _ => literal(n, src).map_or_else(code, Val::Lit),
    }
}

// A reader for CodeNarc's ruleset XML and nothing else: elements, attributes, comments,
// CDATA and processing instructions; text is skipped. No DTD, so no entities beyond XML's
// five and character references.

struct El {
    name: String,
    attrs: Vec<(String, String)>,
    kids: Vec<El>,
    line: usize,
}

impl El {
    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
    fn need(&self, name: &str) -> Result<&str, String> {
        self.attr(name)
            .ok_or_else(|| format!("line {}: <{}> without {name}", self.line, self.name))
    }
    fn expect(&self, name: &str) -> Result<(), String> {
        if self.name == name {
            Ok(())
        } else {
            Err(format!("line {}: unexpected <{}>", self.line, self.name))
        }
    }
}

struct Xml<'a> {
    s: &'a str,
    i: usize,
}

fn xml(s: &str) -> Result<El, String> {
    let mut x = Xml { s, i: 0 };
    x.misc()?;
    let root = x.element(0)?;
    x.misc()?;
    if x.i != s.len() {
        return Err(format!("line {}: text after the root element", x.line()));
    }
    Ok(root)
}

impl Xml<'_> {
    fn line(&self) -> usize {
        self.s[..self.i].matches('\n').count() + 1
    }
    fn rest(&self) -> &str {
        &self.s[self.i..]
    }
    fn err<T>(&self, what: &str) -> Result<T, String> {
        Err(format!("line {}: {what}", self.line()))
    }
    fn ws(&mut self) {
        let n = self.rest().len() - self.rest().trim_start().len();
        self.i += n;
    }
    /// Skips past `end`.
    fn past(&mut self, end: &str) -> Result<(), String> {
        match self.rest().find(end) {
            Some(k) => {
                self.i += k + end.len();
                Ok(())
            }
            None => self.err(&format!("no closing {end}")),
        }
    }
    /// Whitespace, comments and processing instructions; a DTD is refused.
    fn misc(&mut self) -> Result<(), String> {
        loop {
            self.ws();
            if self.rest().starts_with("<!--") {
                self.past("-->")?;
            } else if self.rest().starts_with("<?") {
                self.past("?>")?;
            } else if self.rest().starts_with("<!") {
                return self.err("DTDs and declarations are not supported");
            } else {
                return Ok(());
            }
        }
    }
    fn name(&mut self) -> Result<String, String> {
        let n = self
            .rest()
            .find(|c: char| !(c.is_ascii_alphanumeric() || "-_.:".contains(c)))
            .unwrap_or(self.rest().len());
        if n == 0 {
            return self.err("expected a name");
        }
        let name = self.rest()[..n].to_string();
        self.i += n;
        Ok(name)
    }
    fn element(&mut self, depth: usize) -> Result<El, String> {
        if depth >= MAX_XML_DEPTH {
            return self.err(&format!("nested more than {MAX_XML_DEPTH} deep"));
        }
        let line = self.line();
        if !self.rest().starts_with('<') {
            return self.err("expected an element");
        }
        self.i += 1;
        let name = self.name()?;
        if name.contains(':') {
            return self.err(&format!("<{name}>: prefixed elements are not supported"));
        }
        let mut el = El {
            name,
            attrs: Vec::new(),
            kids: Vec::new(),
            line,
        };
        loop {
            self.ws();
            // the root is checked before anything inside it is read
            let end = self.rest().starts_with("/>") || self.rest().starts_with('>');
            if end && depth == 0 && (el.name != "ruleset" || el.attr("xmlns") != Some(NAMESPACE)) {
                return Err(format!(
                    "not a CodeNarc ruleset (a <ruleset> in the {NAMESPACE} namespace)"
                ));
            }
            if self.rest().starts_with("/>") {
                self.i += 2;
                return Ok(el);
            }
            if self.rest().starts_with('>') {
                self.i += 1;
                break;
            }
            let k = self.name()?;
            self.ws();
            if !self.rest().starts_with('=') {
                return self.err("expected `=`");
            }
            self.i += 1;
            self.ws();
            let q = match self.rest().chars().next() {
                Some(q @ ('"' | '\'')) => q,
                _ => return self.err("expected a quoted value"),
            };
            self.i += 1;
            let Some(end) = self.rest().find(q) else {
                return self.err("unterminated value");
            };
            let raw = &self.rest()[..end];
            if raw.contains('<') {
                return self.err("`<` in an attribute value");
            }
            let v = unescape(raw).map_err(|e| format!("line {}: {e}", self.line()))?;
            self.i += end + 1;
            if el.attrs.iter().any(|(a, _)| *a == k) {
                return self.err(&format!("attribute {k} twice"));
            }
            el.attrs.push((k, v));
        }
        loop {
            let text = self.rest().find('<').unwrap_or(self.rest().len());
            unescape(&self.rest()[..text]).map_err(|e| format!("line {}: {e}", self.line()))?;
            self.i += text;
            let r = self.rest();
            if r.is_empty() {
                return self.err(&format!("<{}> isn't closed", el.name));
            } else if r.starts_with("</") {
                self.i += 2;
                let close = self.name()?;
                self.ws();
                if close != el.name || !self.rest().starts_with('>') {
                    return self.err(&format!("expected </{}>", el.name));
                }
                self.i += 1;
                return Ok(el);
            } else if r.starts_with("<!--") {
                self.past("-->")?;
            } else if r.starts_with("<![CDATA[") {
                self.past("]]>")?;
            } else if r.starts_with("<?") {
                self.past("?>")?;
            } else if r.starts_with("<!") {
                return self.err("declarations are not supported");
            } else {
                let kid = self.element(depth + 1)?;
                el.kids.push(kid);
            }
        }
    }
}

/// XML's five entities and character references; anything else would need a DTD.
fn unescape(s: &str) -> Result<String, String> {
    let mut o = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(k) = rest.find('&') {
        o += &rest[..k];
        rest = &rest[k + 1..];
        let end = rest.find(';').ok_or("`&` without `;`")?;
        let ent = &rest[..end];
        let c = match ent {
            "lt" => '<',
            "gt" => '>',
            "amp" => '&',
            "quot" => '"',
            "apos" => '\'',
            _ => {
                let n = if let Some(h) = ent.strip_prefix("#x") {
                    u32::from_str_radix(h, 16).ok()
                } else if let Some(d) = ent.strip_prefix('#') {
                    d.parse().ok()
                } else {
                    None
                };
                // XML allows no other control characters
                n.and_then(char::from_u32)
                    .filter(|c| !c.is_control() || matches!(c, '\t' | '\n' | '\r'))
                    .ok_or_else(|| format!("entity &{ent}; isn't supported (no DTDs)"))?
            }
        };
        o.push(c);
        rest = &rest[end + 1..];
    }
    Ok(o + rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);
    impl Dir {
        fn new(name: &str) -> Dir {
            let p = std::env::temp_dir()
                .join(format!("groovyfmt-codenarc-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Dir(p)
        }
        fn write(&self, rel: &str, text: &str) -> PathBuf {
            let p = self.0.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, text).unwrap();
            p
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn states(files: &[PathBuf]) -> (BTreeMap<String, bool>, Import) {
        let im = import(files).unwrap();
        let s = im
            .states()
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect();
        (s, im)
    }

    const NS: &str = "<ruleset xmlns=\"http://codenarc.org/ruleset/1.0\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">";

    #[test]
    fn data_tables_are_sorted_and_consistent() {
        assert!(RULES.windows(2).all(|w| w[0].0 < w[1].0));
        assert!(RULES.len() > 400);
        for (_, members) in RULESETS {
            assert!(members.iter().all(|(n, _)| known(n)), "unknown member");
        }
        for (_, ext, rs) in PRESETS {
            assert!(rs.iter().all(|(n, _)| known(n)));
            assert!(ext.iter().all(|e| PRESETS.iter().any(|(p, _, _)| p == e)));
        }
        for (n, _) in FORMATTER {
            assert!(known(n), "{n}");
        }
        assert!(known(COVERAGE) && !ours(COVERAGE));
        for (n, other) in OTHER_NAMES {
            assert!(known(n) && !known(other) && ours(n) && theirs(other) == *n);
            assert!(crate::lint::RULES.iter().all(|r| r.name != *n), "{n}");
        }
        // every general groovyfmt rule named after CodeNarc is a CodeNarc rule
        for r in crate::lint::RULES {
            let ours = ["Jenkins", "Gradle", "Spock"]
                .iter()
                .any(|p| r.name.starts_with(p) && r.name != "SpockIgnoreRestUsed")
                || matches!(
                    r.name,
                    "UnusedSuppression"
                        | "DateFormatWeekYear"
                        | "Groovy24EmptyElement"
                        | "StringLeftShiftDiscarded"
                        | "NegatedInCheck"
                        | "VoidMethodReturnsValue"
                        | "UnescapedDollar"
                        | "UnintendedRegexPattern"
                        | "ContradictoryComparison"
                        | "ImpossibleSizeCheck"
                        | "CaseConvertedComparison"
                        | "StringFormatArguments"
                        | "ModifiedWhileIterating"
                        | "DuplicateCondition"
                        | "AssertMessageAsCondition"
                        | "LocalVariableCalled"
                );
            assert_eq!(known(r.name), !ours, "{}", r.name);
        }
    }

    #[test]
    fn a_rule_with_another_name() {
        let d = Dir::new("names");
        let toml = |rules: &str| {
            let f = d.write(".groovylintrc.json", &format!("{{\"rules\": {{{rules}}}}}"));
            import(&[f]).unwrap()
        };
        let line = "SpockUnassertedCondition = ";
        // the severity npm-groovy-lint shows for it, or the one it has there
        for (to, out) in [
            ("\"warning\"", "true"),
            ("\"error\"", "\"error\""),
            ("{\"enabled\": true}", "\"info\""),
            (
                "{\"severity\": \"warning\", \"applyToClassNames\": \"A*\"}",
                "{ applyToClassNames = \"A*\" }",
            ),
        ] {
            let im = toml(&format!("\"spock.SpockMissingAssert\": {to}"));
            let t = im.toml();
            let there = format!("\n{line}{out} # SpockMissingAssert in CodeNarc\n");
            assert!(t.contains(&there), "{t}");
            assert!(!t.contains("no groovyfmt equivalent"), "{t}");
            assert_eq!(im.unused(), None);
            crate::config::Config::parse(&t).unwrap();
        }
        let yaml = d.write(
            ".groovylintrc.yml",
            "rules:\n  spock.SpockMissingAssert:\n    severity: error\n",
        );
        let t = import(&[yaml]).unwrap().toml();
        let there = format!("\n{line}\"error\" # SpockMissingAssert in CodeNarc\n");
        assert!(t.contains(&there), "{t}");
        // off, or not there: groovyfmt's own rules keep their defaults
        for rules in ["\"SpockMissingAssert\": \"off\"", "\"DeadCode\": \"error\""] {
            assert!(!toml(rules).toml().contains(line));
        }
    }

    #[test]
    fn why_a_rule_is_not_carried_over() {
        let typed = [
            "ClassNotSerializable",
            "CpsCallFromNonCpsMethod",
            "ExpressionInCpsMethodNotSerializable",
            "ForbiddenCallInCpsMethod",
            "ParameterOrReturnTypeNotSerializable",
        ];
        let d = Dir::new("why");
        let rules: Vec<String> = (typed.iter().chain(&[COVERAGE, "OneTopLevelClass"]))
            .map(|r| format!("\"{r}\": \"error\""))
            .collect();
        let f = d.write(
            ".groovylintrc.json",
            &format!("{{\"rules\": {{{}}}}}", rules.join(", ")),
        );
        let im = import(&[f]).unwrap();
        let t = im.toml().replace("\n#   ", " ");
        for (why, names) in [
            ("no groovyfmt equivalent yet (1):", "OneTopLevelClass"),
            (
                "needs a report on test coverage, which groovyfmt doesn't read (1):",
                COVERAGE,
            ),
            (
                "needs type information (CodeNarc compiles the code for it), out of scope (5):",
                &typed.join(", "),
            ),
        ] {
            assert!(t.contains(&format!("{why} {names}")), "{t}");
        }
        assert_eq!(im.unused().as_deref(), Some("7 of its rules not used"));
    }

    #[test]
    fn xml_ruleset_refs_excludes_and_configs() {
        let d = Dir::new("xml");
        let f = d.write(
            "codenarc.xml",
            &format!(
                "<?xml version=\"1.0\"?>\n<!-- a comment -->\n{NS}\n<description><![CDATA[x < y]]> &amp; more</description>\n\
                 <ruleset-ref path='rulesets/basic.xml'>\n<exclude name='Empty*Block'/>\n\
                 <rule-config name='DeadCode'><property name='priority' value='1'/></rule-config>\n\
                 <rule-config name='ComparisonWithSelf'><property name='enabled' value='false'/></rule-config>\n\
                 </ruleset-ref>\n<ruleset-ref path='rulesets/imports.xml'><include name='UnusedImport,DuplicateImport'/></ruleset-ref>\n\
                 <rule class='org.codenarc.rule.unnecessary.UnnecessaryGStringRule'><property name='enabled' value='true'/></rule>\n\
                 <rule class='com.example.MyRule'/>\n</ruleset>\n"
            ),
        );
        let (s, im) = states(&[f]);
        assert!(s["DeadCode"]);
        assert!(!s["EmptyCatchBlock"]);
        assert!(!s["EmptyFinallyBlock"]);
        assert!(
            s["EmptyIfStatement"],
            "EmptyIfStatement doesn't match Empty*Block"
        );
        assert!(!s["ComparisonWithSelf"]);
        assert!(s["UnusedImport"]);
        assert!(!s["UnnecessaryGroovyImport"]);
        assert!(s["UnnecessaryGString"]);
        let t = im.toml();
        // CodeNarc's priority 1 is an error, and isn't a property that was dropped
        assert!(t.contains("\nDeadCode = \"error\"\n"), "{t}");
        assert!(!t.contains("DeadCode.priority"), "{t}");
        assert!(t.contains("\nUnnecessaryGroovyImport = false\n"), "{t}");
        assert!(t.contains("\nEmptyCatchBlock = false\n"), "{t}");
        assert!(t.contains("com.example.MyRule\">: a custom rule"), "{t}");
        // basic's rules groovyfmt lacks
        assert!(t.contains("ExplicitGarbageCollection"), "{t}");
        assert!(!t.contains("JenkinsMissingSection"), "{t}");
        assert!(
            im.details()
                .contains("rule EmptyCatchBlock off: excluded at ")
        );
    }

    #[test]
    fn xml_rejects_what_it_does_not_understand() {
        let d = Dir::new("xmlbad");
        let cases = [
            ("<!DOCTYPE r [<!ENTITY a \"aaaa\">]>\n<ruleset/>", "DTDs"),
            (
                &format!("{NS}<ruleset-ref path='&a;'/></ruleset>"),
                "entity &a;",
            ),
            (
                &format!("{NS}<ruleset-ref path='&#0;'/></ruleset>"),
                "entity &#0;",
            ),
            (
                "<ruleset><ruleset-ref path='rulesets/basic.xml'/></ruleset>",
                "namespace",
            ),
            (&format!("{NS}<rules/></ruleset>"), "unexpected <rules>"),
            (&format!("{NS}<ruleset-ref/></ruleset>"), "without path"),
            (&format!("{NS}<ruleset-ref path='a'>"), "isn't closed"),
            (&format!("{NS}<a:b/></ruleset>"), "prefixed"),
            (&format!("{NS}</rulesetx>"), "expected </ruleset>"),
            (
                "<x xmlns=\"http://codenarc.org/ruleset/1.0\"/>",
                "not a CodeNarc ruleset",
            ),
            (&format!("{NS}</ruleset><ruleset/>"), "after the root"),
        ];
        for (src, want) in cases {
            let f = d.write("c.xml", src);
            let e = import(&[f]).err().unwrap_or_default();
            assert!(e.contains(want), "{src}: {e}");
        }
        // deep nesting stops at the cap, without recursion trouble
        let deep = format!(
            "{NS}{}{}</ruleset>",
            "<description>".repeat(10_000),
            "</description>".repeat(10_000)
        );
        let f = d.write("c.xml", &deep);
        assert!(import(&[f]).err().unwrap().contains("nested more than"));
        // too large
        let f = d.write(
            "c.xml",
            &format!("{NS}<!--{}--></ruleset>", "x".repeat(MAX_BYTES as usize)),
        );
        assert!(import(&[f]).err().unwrap().contains("larger than"));
    }

    #[test]
    fn refs_stay_inside_the_input_directory() {
        let d = Dir::new("refs");
        d.write(
            "secret.xml",
            &format!("{NS}<ruleset-ref path='rulesets/basic.xml'/></ruleset>"),
        );
        d.write(
            "cfg/codenarc/base.groovy",
            "ruleset {\n    ruleset('rulesets/imports.xml')\n}\n",
        );
        let f = d.write(
            "cfg/codenarc/main.groovy",
            "ruleset {\n    ruleset('../../secret.xml')\n    ruleset('file:cfg/codenarc/base.groovy') {\n        exclude 'UnusedImport'\n    }\n    ruleset('http://example.com/r.xml')\n    ruleset('/etc/r.xml')\n    ruleset('main.groovy')\n    ruleset('nope.xml')\n}\n",
        );
        let (s, im) = states(&[f]);
        let t = im.toml();
        assert!(
            !s.contains_key("DeadCode"),
            "read a file outside the directory: {t}"
        );
        assert!(
            t.contains("../../secret.xml: not read, it is outside"),
            "{t}"
        );
        assert!(!s["UnusedImport"]);
        assert!(s["DuplicateImport"]);
        assert!(
            t.contains("http://example.com/r.xml: not read, only local files are"),
            "{t}"
        );
        assert!(t.contains("/etc/r.xml: not read, an absolute path"), "{t}");
        assert!(
            t.contains("main.groovy: a ruleset that references itself"),
            "{t}"
        );
        assert!(t.contains("nope.xml: not found"), "{t}");
        // a symlink out of the directory is outside too
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(d.0.join("secret.xml"), d.0.join("cfg/codenarc/link.xml"))
                .unwrap();
            let f = d.write(
                "cfg/codenarc/l.groovy",
                "ruleset {\n    ruleset('link.xml')\n}\n",
            );
            let (s, im) = states(&[f]);
            assert!(!s.contains_key("DeadCode"));
            assert!(im.toml().contains("link.xml: not read, it is outside"));
        }
    }

    #[test]
    fn dsl_declarative_forms() {
        let d = Dir::new("dsl");
        let f = d.write(
            "rules.groovy",
            "import foo.Bar\n// a comment\nruleset {\n    description 'mine'\n    ruleset('rulesets/basic.xml') {\n        exclude 'EmptyCatchBlock'\n        'DeadCode' {\n            priority = 1\n            enabled = false\n        }\n        ComparisonWithSelf(enabled: false)\n        EmptyIfStatement enabled: false\n        UnnecessaryGString\n        AbstractClassName { doNotApplyToClassNames = 'A, B' }\n        println 'hi'\n    }\n    UnusedImport\n    LineLength { length = 120 }\n    Indentation(spacesPerIndentLevel: 2)\n    TrailingWhitespace\n    rule(com.example.MyRule)\n    NoSuchRule\n    DuplicateImport { enabled = flag }\n}\nprintln 'x'\n",
        );
        let (s, im) = states(&[f]);
        let t = im.toml();
        assert!(!s["EmptyCatchBlock"]);
        assert!(!s["DeadCode"]);
        assert!(!s["ComparisonWithSelf"]);
        assert!(!s["EmptyIfStatement"]);
        assert!(
            s["UnnecessaryGString"],
            "a bare name in a ruleset adds the rule"
        );
        assert!(s["UnusedImport"]);
        assert!(s["DuplicateImport"]);
        assert!(t.contains("println 'hi'"), "{t}");
        assert!(t.contains("println 'x'"), "{t}");
        assert!(t.contains("rule(com.example.MyRule): a custom rule"), "{t}");
        assert!(t.contains("NoSuchRule: not a CodeNarc"), "{t}");
        assert!(
            t.contains("DuplicateImport.enabled = flag: not a literal"),
            "{t}"
        );
        assert!(t.contains("\nindent = 2\n"), "{t}");
        assert!(
            t.contains("TrailingWhitespace: trailing whitespace is always removed"),
            "{t}"
        );
        assert!(t.contains("LineLength"), "{t}");
        // a property of a rule that isn't carried over isn't listed
        assert!(!t.contains("doNotApplyToClassNames"), "{t}");
        // the output is a valid config
        let cfg = crate::config::Config::parse(&t).unwrap();
        assert!(!cfg.rule_enabled("DeadCode"));
        assert!(cfg.rule_enabled("UnnecessaryGString"));
    }

    #[test]
    fn dsl_that_is_not_a_ruleset_is_an_error() {
        let d = Dir::new("dslbad");
        let f = d.write("a.groovy", "println 'x'\n");
        assert!(
            import(&[f])
                .err()
                .unwrap()
                .contains("no `ruleset { }` block")
        );
        let f = d.write("b.groovy", "ruleset {\n    ruleset('x'\n}\n");
        assert!(import(&[f]).err().unwrap().contains("doesn't parse"));
    }

    #[test]
    fn groovylintrc_extends_and_rules() {
        let d = Dir::new("ngl");
        let f = d.write(
            ".groovylintrc.json",
            "{\n  // comment\n  \"extends\": \"recommended\",\n  \"rules\": {\n    \"basic.DeadCode\": \"off\",\n    \"EmptyCatchBlock\": {\"enabled\": false},\n    \"UnusedVariable\": {\"severity\": \"off\"},\n    \"UnusedImport\": {\"disabled\": true},\n    \"formatting.Indentation\": {\"spacesPerIndentLevel\": 2, \"severity\": \"info\"},\n    \"unnecessary.UnnecessaryGString\": \"warning\",\n    \"NoSuch\": {}\n  },\n  \"env\": {}\n}\n",
        );
        let (s, im) = states(&[f]);
        let t = im.toml();
        assert!(!s["DeadCode"]);
        assert!(!s["EmptyCatchBlock"]);
        assert!(!s["UnusedVariable"]);
        assert!(!s["UnusedImport"]);
        assert!(s["UnnecessaryGString"]);
        assert!(s["EmptyIfStatement"], "from recommended");
        assert!(
            t.contains("\nUnnecessaryGString = true\n"),
            "a warning: {t}"
        );
        assert!(t.contains("\nindent = 2\n"), "{t}");
        assert!(t.contains("rules.NoSuch: not a CodeNarc"), "{t}");
        assert!(t.contains("env: not about rules"), "{t}");
        // jenkinsfile extends recommended and turns rules off
        let f = d.write(
            "j/.groovylintrc.json",
            "{\"extends\": [\"recommended-jenkinsfile\"]}",
        );
        let (s, _) = states(&[f]);
        assert!(!s["VariableName"]);
        assert!(s["DeadCode"]);
    }

    #[test]
    fn json_lists_as_option_values() {
        let d = Dir::new("lists");
        let f = d.write(
            ".groovylintrc.json",
            r#"{"rules": {"DuplicateNumberLiteral": {"ignoreNumbers": [0, 1, -1]},
                "UnusedVariable": {"ignoreVariableNames": ["tmp*", "x"]}, "DeadCode": {"doNotApplyToClassNames": []},
                "DuplicateStringLiteral": {"ignoreStrings": ["a, b", "c"]}, "LineLength": {"length": [120]},
                "MethodName": {"regex": ["a", "b"]},
                "JUnitTestMethodWithoutAssert": {"assertMethodPatterns": ["check.*", "is[AB]"]}, "UnusedImport": {"applyToFileNames": [["a"]]}}}"#,
        );
        let t = import(&[f]).unwrap().toml();
        for want in [
            "DuplicateNumberLiteral = { ignoreNumbers = \"0,1,-1\" }",
            "UnusedVariable = { ignoreVariableNames = \"tmp*,x\" }",
            "JUnitTestMethodWithoutAssert = { assertMethodPatterns = \"check.*,is[AB]\" }",
            "DeadCode = { doNotApplyToClassNames = \"\" }",
            // one text holding a comma, a number, a pattern and a list in a list aren't lists
            "DuplicateStringLiteral = true",
            "LineLength = true",
            "MethodName = true",
            "UnusedImport = \"info\"",
        ] {
            assert!(t.contains(&format!("\n{want}\n")), "{want}: {t}");
        }
        assert_eq!(t.matches(": not a plain value").count(), 4, "{t}");
        crate::config::Config::parse(&t).unwrap();
    }

    #[test]
    fn severities_and_priorities_are_carried_over() {
        let d = Dir::new("sev");
        let lint = |name: &str, text: &str| {
            let im = import(&[d.write(name, text)]).unwrap();
            (im.toml(), im.details())
        };
        // the preset's severity, a severity alone or as a property, and priority over severity
        let (t, v) = lint(
            "a/.groovylintrc.json",
            r#"{"extends": "recommended", "rules": {"UnusedImport": "error", "EmptyClass": "info",
                "EmptyIfStatement": {"severity": "error"}, "EmptyElseBlock": {"severity": "error", "priority": 3},
                "EmptyTryBlock": {"severity": "error", "enabled": false}, "DuplicateImport": "warning"}}"#,
        );
        for want in [
            "DeadCode = \"error\"",
            "UnusedImport = \"error\"",
            "EmptyIfStatement = \"error\"",
            "EmptyElseBlock = \"info\"",
            "EmptyTryBlock = false",
            "DuplicateImport = true",
            "EmptyFinallyBlock = true",
        ] {
            assert!(t.contains(&format!("\n{want}\n")), "{want}: {t}");
        }
        assert!(
            v.contains("rule DeadCode on (error): in preset recommended"),
            "{v}"
        );
        let cfg = crate::config::Config::parse(&t).unwrap();
        assert_eq!(cfg.severity("UnusedImport"), Some(Severity::Error));
        // a rule's own severity replaces the preset's, as npm-groovy-lint replaces the rule
        let (t, _) = lint(
            "b/.groovylintrc.json",
            r#"{"extends": "recommended", "rules": {"DeadCode": {}}}"#,
        );
        assert!(t.contains("\nDeadCode = true\n"), "{t}");
        // without a severity, the one npm-groovy-lint shows: the rule's own in CodeNarc
        let (t, _) = lint(
            "c/.groovylintrc.json",
            r#"{"extends": "all", "rules": {"UnnecessaryGString": "warning", "NoDef": {"severity": "error"},
                "UnusedImport": {}, "UnnecessarySemicolon": {"enabled": true}}}"#,
        );
        for want in [
            "UnnecessaryGString = true",
            "NoDef = \"error\"",
            "UnusedImport = \"info\"",
            "UnnecessarySemicolon = \"info\"",
            "ImportFromSamePackage = \"info\"",
            "DeadCode = true",
        ] {
            assert!(t.contains(&format!("\n{want}\n")), "{want}: {t}");
        }
        // also for a ruleset it names, but not where CodeNarc's own configuration is converted
        d.write("d/r.groovy", "ruleset { UnusedImport }\n");
        let (t, _) = lint(
            "d/.groovylintrc.json",
            r#"{"codenarcRulesets": "r.groovy"}"#,
        );
        assert!(t.contains("\nUnusedImport = \"info\"\n"), "{t}");
        let (t, _) = lint("d/r.groovy", "ruleset { UnusedImport }\n");
        assert!(t.contains("\nUnusedImport = true\n"), "{t}");

        // the DSL; two instances of a rule report the same places, so the higher counts
        let (t, _) = lint(
            "r.groovy",
            "ruleset {\n    DeadCode(priority: 1)\n    EmptyIfStatement { priority = 3 }\n    EmptyElseBlock { priority = 2 }\n    EmptyTryBlock { priority = 4 }\n    ruleset('rulesets/imports.xml') { UnusedImport { priority = 3 } }\n    UnusedImport { priority = 1 }\n    EmptyFinallyBlock { priority = 3 }\n    EmptyFinallyBlock\n}\n",
        );
        for want in [
            "DeadCode = \"error\"",
            "EmptyIfStatement = \"info\"",
            "EmptyElseBlock = true",
            "EmptyTryBlock = true",
            "UnusedImport = \"error\"",
            "EmptyFinallyBlock = true",
        ] {
            assert!(t.contains(&format!("\n{want}\n")), "{want}: {t}");
        }
        // a priority CodeNarc doesn't have is only reported
        assert!(t.contains("EmptyTryBlock.priority = 4"), "{t}");
        assert_eq!(t.matches(".priority").count(), 1, "{t}");
    }

    #[test]
    fn properties_adjust_the_rulesets() {
        let d = Dir::new("props");
        let x = d.write(
            "c.groovy",
            "ruleset {\n    ruleset('rulesets/basic.xml')\n}\n",
        );
        let p = d.write(
            "codenarc.properties",
            "# comment\nDeadCode.enabled=false\nEmptyCatchBlock.priority = 1\nUnusedImport.enabled=true\nDuplicateMapKey.doNotApplyToFileNames=a,\\\n  b\ncodenarc.other = x\n",
        );
        let (s, im) = states(&[p.clone(), x]);
        assert!(!s["DeadCode"]);
        assert!(!s.contains_key("UnusedImport"));
        let t = im.toml();
        assert!(t.contains("\nEmptyCatchBlock = \"error\"\n"), "{t}");
        assert!(t.contains("UnusedImport isn't in the rulesets"), "{t}");
        assert!(
            t.contains("\nDuplicateMapKey = { doNotApplyToFileNames = \"a,b\" }\n"),
            "{t}"
        );
        // alone, it sets only what it names
        let (s, im) = states(&[p]);
        assert_eq!(s.len(), 2, "{s:?}");
        let t = im.toml();
        assert!(
            t.contains("\nDeadCode = false\n") && t.contains("\nUnusedImport = true\n"),
            "{t}"
        );
        assert!(!t.contains("EmptyIfStatement"), "{t}");
        // which rules run isn't known, so their properties are only listed
        assert!(
            t.contains("#   DuplicateMapKey.doNotApplyToFileNames = a,b\n"),
            "{t}"
        );
        assert_eq!(
            unescape_java(r"^[A-Z][\$\\w]\t\u0041\q\uZZ"),
            "^[A-Z][$\\w]\tAquZZ"
        );
    }

    #[test]
    fn properties_become_options() {
        let d = Dir::new("options");
        let toml = |name: &str, text: &str| {
            let t = import(&[d.write(name, text)]).unwrap().toml();
            crate::config::Config::parse(&t).unwrap_or_else(|e| panic!("{e}: {t}"));
            t
        };
        let has = |t: &str, want: &str| assert!(t.contains(&format!("\n{want}\n")), "{want}: {t}");
        let t = toml(
            "c.groovy",
            r#"ruleset {
    ruleset('rulesets/unused.xml') {
        UnusedVariable { ignoreVariableNames = 'a,' + 'b*' }
        'UnusedPrivateField' doNotApplyToFileNames: '*Spec.groovy', priority: 1
    }
    EmptyCatchBlock { ignoreRegex = /ignored?|\w+Expected|a\/b/ }
    BuilderMethodWithSideEffects { methodNameRegex = '^create[\\w\$]*\'?' }
    CatchException { doNotApplyToFilesMatching = /.*(?<!Unit)Test\.groovy/ }
    CatchThrowable { doNotApplyToFilesMatching = TEST_FILES }
    CatchError { noSuchProperty = 1; doNotApplyToClassNames = 'A' }
    EmptyMethod { violationMessage = "two\nlines ##[x]" }
    EmptyClass { doNotApplyToClassNames = 'A' }
    EmptyClass { doNotApplyToClassNames = 'B' }
}
"#,
        );
        has(&t, "UnusedVariable = { ignoreVariableNames = \"a,b*\" }");
        has(
            &t,
            "UnusedPrivateField = { doNotApplyToFileNames = \"*Spec.groovy\", severity = \"error\" }",
        );
        has(
            &t,
            r"EmptyCatchBlock = { ignoreRegex = 'ignored?|\w+Expected|a/b' }",
        );
        has(
            &t,
            r#"BuilderMethodWithSideEffects = { methodNameRegex = "^create[\\w$]*'?" }"#,
        );
        has(&t, "CatchException = true");
        assert!(t.contains("Test\\.groovy: lookahead and lookbehind"), "{t}");
        has(&t, "CatchThrowable = true");
        assert!(t.contains("= TEST_FILES: not a plain value"), "{t}");
        has(&t, "CatchError = { doNotApplyToClassNames = \"A\" }");
        assert!(
            t.contains("CatchError.noSuchProperty = 1: groovyfmt has no such option"),
            "{t}"
        );
        has(
            &t,
            r#"EmptyMethod = { violationMessage = "two\nlines #\u0023[x]" }"#,
        );
        has(&t, "EmptyClass = { doNotApplyToClassNames = \"B\" }");
        assert!(t.contains("EmptyClass is set up in 2 ways"), "{t}");

        // rules that can have several settings keep each
        let t = toml(
            "d.groovy",
            r#"ruleset {
    IllegalRegex
    IllegalRegex { regex = /a\.b/; priority = 1 }
    IllegalRegex { regex = 'c'; violationMessage = 'no c' }
    IllegalRegex { regex = 'c'; violationMessage = 'no c' }
    IllegalString
    RequiredString { string = TEXT }
    LineLength
    LineLength { length = 160; applyToFileNames = '*Spec.groovy' }
    ClassSize { priority = 3 }
    MethodSize { maxLines = 9 }
    IllegalClassMember { allowedFieldModifiers = 'static final, private'; applyToClassNames = 'A' }
}
"#,
        );
        has(
            &t,
            "IllegalRegex = [\n    { regex = 'a\\.b', severity = \"error\" },\n    { regex = \"c\", violationMessage = \"no c\" },\n]",
        );
        has(
            &t,
            "LineLength = [\n    {},\n    { applyToFileNames = \"*Spec.groovy\", length = 160 },\n]",
        );
        has(&t, "IllegalString = true");
        has(&t, "RequiredString = true");
        has(&t, "ClassSize = \"info\"");
        has(&t, "MethodSize = { maxLines = 9 }");
        has(
            &t,
            "IllegalClassMember = { allowedFieldModifiers = \"static final, private\", applyToClassNames = \"A\" }",
        );
        assert!(!t.contains(" ways"), "{t}");

        let t = toml(
            "c.xml",
            &format!(
                "{NS}<ruleset-ref path='rulesets/basic.xml'><rule-config name='EmptyCatchBlock'><property name='ignoreRegex' value='a&lt;b|\\w'/></rule-config></ruleset-ref>\n<rule class='org.codenarc.rule.unused.UnusedVariableRule'><property name='applyToClassNames' value='A'/></rule></ruleset>"
            ),
        );
        has(&t, r"EmptyCatchBlock = { ignoreRegex = 'a<b|\w' }");
        has(&t, "UnusedVariable = { applyToClassNames = \"A\" }");

        // its preset's option, and one of the file's own
        let t = toml(
            ".groovylintrc.json",
            r#"{"extends": "recommended-jenkinsfile", "rules": {"exceptions.CatchException": {"severity": "info", "doNotApplyToFilesMatching": ".*\\.gradle"}}}"#,
        );
        has(&t, "UnusedVariable = { ignoreVariableNames = \"_\" }");
        has(
            &t,
            r#"CatchException = { doNotApplyToFilesMatching = '.*\.gradle', severity = "info" }"#,
        );
    }

    #[test]
    fn output_is_deterministic() {
        let d = Dir::new("det");
        let f = d.write("c.groovy", "ruleset {\n    ruleset('rulesets/formatting.xml')\n    ruleset('rulesets/naming.xml')\n    ruleset('rulesets/basic.xml')\n}\n");
        let a = import(std::slice::from_ref(&f)).unwrap().toml();
        let b = import(&[f]).unwrap().toml();
        assert_eq!(a, b);
        assert!(a.contains("\nnormalize_spacing = true\n"), "{a}");
    }

    #[test]
    fn a_map_entrys_colon_gets_the_spaces_the_source_asks_for() {
        let d = Dir::new("colon");
        for (options, name, left) in [
            ("", "none", 0),
            (r"characterAfterColonRegex = /\s/", "after", 0),
            (r"characterAfterColonRegex = / /", "after", 0),
            (r"characterBeforeColonRegex = /\s/", "before", 0),
            (
                "characterBeforeColonRegex = /\\s/\n characterAfterColonRegex = /\\s/",
                "both",
                0,
            ),
            // either will do: as without the rule
            (
                "characterBeforeColonRegex = /./\n characterAfterColonRegex = /.*/",
                "after",
                0,
            ),
            // neither is about spaces, or can be read
            (
                "characterBeforeColonRegex = /x/\n characterAfterColonRegex = X.y",
                "after",
                2,
            ),
        ] {
            let f = d.write(
                "c.groovy",
                &format!("ruleset {{\n    ruleset('rulesets/formatting.xml')\n    SpaceAroundMapEntryColon {{\n{options}\n    }}\n}}\n"),
            );
            let t = import(&[f]).unwrap().toml();
            let doc: toml::Table = t.parse().unwrap();
            assert_eq!(doc["normalize_spacing"].as_bool(), Some(true), "{t}");
            let colon = doc.get("map_entry_colon").and_then(|c| c.as_str());
            assert_eq!(colon.unwrap_or("after"), name, "{t}");
            assert_eq!(t.matches("ColonRegex").count(), left, "{t}");
        }
    }

    #[test]
    fn a_few_rules_on_spaces_only_suggest_the_setting() {
        let d = Dir::new("spaces");
        let of = |rules: &str| {
            let text = format!("{{\"extends\": \"format\", \"rules\": {{{rules}}}}}");
            import(&[d.write(".groovylintrc.json", &text)]).unwrap()
        };
        let has = |i: &Import, line: &str| i.toml().lines().any(|l| l == line);
        let all = of("");
        assert!(has(&all, "normalize_spacing = true"), "{}", all.toml());
        assert!(all.layout().unwrap().ends_with(" and 15 rules on spaces"));
        let most = of("\"SpaceInsideParentheses\": \"off\", \"SpaceAfterIf\": \"off\"");
        assert!(has(&most, "normalize_spacing = true"));
        // it would also put spaces around operators
        let few = of("\"SpaceAroundOperator\": \"off\", \"SpaceAroundMapEntryColon\": \"info\"");
        assert!(has(&few, "# normalize_spacing = true"), "{}", few.toml());
        assert!(has(&few, "# map_entry_colon = \"none\""), "{}", few.toml());
        assert!(!few.layout().unwrap().contains("spaces"));
        assert!(few.unused().unwrap().contains("15 of its rules"));
        assert!(
            !of("\"SpaceAroundOperator\": \"off\"")
                .toml()
                .contains("map_entry_colon")
        );
    }

    #[test]
    fn source_text_cannot_leave_its_comment() {
        let d = Dir::new("inject");
        let evil = "x\n[lint]\nEmptyCatchBlock = true\n::error::pwned\r##[group]g\"#";
        let esc = |s: &str| {
            s.replace('&', "&amp;")
                .replace('\n', "&#10;")
                .replace('\r', "&#13;")
                .replace('"', "&quot;")
        };
        let f = d.write(
            "c.xml",
            &format!(
                "{NS}<ruleset-ref path=\"{p}\"/>\n<ruleset-ref path='rulesets/basic.xml'><rule-config name='DeadCode'><property name='x' value=\"{p}\"/></rule-config></ruleset-ref>\n<rule class=\"org.codenarc.rule.{p}Rule\"/>\n<rule class=\"com.{p}\"/>\n</ruleset>\n",
                p = esc(evil)
            ),
        );
        let g = d.write(
            "d.groovy",
            &format!("ruleset {{\n    ruleset('''{evil}''')\n    DeadCode {{ x = '''{evil}''' }}\n    '''{evil}'''\n}}\n"),
        );
        let j = d.write(
            "e/.groovylintrc.json",
            "{\"rules\": {\"DeadCode\": {\"x\": \"a\\n::error::b\"}, \"a\\n[lint]\\nX = 1\": \"off\"}, \"k\\r::warning::\": 1}",
        );
        for file in [f, g, j] {
            let im = import(std::slice::from_ref(&file)).unwrap();
            for out in [im.toml(), im.details()] {
                for l in out.lines() {
                    assert!(!l.trim_start().starts_with("::"), "{l}");
                    assert!(!l.contains("##["), "{l}");
                    assert!(!l.contains('\r'), "{l:?}");
                }
            }
            let t = im.toml();
            // a TOML document whose only table is [lint], holding only groovyfmt's rule names
            let doc: toml::Table = t.parse().unwrap_or_else(|e| panic!("{e}\n{t}"));
            assert_eq!(doc.keys().collect::<Vec<_>>(), ["lint"], "{t}");
            let lint = doc["lint"].as_table().unwrap();
            assert!(!lint.is_empty() || !t.contains("\n[lint]\n"));
            for k in lint.keys() {
                assert!(crate::lint::RULES.iter().any(|r| r.name == k), "{k}");
            }
            assert_eq!(t.lines().filter(|l| l.starts_with('[')).count(), 1, "{t}");
            // the injected `EmptyCatchBlock = true` didn't take (c.xml includes basic, which has it)
            if !file.ends_with("c.xml") {
                let v = lint.get("EmptyCatchBlock").and_then(|v| v.as_bool());
                assert_ne!(v, Some(true), "{t}");
            }
        }
        // it stays text in a comment
        let t = import(&[d.0.join("d.groovy")]).unwrap().toml();
        assert!(t.contains("\\n[lint]\\nEmptyCatchBlock = true\\n"), "{t}");
    }

    #[test]
    fn repeated_and_fanned_out_references_are_read_once() {
        // `count` adds every file actually read to `bytes`, so bytes equal to the files
        // cached means each was read once: work is counted, not timed (#74)
        let size = |p: &Path| std::fs::metadata(p).unwrap().len();
        let cached = |im: &Import| im.cache.keys().map(|p| size(p)).sum::<u64>();
        let d = Dir::new("fanout");
        d.write(
            "one.groovy",
            "ruleset {\n    ruleset('rulesets/basic.xml')\n}\n",
        );
        let many = "    ruleset('one.groovy')\n".repeat(1_000);
        let f = d.write("many.groovy", &format!("ruleset {{\n{many}}}\n"));
        let im = import(&[f]).unwrap();
        assert_eq!(im.cache.len(), 2);
        assert_eq!(im.bytes, cached(&im));
        assert!(im.insts.len() <= 2 * RULES.len());
        assert!(im.states()["DeadCode"]);
        // each with a setting of its own: a bounded number is kept
        let own: String = (0..500)
            .map(|k| format!("    ruleset('one.groovy') {{ DeadCode {{ x = {k} }} }}\n"))
            .collect();
        let f = d.write("own.groovy", &format!("ruleset {{\n{own}}}\n"));
        let im = import(&[f]).unwrap();
        assert!(im.insts.len() <= 2 * RULES.len() + MAX_INSTANCES);
        // a diamond 30 levels deep, each level referencing the next twice: 2^30 paths
        for k in 0..30 {
            let next = if k == 29 {
                "rulesets/imports.xml".to_string()
            } else {
                format!("l{}.groovy", k + 1)
            };
            d.write(
                &format!("l{k}.groovy"),
                &format!("ruleset {{\n    ruleset('{next}')\n    ruleset('{next}') {{ exclude 'UnusedImport' }}\n}}\n"),
            );
        }
        let im = import(&[d.0.join("l0.groovy")]).unwrap();
        // the chain stops at the reference depth limit, with a note
        assert_eq!(im.cache.len(), MAX_REFS);
        // plus the file past the limit, read for each of its two references and not cached
        let past = size(&d.0.join(format!("l{MAX_REFS}.groovy")));
        assert_eq!(im.bytes, cached(&im) + 2 * past);
        assert!(im.toml().contains("more than 8 deep"));
        // wide instead: 7 levels of 10 files, each referencing all 10 of the next level
        for k in 0..7 {
            for w in 0..10 {
                let body: String = if k == 6 {
                    "    ruleset('rulesets/imports.xml')\n".into()
                } else {
                    (0..10)
                        .map(|x| format!("    ruleset('w{}_{x}.groovy')\n", k + 1))
                        .collect()
                };
                d.write(
                    &format!("w{k}_{w}.groovy"),
                    &format!("ruleset {{\n{body}}}\n"),
                );
            }
        }
        let im = import(&[d.0.join("w0_0.groovy")]).unwrap();
        assert_eq!(im.cache.len(), 61);
        assert_eq!(im.bytes, cached(&im));
        assert!(im.states()["UnusedImport"]);
        // the whole-import caps stop a configuration that needs more
        let refs = (0..MAX_FILES + 5)
            .map(|k| {
                d.write(&format!("cap/f{k}.groovy"), "ruleset {\n}\n");
                format!("    ruleset('f{k}.groovy')\n")
            })
            .collect::<String>();
        let f = d.write("cap/top.groovy", &format!("ruleset {{\n{refs}}}\n"));
        let e = import(&[f]).err().unwrap();
        assert!(e.contains(&format!("more than {MAX_FILES} files")), "{e}");
        // a reference counts what it copies: a file of 0.9 MB, 2,000 times
        let long = "x".repeat(15_000);
        let rule = format!(
            "<rule class=\"org.codenarc.rule.size.LineLengthRule\"><property name=\"ignoreLineRegex\" value=\"{long}N\"/></rule>"
        );
        let rules: String = (0..60).map(|k| rule.replace('N', &k.to_string())).collect();
        let xml = |inside: &str| format!("<ruleset xmlns=\"{NAMESPACE}\">{inside}</ruleset>");
        d.write("big.xml", &xml(&rules));
        let refs = "<ruleset-ref path=\"big.xml\"/>";
        let few = d.write("few.xml", &xml(&refs.repeat(10)));
        assert!(import(&[few]).is_ok());
        let many = d.write("many.xml", &xml(&refs.repeat(2_000)));
        let e = import(&[many]).err().unwrap();
        assert!(e.contains("with the rules they copy, take more"), "{e}");
        // so does each place it is looked for in
        let long = "y".repeat(1_500);
        let refs = |n: usize| -> String {
            (0..n)
                .map(|k| format!("<ruleset-ref path=\"{long}{k}.xml\"/>"))
                .collect()
        };
        d.write("1/2/3/far.xml", &xml(&refs(100)));
        let top = d.write("top.xml", &xml("<ruleset-ref path=\"1/2/3/far.xml\"/>"));
        let im = import(std::slice::from_ref(&top)).unwrap();
        assert!(im.looked.len() > 4 * 100);
        let size: usize = im.looked.keys().map(|p| p.as_os_str().len()).sum();
        assert!(im.copied > size as u64);
        for k in 0..5 {
            let refs = refs(600).replace("yyy", &format!("y{k}y"));
            d.write(&format!("1/2/3/{k}.xml"), &xml(&refs));
        }
        let all = (0..5).map(|k| format!("<ruleset-ref path=\"1/2/3/{k}.xml\"/>"));
        d.write("top.xml", &xml(&all.collect::<String>()));
        let e = import(&[top]).err().unwrap();
        assert!(e.contains("with the rules they copy, take more"), "{e}");
        let far = format!("<ruleset-ref path=\"{}\"/>", "z".repeat(MAX_PATH + 1));
        let im = import(&[d.write("path.xml", &xml(&far))]).unwrap();
        assert!(im.looked.is_empty() && im.toml().contains("a path of over 4096 bytes"));
    }

    #[test]
    fn refs_that_are_not_regular_files_are_not_opened() {
        let d = Dir::new("special");
        std::fs::create_dir_all(d.0.join("dir.xml")).unwrap();
        let f = d.write(
            "c.groovy",
            "ruleset {\n    ruleset('dir.xml')\n    ruleset('fifo.xml')\n}\n",
        );
        #[cfg(unix)]
        {
            let fifo = d.0.join("fifo.xml");
            let ok = std::process::Command::new("mkfifo").arg(&fifo).status();
            assert!(ok.is_ok_and(|s| s.success()));
        }
        // a FIFO would block the open forever; it is never opened
        let t = import(&[f]).unwrap().toml();
        assert!(t.contains("dir.xml: not found"), "{t}");
        #[cfg(unix)]
        assert!(t.contains("fifo.xml: not found"), "{t}");
        // named on the command line, they are refused too
        let e = import(&[d.0.join("dir.xml")]).err().unwrap();
        assert!(e.contains("not a regular file"), "{e}");
        #[cfg(unix)]
        {
            let e = import(&[d.0.join("fifo.xml")]).err().unwrap();
            assert!(e.contains("not a regular file"), "{e}");
        }
        // a cycle through two files stops
        d.write("a.groovy", "ruleset {\n    ruleset('b.groovy')\n}\n");
        d.write(
            "b.groovy",
            "ruleset {\n    ruleset('a.groovy')\n    ruleset('rulesets/imports.xml')\n}\n",
        );
        let im = import(&[d.0.join("a.groovy")]).unwrap();
        assert!(
            im.toml()
                .contains("references itself, directly or through others")
        );
        assert!(im.states()["UnusedImport"]);
    }

    #[test]
    fn wildcards() {
        assert!(matches("Empty*", "EmptyCatchBlock"));
        assert!(matches("A, Empty?atchBlock", "EmptyCatchBlock"));
        assert!(!matches("Empty", "EmptyCatchBlock"));
        assert!(matches("*", "X"));
        assert!(matches("*Block", "EmptyCatchBlock"));
        assert!(!matches("Empty*Block", "EmptyIfStatement"));
        assert!(matches("E*p*y*", "Empty"));
        // a pattern that would take exponential time with naive backtracking
        let name = "a".repeat(60);
        assert!(!matches(&format!("{}b", "*a".repeat(30)), &name));
    }
}
