//! `.groovyfmt.toml` / `groovyfmt.toml`. Each file is governed by the nearest one found by
//! walking up from that file's own directory (for `--stdin-filepath`, from that path's
//! directory); a nested config replaces its parents' entirely, nothing is merged. A
//! directory is entered unless the config governing its parent excludes it. `--config`
//! replaces discovery for every file. See `Resolver`.
//!
//! ```toml
//! indent = 4                  # spaces per level, 1..=16
//! continuation_indent = 8     # arguments, literals, continued lines (default: indent)
//! use_tabs = false            # a tab per `indent` columns of leading indentation
//! indent_after_labels = false # indent Spock when:/then: blocks under their label
//! normalize_spacing = false   # also fix the spaces between tokens within a line
//! map_entry_colon = "after"   # and those around the `:` of a map entry: `key: value`
//! max_line_length = 120       # wrap longer lines where that is safe, 40..=400 (default: none)
//! exclude = ["generated/**"]  # globs relative to this file's directory
//! baseline = ".groovyfmt-baseline.json" # lint reports only what this file doesn't hold
//!
//! [lint]                      # rule name = on/off; omitted rules use their default
//! UnnecessaryGString = true
//! UnusedImport = false
//! DeadCode = "error"          # on, with a severity: "error", "warning" (true) or "info"
//! UnusedVariable = { ignoreVariableNames = "tmp*", severity = "info" } # with its options
//! extends = ["recommended", "gradle"] # start from these presets instead of the defaults
//! fail_on = "warning"         # exit 1 only from this severity up, or "none" (default: "info")
//! gradle_compile_replacement = "implementation" # or "api": lets --fix replace `compile`
//! ```

use crate::codenarc;
use crate::format::{MapColon, Style};
use crate::lint::options::{Options, repeats};
use crate::lint::pattern;
use crate::lint::{self, FailOn, PRESETS, RULES, Rule, Severity};
use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// `--strict`: a `[lint]` name groovyfmt doesn't know is an error, not a warning.
pub static STRICT: AtomicBool = AtomicBool::new(false);

/// The Levenshtein distance between `a` and `b`, by character.
fn edits(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut diag = row[0];
        row[0] = i + 1;
        for (j, &cb) in b.iter().enumerate() {
            let next = (diag + usize::from(ca != cb))
                .min(row[j] + 1)
                .min(row[j + 1] + 1);
            diag = row[j + 1];
            row[j + 1] = next;
        }
    }
    row[b.len()]
}

/// The first of `names` within two edits of `rule`, whatever its case and underscores:
/// `UNUSEDIMPORT` and `unused_import` are typos too.
pub fn near<'a>(rule: &str, mut names: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let norm = |s: &str| s.to_lowercase().replace('_', "");
    names.find(|n| edits(&norm(n), &norm(rule)) <= 2)
}

pub const FILE_NAMES: [&str; 2] = [".groovyfmt.toml", "groovyfmt.toml"];

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Config {
    pub style: Style,
    /// Explicit rule settings from the file; rules not listed are as `extends` says.
    /// `None` is off.
    pub rules: BTreeMap<String, Option<Severity>>,
    /// What the file tells the rules besides that.
    pub options: Options,
    /// The presets a rule not in `rules` is on in, if the file names any; without the key,
    /// `recommended`.
    pub extends: Option<Vec<String>>,
    /// The lowest severity that fails the run, if the file sets one.
    pub fail_on: Option<FailOn>,
    /// Glob patterns of files and directories to skip, relative to `root`.
    pub exclude: Vec<String>,
    /// The config file's directory, absolute; set by `load`.
    pub root: PathBuf,
    /// The file this was loaded from, as given to `load`; `None` for the defaults.
    pub file: Option<PathBuf>,
    /// The lint baseline, relative to `root` until `load` makes it absolute.
    pub baseline: Option<PathBuf>,
    /// What `--fix` replaces a removed `compile` dependency with, `implementation` or
    /// `api`; without it, that report isn't fixed (only the build's author knows which).
    pub gradle_compile_replacement: Option<String>,
    /// What a run says of a configuration for npm-groovy-lint: what it leaves out of `file`,
    /// or, without a `file`, that there is one it doesn't read.
    pub notice: Option<String>,
    /// What a run that lints says of the rules on layout that `file`, a configuration for
    /// npm-groovy-lint, turns on: the formatter covers them, so no report would tell.
    pub layout: Option<String>,
}

impl Config {
    pub fn rule_enabled(&self, rule: &str) -> bool {
        self.severity(rule).is_some()
    }

    /// `rule_enabled` for a rule of the table, without a search for it.
    pub(crate) fn on(&self, rule: &Rule) -> bool {
        match self.rules.get(rule.name) {
            Some(set) => set.is_some(),
            None => self.preset_with(rule).is_some(),
        }
    }

    /// The severity of `rule`'s violations; `None` when it is off.
    pub fn severity(&self, rule: &str) -> Option<Severity> {
        self.rules
            .get(rule)
            .copied()
            .unwrap_or_else(|| self.preset_of(rule).map(|_| Severity::Warning))
    }

    /// The first preset in play that holds `rule`.
    fn preset_of(&self, rule: &str) -> Option<&str> {
        self.preset_with(RULES.iter().find(|r| r.name == rule)?)
    }

    fn preset_with(&self, rule: &Rule) -> Option<&str> {
        match &self.extends {
            None => rule.default.then_some("recommended"),
            Some(ps) => ps
                .iter()
                .map(String::as_str)
                .find(|p| lint::in_preset(p, rule)),
        }
    }

    /// What decides `rule`'s state, for `--rules`; `None` where the file says nothing about it.
    pub fn source(&self, rule: &str) -> Option<String> {
        if self.rules.contains_key(rule) {
            return Some("config".into());
        }
        self.extends.as_ref()?;
        Some(match self.preset_of(rule) {
            Some(p) => format!("preset {p}"),
            None => "in no preset used".into(),
        })
    }

    pub fn parse(text: &str) -> Result<Config, String> {
        Config::parse_noting(text).map(|(cfg, _)| cfg)
    }

    /// `parse`, and the `[lint]` names it ignored: not a rule this version knows, nor
    /// within two edits of one (a likely typo, an error). A newer groovyfmt's rule shouldn't
    /// break an older binary reading the same config, unless `STRICT`.
    fn parse_noting(text: &str) -> Result<(Config, Vec<String>), String> {
        let mut ignored = Vec::new();
        let table: toml::Table = text.parse().map_err(|e: toml::de::Error| {
            let Some(span) = e.span() else {
                return e.message().to_string();
            };
            let line = 1 + text
                .bytes()
                .take(span.start)
                .filter(|&b| b == b'\n')
                .count();
            format!("line {line}: {}", e.message())
        })?;
        let mut cfg = Config::default();
        for (key, value) in &table {
            match (key.as_str(), value) {
                ("indent", toml::Value::Integer(n)) if (1..=16).contains(n) => {
                    cfg.style.indent = *n as usize
                }
                ("indent", _) => return Err("`indent` must be an integer from 1 to 16".into()),
                ("continuation_indent", toml::Value::Integer(n)) if (1..=16).contains(n) => {
                    cfg.style.continuation = Some(*n as usize)
                }
                ("continuation_indent", _) => {
                    return Err("`continuation_indent` must be an integer from 1 to 16".into());
                }
                ("indent_after_labels", toml::Value::Boolean(b)) => {
                    cfg.style.indent_after_labels = *b
                }
                ("indent_after_labels", _) => {
                    return Err("`indent_after_labels` must be true or false".into());
                }
                ("use_tabs", toml::Value::Boolean(b)) => cfg.style.use_tabs = *b,
                ("use_tabs", _) => return Err("`use_tabs` must be true or false".into()),
                ("normalize_spacing", toml::Value::Boolean(b)) => cfg.style.normalize_spacing = *b,
                ("normalize_spacing", _) => {
                    return Err("`normalize_spacing` must be true or false".into());
                }
                ("map_entry_colon", v) => {
                    cfg.style.map_entry_colon = v.as_str().and_then(MapColon::from_name).ok_or(
                        "`map_entry_colon` must be \"after\", \"before\", \"both\" or \"none\"",
                    )?
                }
                ("max_line_length", toml::Value::Integer(n))
                    if usize::try_from(*n).is_ok_and(|n| crate::wrap::WIDTHS.contains(&n)) =>
                {
                    cfg.style.max_line_length = Some(*n as usize)
                }
                ("max_line_length", _) => {
                    return Err("`max_line_length` must be an integer from 40 to 400".into());
                }
                ("lint", toml::Value::Table(rules)) => {
                    for (rule, on) in rules {
                        if rule == "gradle_compile_replacement" {
                            match on.as_str() {
                                Some(r @ ("implementation" | "api")) => {
                                    cfg.gradle_compile_replacement = Some(r.to_string())
                                }
                                _ => {
                                    return Err("`lint.gradle_compile_replacement` must be \"implementation\" or \"api\"".into());
                                }
                            }
                            continue;
                        }
                        if rule == "extends" {
                            let names = on.as_array().and_then(|a| {
                                a.iter()
                                    .map(|p| p.as_str().map(String::from))
                                    .collect::<Option<Vec<_>>>()
                            });
                            let names =
                                names.ok_or("`lint.extends` must be a list of preset names")?;
                            // always an error: without the preset, its rules would be off
                            if let Some(p) = names.iter().find(|p| !PRESETS.contains(&p.as_str())) {
                                return Err(format!(
                                    "unknown preset `{p}` in `lint.extends` (known: {})",
                                    PRESETS.join(", ")
                                ));
                            }
                            cfg.extends = Some(names);
                            continue;
                        }
                        if rule == "fail_on" {
                            let level = on.as_str().and_then(Severity::parse_fail_on);
                            cfg.fail_on = Some(level.ok_or(
                                "`lint.fail_on` must be \"error\", \"warning\", \"info\" or \"none\"",
                            )?);
                            continue;
                        }
                        let Some(known) = RULES.iter().find(|r| r.name == rule) else {
                            let names = RULES.iter().map(|r| r.name).chain([
                                "gradle_compile_replacement",
                                "fail_on",
                                "extends",
                            ]);
                            if let Some(near) = near(rule, names) {
                                return Err(format!(
                                    "unknown lint rule `{rule}` (did you mean `{near}`?)"
                                ));
                            }
                            if STRICT.load(Ordering::Relaxed) {
                                let known: Vec<_> = RULES.iter().map(|r| r.name).collect();
                                return Err(format!(
                                    "unknown lint rule `{rule}` (known: {})",
                                    known.join(", ")
                                ));
                            }
                            ignored.push(rule.clone());
                            continue;
                        };
                        let state = match on {
                            toml::Value::Table(to) => {
                                Some(Some(settings(known, to, &mut cfg.options)?))
                            }
                            // several settings of one rule, which has the highest severity
                            toml::Value::Array(all) if repeats(rule) => {
                                let mut severity = None;
                                for to in all {
                                    let to = to.as_table().ok_or_else(|| {
                                        format!("`lint.{rule}` must be a list of tables of options")
                                    })?;
                                    let mut read = |options: &mut Options| {
                                        severity =
                                            severity.max(Some(settings(known, to, options)?));
                                        Ok(())
                                    };
                                    if cfg.rules.contains_key(rule) {
                                        cfg.options.add(known, read)?;
                                    } else {
                                        read(&mut cfg.options)?;
                                        cfg.rules.insert(rule.clone(), None);
                                    }
                                }
                                Some(severity)
                            }
                            toml::Value::Boolean(on) => Some(on.then_some(Severity::Warning)),
                            toml::Value::String(s) => Severity::parse(s).map(Some),
                            _ => None,
                        };
                        let Some(state) = state else {
                            return Err(format!(
                                "`lint.{rule}` must be true, false, \"error\", \"warning\", \"info\" or a table of options"
                            ));
                        };
                        cfg.rules.insert(rule.clone(), state);
                    }
                }
                ("lint", _) => {
                    return Err("`lint` must be a table of rule = true, false or a severity".into());
                }
                ("exclude", toml::Value::Array(pats)) if pats.iter().all(|p| p.is_str()) => {
                    cfg.exclude = pats
                        .iter()
                        .filter_map(|p| p.as_str().map(String::from))
                        .collect()
                }
                ("exclude", _) => {
                    return Err("`exclude` must be a list of glob strings".into());
                }
                // a pull request can set this, so it may only name a file in the config's own
                // directory tree: relative, and no `..`
                ("baseline", toml::Value::String(f))
                    if !f.is_empty()
                        && Path::new(f).components().all(|c| {
                            matches!(
                                c,
                                std::path::Component::Normal(_) | std::path::Component::CurDir
                            )
                        }) =>
                {
                    cfg.baseline = Some(PathBuf::from(f))
                }
                ("baseline", _) => {
                    return Err(
                        "`baseline` must be a relative path inside the config's directory, without `..`"
                            .into(),
                    );
                }
                (other, _) => {
                    return Err(format!(
                        "unknown key `{other}` (expected `indent`, `continuation_indent`, `use_tabs`, `indent_after_labels`, `normalize_spacing`, `map_entry_colon`, `max_line_length`, `exclude`, `baseline` or `[lint]`)"
                    ));
                }
            }
        }
        if let Some(most) = cfg.style.max_line_length
            && cfg.rule_enabled("LineLength")
        {
            cfg.options.default_length(most, cfg.style.indent);
        }
        Ok((cfg, ignored))
    }

    /// The config file at `path`: groovyfmt's own, or by its name one for npm-groovy-lint,
    /// which is as if `--import-codenarc` had converted it.
    pub fn load(path: &Path) -> Result<Config, String> {
        Config::load_noting(path, &mut Vec::new())
    }

    /// `load`, and the other files it depends on, as they are now.
    fn load_noting(path: &Path, others: &mut Vec<Seen>) -> Result<Config, String> {
        let _hold = pattern::hold();
        let mut cfg = if codenarc::for_npm(path) {
            let mut im = codenarc::import(&[path.to_path_buf()])?;
            others.extend(im.looked.drain());
            let name = shown(path);
            // the text is made from the rules' own tables, so this is not the file's fault
            let mut cfg = Config::parse(&im.toml()).map_err(|e| format!("{name}: {e}"))?;
            if let Some(why) = im.lost().filter(|_| STRICT.load(Ordering::Relaxed)) {
                return Err(format!("{name}: rules are missing ({why})"));
            }
            let level = im.lost().map_or("", |_| "warning: ");
            cfg.notice = im.unused().map(|left| {
                let file = shell_word(&name);
                format!("{level}{name}: {left}; `groovyfmt --import-codenarc {file}` lists them")
            });
            cfg.layout = im.layout().map(|rules| {
                format!(
                    "{name} turns on {rules}. --lint doesn't report layout; `groovyfmt --check` fails on files that aren't formatted"
                )
            });
            cfg
        } else {
            Config::load_own(path)?
        };
        let abs = normalize(&std::env::current_dir().unwrap_or_default().join(path));
        cfg.root = abs.parent().map(Path::to_path_buf).unwrap_or_default();
        cfg.file = Some(path.to_path_buf());
        cfg.baseline = cfg.baseline.map(|b| cfg.root.join(b));
        Ok(cfg)
    }

    /// The defaults, for a configuration at `path` that isn't read, and why. With `--strict`
    /// that is an error.
    fn unread(path: &Path, why: &str) -> Result<Config, String> {
        let name = shown(path);
        let what = format!("{name} is not read, {why}");
        let instead = "Convert it once to .groovylintrc.json, or write a .groovyfmt.toml";
        if STRICT.load(Ordering::Relaxed) {
            return Err(format!("{what}. {instead}."));
        }
        Ok(Config {
            notice: Some(format!(
                "warning: {what}: the rules and the indentation are groovyfmt's defaults, not the project's. {instead} (an empty one keeps the defaults)."
            )),
            ..Config::default()
        })
    }

    /// The `.groovyfmt.toml` at `path`, of at most `MAX_FILE_BYTES`. An ignored
    /// `[lint]` name (`parse_noting`) is a warning on stderr, once per file and name.
    fn load_own(path: &Path) -> Result<Config, String> {
        let name = crate::display_path(path);
        let err = |e: &dyn std::fmt::Display| format!("{name}: {e}");
        // no regular-file check: `--config <(...)` is a FIFO; discovery takes only files
        let f = std::fs::File::open(path).map_err(|e| err(&e))?;
        let mut bytes = Vec::new();
        f.take(crate::MAX_FILE_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| err(&e))?;
        if bytes.len() as u64 > crate::MAX_FILE_BYTES {
            return Err(err(&"config file is too large (over 10 MB)"));
        }
        let text = String::from_utf8(bytes).map_err(|_| err(&"not UTF-8"))?;
        let (cfg, ignored) = Config::parse_noting(&text).map_err(|e| err(&e))?;
        // the LSP server reads the config again for each request: say it once
        static WARNED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
        let mut warned = WARNED.lock().unwrap_or_else(|e| e.into_inner());
        for rule in ignored {
            let w = format!(
                "groovyfmt: warning: {name}: unknown lint rule `{rule}` ignored (from a newer groovyfmt? --strict makes it an error)"
            );
            if !warned.contains(&w) {
                // the rule name is the repository's text
                eprintln!("{}", crate::printable(&w));
                warned.push(w);
            }
        }
        Ok(cfg)
    }

    /// Whether `path` (relative to the working directory, or absolute), or any directory
    /// between it and `root`, matches an `exclude` pattern. A path outside `root` never does.
    pub fn excluded(&self, path: &Path) -> bool {
        if self.exclude.is_empty() {
            return false;
        }
        let abs = normalize(&std::env::current_dir().unwrap_or_default().join(path));
        let Ok(rel) = abs.strip_prefix(&self.root) else {
            return false;
        };
        let segs: Vec<String> = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        let segs: Vec<&str> = segs.iter().map(String::as_str).collect();
        self.exclude.iter().any(|pat| {
            let pat: Vec<&str> = pat
                .split('/')
                .filter(|s| !s.is_empty() && *s != ".")
                .collect();
            (1..=segs.len()).any(|n| glob(&pat, &segs[..n]))
        })
    }
}

/// `name` as a word of a command to copy: a directory can have any name in a pull request.
pub fn shell_word(name: &str) -> String {
    let plain = |c: char| c.is_alphanumeric() || "_./-:".contains(c);
    if !name.starts_with('-') && name.chars().all(plain) {
        return name.into();
    }
    format!("'{}'", name.replace('\'', "'\\''"))
}

/// `path` as a notice names it: from the working directory if it is in there, as discovery's
/// are absolute.
fn shown(path: &Path) -> String {
    let cwd = std::env::current_dir().unwrap_or_default();
    crate::printable(&crate::display_path(path.strip_prefix(cwd).unwrap_or(path)))
}

/// Reads a table of options for `rule` into `options`, and says which severity it sets.
fn settings(rule: &Rule, to: &toml::Table, options: &mut Options) -> Result<Severity, String> {
    let mut severity = Severity::Warning;
    for (name, to) in to {
        if name == "severity" {
            let of = to.as_str().and_then(Severity::parse);
            severity = of.ok_or_else(|| {
                format!(
                    "`lint.{}.severity` must be \"error\", \"warning\" or \"info\"",
                    rule.name
                )
            })?;
        } else {
            options.set(rule, name, to)?;
        }
    }
    Ok(severity)
}

/// A config file found by discovery (not `--config`, the user's choice) that is a symlink
/// in a repository must point inside it: a pull request can commit the link, and a read
/// outside could show another file's content in a parse error. The repository is the
/// nearest directory above the link holding `.git` (`repository`). Outside git there is no
/// pull request, and no check (a home directory's config linked into a Nix store). As for
/// the baseline (`baseline::confined`).
fn linked_inside(file: &Path) -> Result<(), String> {
    if !std::fs::symlink_metadata(file).is_ok_and(|m| m.file_type().is_symlink()) {
        return Ok(());
    }
    let Some(root) = repository(file.parent().unwrap_or(file)) else {
        return Ok(());
    };
    let outside = || {
        format!(
            "{}: a config symlink must point inside the repository",
            crate::display_path(file)
        )
    };
    let real_root = std::fs::canonicalize(root).map_err(|_| outside())?;
    let real = std::fs::canonicalize(file).map_err(|_| outside())?;
    if real.starts_with(&real_root) {
        Ok(())
    } else {
        Err(outside())
    }
}

/// The repository holding `dir`: the nearest directory at or above it with `.git`; for a
/// submodule (a `.git` file whose `gitdir:` is in an enclosing repository's `modules`), the
/// enclosing repository, and so on outward. Not a dotfiles repository around the project:
/// it holds the project's directory, not its git directory.
fn repository(dir: &Path) -> Option<PathBuf> {
    let mut root = dir
        .ancestors()
        .find(|d| d.join(".git").exists())?
        .to_path_buf();
    loop {
        let Some(own) = git_dir(&root).filter(|_| root.join(".git").is_file()) else {
            return Some(root);
        };
        let outer = root.parent().and_then(|p| {
            p.ancestors()
                .find(|d| git_dir(d).is_some_and(|g| own.starts_with(g.join("modules"))))
        });
        match outer {
            Some(o) => root = o.to_path_buf(),
            None => return Some(root),
        }
    }
}

/// The git directory of the repository at `d`: `d/.git`, or where a `.git` file's
/// `gitdir:` points, lexically normalized.
fn git_dir(d: &Path) -> Option<PathBuf> {
    let git = d.join(".git");
    if git.is_dir() {
        return Some(normalize(&git));
    }
    let mut text = String::new();
    std::fs::File::open(&git)
        .ok()?
        .take(4096)
        .read_to_string(&mut text)
        .ok()?;
    let to = text.lines().next()?.strip_prefix("gitdir:")?.trim();
    Some(normalize(&d.join(to)))
}

/// `a/./b/../c` as `a/c`, without touching the file system (the path may not exist).
pub fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            c => out.push(c),
        }
    }
    out
}

/// Path segments against pattern segments: `**` matches any number of segments (including
/// none); within a segment `*` matches any run of characters and `?` one character.
/// The config can come from an untrusted pull request, so this must stay polynomial:
/// O(pattern × path) segment comparisons, however many `**` the pattern stacks.
fn glob(pat: &[&str], path: &[&str]) -> bool {
    wildcard(pat, path, |p| *p == "**", |p, s| segment(p, s))
}

/// `*` and `?` within one path segment.
fn segment(pat: &str, s: &str) -> bool {
    let (p, s): (Vec<char>, Vec<char>) = (pat.chars().collect(), s.chars().collect());
    wildcard(&p, &s, |c| *c == '*', |c, x| *c == '?' || c == x)
}

/// Wildcard match where `star` elements match any run of items and every other element
/// matches exactly one item (`one`). Greedy, backtracking only to the most recent star,
/// which is enough because a later star can absorb anything an earlier one could.
fn wildcard<P, S>(
    p: &[P],
    s: &[S],
    star: impl Fn(&P) -> bool,
    one: impl Fn(&P, &S) -> bool,
) -> bool {
    let (mut i, mut j, mut back, mut mark) = (0, 0, None, 0);
    while j < s.len() {
        if i < p.len() && star(&p[i]) {
            back = Some(i);
            mark = j;
            i += 1;
        } else if i < p.len() && one(&p[i], &s[j]) {
            i += 1;
            j += 1;
        } else if let Some(b) = back {
            i = b + 1;
            mark += 1;
            j = mark;
        } else {
            return false;
        }
    }
    p[i..].iter().all(star)
}

/// A file, and how it was when it was read: `None` where there was none.
type Seen = (PathBuf, Option<lint::Stamp>);

/// Configs that stay loaded from one `Resolver` to the next, or why they can't be, by path. Each
/// is loaded again when it, or a file it depends on, has changed.
#[derive(Default)]
pub struct Kept(HashMap<PathBuf, (Vec<Seen>, Loaded)>);

type Loaded = Result<Arc<Config>, String>;

/// The config governing each path, found once per directory: `fixed` for every path if
/// set, else the nearest config file at or above the path's directory, else the nearest one
/// for npm-groovy-lint (`codenarc::NPM_NAMES`), else the defaults.
/// `indent` (`--indent`) overrides whichever applies. Paths are resolved lexically against
/// the working directory, as typed, like `--stdin-filepath`.
pub struct Resolver {
    cwd: PathBuf,
    indent: Option<usize>,
    fixed: Option<Arc<Config>>,
    defaults: Arc<Config>,
    /// The nearest config file at or above each directory looked at.
    found: HashMap<PathBuf, Option<PathBuf>>,
    /// The same for the configurations of npm-groovy-lint.
    found_npm: HashMap<PathBuf, Option<PathBuf>>,
    /// Each config file read, by path.
    loaded: HashMap<PathBuf, Arc<Config>>,
    pub kept: Option<Kept>,
}

impl Resolver {
    pub fn new(fixed: Option<Config>, indent: Option<usize>) -> Resolver {
        let mut r = Resolver {
            cwd: std::env::current_dir().unwrap_or_default(),
            indent,
            fixed: None,
            defaults: Arc::default(),
            found: HashMap::new(),
            found_npm: HashMap::new(),
            loaded: HashMap::new(),
            kept: None,
        };
        r.fixed = fixed.map(|c| r.finish(c));
        r.defaults = r.finish(Config::default());
        r
    }

    /// The `--config` file's config, which governs every file.
    pub fn fixed(&self) -> Option<Config> {
        self.fixed.as_deref().cloned()
    }

    /// Whether `path` (named on the command line, or by `--stdin-filepath`) is excluded:
    /// by its own config, or by a config above it that would have pruned it in a walk from
    /// there. Each config decides down to the directory holding the next config below it,
    /// and the highest is asked first, so a config below an excluded directory is not read.
    pub fn excluded(&mut self, path: &Path) -> Result<bool, String> {
        if let Some(c) = &self.fixed {
            return Ok(c.excluded(path));
        }
        let abs = normalize(&self.cwd.join(path));
        // (config file, the deepest path it decides), nearest first
        let mut chain = Vec::new();
        let (mut dir, mut target) = (abs.parent().map(Path::to_path_buf), abs.clone());
        // one for npm-groovy-lint has no excludes
        while let Some(file) = dir.and_then(|d| self.find(&d)) {
            let root = file.parent().map(Path::to_path_buf).unwrap_or_default();
            dir = root.parent().map(Path::to_path_buf);
            chain.push((file, std::mem::replace(&mut target, root)));
        }
        for (i, (file, target)) in chain.iter().enumerate().rev() {
            // a config above the one governing `path` is read only for its excludes: one
            // whose symlink leads out of its repository (a dotfiles repository's link into a
            // Nix store) is passed over, as it governs nothing here
            if i > 0 && linked_inside(file).is_err() {
                continue;
            }
            if self.load(file)?.excluded(target) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The config for `path`'s directory: for a file, the one that formats and lints it; for
    /// a directory, the one whose `exclude` decides whether it is entered (a directory's own
    /// config can't exclude it).
    pub fn of(&mut self, path: &Path) -> Result<Arc<Config>, String> {
        let abs = normalize(&self.cwd.join(path));
        self.dir(abs.parent().unwrap_or(&abs))
    }

    /// The config governing files directly in `dir`, an absolute normalized path. A config
    /// file that fails to load is an error only when something under it asks.
    pub fn dir(&mut self, dir: &Path) -> Result<Arc<Config>, String> {
        if let Some(c) = &self.fixed {
            return Ok(c.clone());
        }
        match self.find(dir).or_else(|| self.find_npm(dir)) {
            Some(file) => self.load(&file),
            None => Ok(self.defaults.clone()),
        }
    }

    /// The nearest config file in `dir`, an absolute normalized path, or above it.
    fn find(&mut self, dir: &Path) -> Option<PathBuf> {
        if let Some(found) = self.found.get(dir) {
            return found.clone();
        }
        let found = FILE_NAMES
            .iter()
            .map(|n| dir.join(n))
            .find(|p| p.is_file())
            .or_else(|| dir.parent().and_then(|up| self.find(up)));
        self.found.insert(dir.to_path_buf(), found.clone());
        found
    }

    fn find_npm(&mut self, dir: &Path) -> Option<PathBuf> {
        if let Some(found) = self.found_npm.get(dir) {
            return found.clone();
        }
        let found =
            codenarc::npm_file(dir).or_else(|| dir.parent().and_then(|up| self.find_npm(up)));
        self.found_npm.insert(dir.to_path_buf(), found.clone());
        found
    }

    fn load(&mut self, file: &Path) -> Result<Arc<Config>, String> {
        if let Some(c) = self.loaded.get(file) {
            return Ok(c.clone());
        }
        linked_inside(file)?;
        let same = |seen: &[Seen]| seen.iter().all(|(f, then)| lint::stamp(f) == *then);
        let known = self.kept.as_ref().and_then(|k| k.0.get(file));
        let cfg = match known.filter(|(seen, _)| same(seen)) {
            Some((_, cfg)) => cfg.clone()?,
            None => self.read(file)?,
        };
        self.loaded.insert(file.to_path_buf(), cfg.clone());
        Ok(cfg)
    }

    /// The config in `file`, read again.
    fn read(&mut self, file: &Path) -> Loaded {
        let read = || {
            let mut seen = vec![(file.to_path_buf(), lint::stamp(file))];
            let cfg = match codenarc::unread(file) {
                Some(why) => Config::unread(file, why),
                None => Config::load_noting(file, &mut seen),
            };
            (seen, cfg)
        };
        let Some(kept) = &mut self.kept else {
            return Ok(self.finish(read().1?));
        };
        kept.0.remove(file);
        let mut made = read();
        // those of other projects may take the room for its patterns
        if made.1.is_err() && !kept.0.is_empty() {
            kept.0.clear();
            made = read();
        }
        let cfg = made.1.map(|c| self.finish(c));
        if let Some(kept) = &mut self.kept {
            kept.0.insert(file.to_path_buf(), (made.0, cfg.clone()));
        }
        cfg
    }

    /// The config governing files directly in `dir`, relative to the working directory or
    /// absolute.
    pub fn inside(&mut self, dir: &Path) -> Result<Arc<Config>, String> {
        let abs = normalize(&self.cwd.join(dir));
        self.dir(&abs)
    }

    fn finish(&self, mut cfg: Config) -> Arc<Config> {
        if let Some(n) = self.indent {
            cfg.style.indent = n;
        }
        Arc::new(cfg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An absolute path as `load` makes one: `/p` on unix, `C:\p` on drive C: on Windows.
    fn abs(p: &str) -> PathBuf {
        normalize(&std::env::current_dir().unwrap().join(p))
    }

    #[test]
    fn defaults_and_overrides() {
        let c =
            Config::parse("indent = 2\n[lint]\nUnusedImport = false\nUnnecessaryGString = true\n")
                .unwrap();
        assert_eq!(c.style.indent, 2);
        assert!(!c.style.indent_after_labels);
        assert!(
            Config::parse("indent_after_labels = true")
                .unwrap()
                .style
                .indent_after_labels
        );
        assert!(Config::parse("indent_after_labels = 1").is_err());
        assert_eq!(
            Config::parse("continuation_indent = 8")
                .unwrap()
                .style
                .continuation,
            Some(8)
        );
        assert!(Config::parse("continuation_indent = 0").is_err());
        assert!(!Config::default().style.use_tabs);
        assert!(Config::parse("use_tabs = true").unwrap().style.use_tabs);
        assert!(
            Config::parse("use_tabs = 1")
                .unwrap_err()
                .contains("`use_tabs` must be true or false")
        );
        assert!(!Config::default().style.normalize_spacing);
        assert!(
            Config::parse("normalize_spacing = true")
                .unwrap()
                .style
                .normalize_spacing
        );
        assert!(
            Config::parse("normalize_spacing = \"yes\"")
                .unwrap_err()
                .contains("`normalize_spacing` must be true or false")
        );
        let colon = |t: &str| Config::parse(t).map(|c| c.style.map_entry_colon);
        assert_eq!(colon(""), Ok(MapColon::new(false, true)));
        assert_eq!(
            colon("map_entry_colon = \"both\""),
            Ok(MapColon::new(true, true))
        );
        for bad in ["map_entry_colon = \" : \"", "map_entry_colon = true"] {
            assert!(colon(bad).unwrap_err().contains("must be \"after\""));
        }
        assert_eq!(Config::default().style.max_line_length, None);
        assert_eq!(
            Config::parse("max_line_length = 100")
                .unwrap()
                .style
                .max_line_length,
            Some(100)
        );
        for bad in ["39", "401", "-1", "\"100\"", "true", "100.0"] {
            assert!(
                Config::parse(&format!("max_line_length = {bad}"))
                    .unwrap_err()
                    .contains("`max_line_length` must be an integer from 40 to 400"),
                "{bad}"
            );
        }
        assert!(!c.rule_enabled("UnusedImport"));
        assert!(c.rule_enabled("UnnecessaryGString"));
        assert!(
            c.rule_enabled("EmptyCatchBlock"),
            "unlisted rule keeps its default"
        );
        assert!(
            !Config::default().rule_enabled("UnnecessaryGString"),
            "off by default"
        );
    }

    #[test]
    fn severities_and_the_fail_level() {
        let c = Config::parse(
            "[lint]\nUnusedImport = \"error\"\nUnnecessaryGString = \"info\"\nDeadCode = \"warning\"\nEmptyCatchBlock = false\nDuplicateImport = true\nfail_on = \"error\"\n",
        )
        .unwrap();
        for (rule, want) in [
            ("UnusedImport", Some(Severity::Error)),
            // a severity turns on a rule that is off by default
            ("UnnecessaryGString", Some(Severity::Info)),
            ("DeadCode", Some(Severity::Warning)),
            ("DuplicateImport", Some(Severity::Warning)),
            ("EmptyCatchBlock", None),
            ("EmptyIfStatement", Some(Severity::Warning)),
            ("ComparisonWithSelf", None),
        ] {
            assert_eq!(c.severity(rule), want, "{rule}");
            assert_eq!(c.rule_enabled(rule), want.is_some(), "{rule}");
        }
        assert_eq!(c.fail_on, Some(Some(Severity::Error)));
        assert_eq!(Config::default().fail_on, None);
        assert_eq!(
            Config::parse("[lint]\nfail_on = \"none\"").unwrap().fail_on,
            Some(None)
        );
        for bad in ["\"off\"", "true", "1"] {
            let e = Config::parse(&format!("[lint]\nfail_on = {bad}")).unwrap_err();
            assert!(e.contains("`lint.fail_on` must be"), "{e}");
        }
        assert!(
            Config::parse("[lint]\nfailon = \"error\"")
                .unwrap_err()
                .contains("did you mean `fail_on`?")
        );
        assert!(Severity::Info < Severity::Warning && Severity::Warning < Severity::Error);
    }

    #[test]
    fn a_rule_can_have_options() {
        let c = Config::parse(
            r#"
[lint]
UnusedVariable = { ignoreVariableNames = "tmp*, x" }
CatchException = { doNotApplyToClassNames = "*Spec", severity = "error" }
DeadCode = {}
[lint.EmptyCatchBlock]
ignoreRegex = 'expected\w*'
severity = "info"
"#,
        )
        .unwrap();
        for (rule, want) in [
            ("UnusedVariable", Severity::Warning),
            // off by default: a table turns it on, as a severity does
            ("CatchException", Severity::Error),
            ("DeadCode", Severity::Warning),
            ("EmptyCatchBlock", Severity::Info),
        ] {
            assert_eq!(c.severity(rule), Some(want), "{rule}");
        }
        let o = &c.options;
        assert!(o.names("UnusedVariable", "ignoreVariableNames", "tmpA"));
        let re = o.regex("EmptyCatchBlock", "ignoreRegex").unwrap();
        assert!(re.matches("expectedHere") && !re.matches("ignored"));
        assert_eq!(
            o.shown("EmptyCatchBlock").unwrap(),
            r"{ ignoreRegex = 'expected\w*' }"
        );
        for (rule, table, why) in [
            (
                "DeadCode",
                "{ maxLines = 1 }",
                "`lint.DeadCode` has no option `maxLines` (known: severity, and for every rule applyToFileNames,",
            ),
            (
                "UnusedVariable",
                "{ ignoreRegex = \"a\" }",
                "`lint.UnusedVariable` has no option `ignoreRegex` (known: severity, ignoreVariableNames, and",
            ),
            (
                "UnusedVariable",
                "{ ignoreVariableNames = 1 }",
                "`lint.UnusedVariable.ignoreVariableNames` must be a string of names",
            ),
            (
                "EmptyCatchBlock",
                "{ ignoreRegex = true }",
                "`lint.EmptyCatchBlock.ignoreRegex` must be a string that holds a regular expression",
            ),
            (
                "EmptyCatchBlock",
                "{ ignoreRegex = \"(a\" }",
                "`lint.EmptyCatchBlock.ignoreRegex`: ",
            ),
            (
                "EmptyCatchBlock",
                "{ ignoreRegex = \"(?=a)\" }",
                "`lint.EmptyCatchBlock.ignoreRegex`: lookahead and lookbehind",
            ),
            (
                "DeadCode",
                "{ severity = true }",
                "`lint.DeadCode.severity` must be \"error\", \"warning\" or \"info\"",
            ),
            (
                "DeadCode",
                "{ violationMessage = [] }",
                "`lint.DeadCode.violationMessage` must be a string",
            ),
        ] {
            let e = Config::parse(&format!("[lint]\n{rule} = {table}")).unwrap_err();
            assert!(e.contains(why), "{e}");
        }
    }

    #[test]
    fn presets_and_explicit_rules() {
        let on = |text: &str, rule: &str| Config::parse(text).unwrap().rule_enabled(rule);
        // without the key, and with `recommended`, the defaults
        for r in RULES {
            let c = Config::parse("[lint]\nextends = [\"recommended\"]").unwrap();
            assert_eq!(c.rule_enabled(r.name), r.default, "{}", r.name);
            assert_eq!(Config::default().rule_enabled(r.name), r.default);
            assert!(on("[lint]\nextends = [\"all\"]", r.name), "{}", r.name);
            assert!(!on("[lint]\nextends = []", r.name), "{}", r.name);
        }
        // only the presets named, and all of what they hold
        let gradle = "[lint]\nextends = [\"gradle\"]";
        assert!(on(gradle, "GradleJcenter") && on(gradle, "GradleDynamicVersion"));
        assert!(!on(gradle, "UnusedImport") && !on(gradle, "JenkinsStageName"));
        let both = "[lint]\nextends = [\"recommended\", \"gradle\"]";
        assert!(on(both, "GradleDynamicVersion") && on(both, "UnusedImport"));
        assert!(!on(both, "UnnecessaryGString"));
        // a rule's own setting wins, wherever it stands in the table
        for text in [
            "[lint]\nGradleJcenter = false\nUnusedImport = \"error\"\nextends = [\"gradle\"]",
            "[lint]\nextends = [\"gradle\"]\nUnusedImport = \"error\"\nGradleJcenter = false",
        ] {
            let c = Config::parse(text).unwrap();
            assert_eq!(c.severity("GradleJcenter"), None);
            assert_eq!(c.severity("UnusedImport"), Some(Severity::Error));
            assert_eq!(c.source("UnusedImport").as_deref(), Some("config"));
            assert_eq!(c.source("GradleJcenter").as_deref(), Some("config"));
            assert_eq!(
                c.source("GradleRemovedApi").as_deref(),
                Some("preset gradle")
            );
            assert_eq!(c.source("DeadCode").as_deref(), Some("in no preset used"));
        }
        assert_eq!(Config::default().source("DeadCode"), None);
        for (bad, why) in [
            ("[\"grails\"]", "unknown preset `grails`"),
            ("[\"All\"]", "known: recommended, all, gradle"),
            ("\"all\"", "must be a list of preset names"),
            ("[1]", "must be a list of preset names"),
        ] {
            let e = Config::parse(&format!("[lint]\nextends = {bad}")).unwrap_err();
            assert!(e.contains(why), "{bad}: {e}");
        }
    }

    #[test]
    fn baseline_paths_stay_inside_the_config_directory() {
        for ok in ["b.json", "./ci/b.json", "a/b/c.json"] {
            let cfg = Config::parse(&format!("baseline = \"{ok}\"")).unwrap();
            assert_eq!(cfg.baseline, Some(PathBuf::from(ok)));
        }
        for bad in [
            "..",
            "../b.json",
            "a/../../b.json",
            "a/../b.json",
            "/etc/passwd",
            "../../.github/workflows/x.yml",
            "",
        ] {
            let e = Config::parse(&format!("baseline = \"{bad}\"")).unwrap_err();
            assert!(e.contains("relative path inside"), "{bad}: {e}");
        }
        assert!(Config::parse("baseline = 1").is_err());
        // loaded: resolved against the config's own directory
        let dir = std::env::temp_dir().join(format!("groovyfmt-bl-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub/.groovyfmt.toml"), "baseline = \"b.json\"\n").unwrap();
        let cfg = Config::load(&dir.join("sub/.groovyfmt.toml")).unwrap();
        assert_eq!(cfg.baseline, Some(cfg.root.join("b.json")));
        assert!(cfg.root.ends_with("sub"));
        // a config is read with the same cap as a source file
        let big = dir.join("big.toml");
        let mut text = "#".repeat(crate::MAX_FILE_BYTES as usize);
        text.push('\n');
        std::fs::write(&big, text).unwrap();
        let e = Config::load(&big).unwrap_err();
        assert!(e.contains("too large"), "{e}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn toml_errors_name_the_line() {
        let duplicate = Config::parse("indent = 2\n\n# override\nindent = 4\n").unwrap_err();
        assert_eq!(duplicate, "line 4: duplicate key");
        let boolean = Config::parse("# café\r\n[lint]\r\nDeadCode = treu").unwrap_err();
        assert!(boolean.starts_with("line 3: invalid boolean"), "{boolean}");
    }

    #[test]
    fn rejects_typos_and_bad_values() {
        assert!(
            Config::parse("indnet = 2")
                .unwrap_err()
                .contains("unknown key `indnet`")
        );
        assert!(Config::parse("indent = 0").is_err());
        assert!(Config::parse("indent = \"4\"").is_err());
        assert!(
            Config::parse("[lint]\nUnusedImports = false")
                .unwrap_err()
                .contains("unknown lint rule")
        );
        for bad in ["1", "\"off\"", "\"Error\"", "[\"error\"]"] {
            let e = Config::parse(&format!("[lint]\nUnusedImport = {bad}")).unwrap_err();
            assert!(e.contains("must be true, false, \"error\""), "{bad}: {e}");
        }
        // a name far from every rule is one a newer groovyfmt has: ignored, not an error
        let (cfg, ignored) = Config::parse_noting("[lint]\nSomeFutureRule = true").unwrap();
        assert_eq!(
            (cfg.rules.len(), ignored),
            (0, vec!["SomeFutureRule".to_string()])
        );
        assert!(
            Config::parse("[lint]\nunusedimport = false")
                .unwrap_err()
                .contains("did you mean `UnusedImport`?")
        );
        for typo in ["UNUSEDIMPORT", "unused_import", "Unused_Imports"] {
            assert!(
                Config::parse(&format!("[lint]\n{typo} = false"))
                    .unwrap_err()
                    .contains("did you mean `UnusedImport`?"),
                "{typo}"
            );
        }
        assert_eq!(
            (
                edits("", "ab"),
                edits("kitten", "sitting"),
                edits("ab", "ab")
            ),
            (2, 3, 0)
        );
        assert!(Config::parse("[lint]\ngradle_compile_replacement = \"runtimeOnly\"").is_err());
        assert_eq!(
            Config::parse("[lint]\ngradle_compile_replacement = \"api\"")
                .unwrap()
                .gradle_compile_replacement
                .as_deref(),
            Some("api")
        );
        assert!(Config::parse("indent = ").is_err(), "TOML syntax error");
        for bad in [
            "exclude = \"a\"",
            "exclude = [1]",
            "exclude = [\"a\", true]",
        ] {
            assert!(
                Config::parse(bad)
                    .unwrap_err()
                    .contains("`exclude` must be a list of glob strings"),
                "{bad}"
            );
        }
        assert!(Config::parse("exclude = []").unwrap().exclude.is_empty());
    }

    #[test]
    fn glob_segments() {
        let m = |pat: &str, path: &str| {
            let pat: Vec<&str> = pat.split('/').collect();
            let path: Vec<&str> = path.split('/').collect();
            glob(&pat, &path)
        };
        assert!(m("*.groovy", "A.groovy"));
        assert!(!m("*.groovy", "src/A.groovy"), "* stays in one segment");
        assert!(m("src/*.groovy", "src/A.groovy"));
        assert!(m("?.groovy", "A.groovy") && !m("?.groovy", "AB.groovy"));
        assert!(m("**/*.groovy", "A.groovy"), "** matches zero segments");
        assert!(m("**/*.groovy", "a/b/c/A.groovy"));
        assert!(m("a/**/z", "a/z") && m("a/**/z", "a/b/c/z") && !m("a/**/z", "a/b/c"));
        assert!(m("**/gen", "x/y/gen") && !m("**/gen", "x/gen/y"));
        assert!(m("a*b*c", "abc") && m("a*b*c", "aXbYbZc") && !m("a*b*c", "acb"));
        assert!(m("*", "é") && m("?", "é"), "characters, not bytes");
        assert!(
            !m("vendor", "src/vendor"),
            "anchored at the config directory"
        );
    }

    #[test]
    fn stacked_double_stars_stay_polynomial() {
        // exponential backtracking took minutes on 22 stars; a config from a fork PR could
        // hang CI. Four times the stars may cost at most 32 times as much: it is quadratic
        // (16x), and anything cubic or worse fails.
        let run = |stars: usize| {
            let pat: Vec<&str> = std::iter::repeat_n(["**", "a"], stars)
                .flatten()
                .chain(["zz"])
                .collect();
            let path = vec!["a"; 2 * stars];
            assert!(!glob(&pat, &path));
            let cfg = Config {
                exclude: vec![pat.join("/")],
                root: abs("/p"),
                ..Config::default()
            };
            assert!(!cfg.excluded(&Path::new("/p").join(path.join("/"))));
        };
        crate::scaling::assert_scales("stacked **", run, 11, 4, 32);
        assert!(
            segment("*b", "*xb"),
            "a literal * in a name doesn't stop a star"
        );
    }

    #[test]
    fn excluded_relative_to_root() {
        let cfg = Config {
            exclude: vec![
                "gen/**".into(),
                "**/*.gradle".into(),
                "./one/A.groovy".into(),
            ],
            root: abs("/p"),
            ..Config::default()
        };
        assert!(cfg.excluded(Path::new("/p/gen")));
        assert!(cfg.excluded(Path::new("/p/gen/x/A.groovy")));
        assert!(
            cfg.excluded(Path::new("/p/sub/../gen/A.groovy")),
            "normalized"
        );
        assert!(cfg.excluded(Path::new("/p/a/b/build.gradle")));
        assert!(cfg.excluded(Path::new("/p/one/A.groovy")));
        assert!(!cfg.excluded(Path::new("/p/src/gen/A.groovy")));
        assert!(!cfg.excluded(Path::new("/p")), "the root itself");
        assert!(!cfg.excluded(Path::new("/q/gen/A.groovy")), "outside root");
        let none = Config {
            root: abs("/p"),
            ..Config::default()
        };
        assert!(!none.excluded(Path::new("/p/gen")));
    }

    #[cfg(windows)]
    #[test]
    fn windows_paths_match_slash_globs_and_discovery_stops_at_roots() {
        // a config written on Linux works unchanged
        let cfg = Config {
            exclude: vec!["gen/**".into(), "src/*/Skip.groovy".into()],
            root: PathBuf::from(r"C:\p"),
            ..Config::default()
        };
        assert!(cfg.excluded(Path::new(r"C:\p\gen\x\A.groovy")));
        assert!(
            cfg.excluded(Path::new(r"c:\p\gen\A.groovy")),
            "drive letter case"
        );
        assert!(
            cfg.excluded(Path::new("C:/p/src/a/Skip.groovy")),
            "forward slashes"
        );
        assert!(cfg.excluded(Path::new(r"C:\p/src\a/Skip.groovy")), "mixed");
        assert!(!cfg.excluded(Path::new(r"C:\p\src\Skip.groovy")));
        assert!(
            !cfg.excluded(Path::new(r"D:\p\gen\A.groovy")),
            "another drive"
        );
        // the walk up for a config ends at a drive root or a UNC share, like `/`
        let mut r = Resolver::new(None, None);
        assert_eq!(r.dir(Path::new(r"C:\")).unwrap().file, None);
        for deep in [
            r"C:\a\b\c",
            r"\\server\share\a\b",
            r"\\?\C:\a\b",
            r"\\?\UNC\server\share\a",
        ] {
            let n = Path::new(deep).ancestors().count();
            assert!(n <= 4, "{deep}: {n}");
        }
    }

    /// A config with so many settings of one rule, each with a pattern of about 250 KB made of
    /// what `mark` gives.
    fn heavy(settings: usize, mark: impl Fn(usize) -> usize) -> String {
        let one = |i| format!("{{ regex = '(?:a{{90}}){{40}}{}' }}", mark(i));
        let all: Vec<String> = (0..settings).map(one).collect();
        format!("[lint]\nIllegalRegex = [{}]\n", all.join(", "))
    }

    #[test]
    fn all_patterns_have_one_limit() {
        // the same one a hundred times is compiled once
        let same = Config::parse(&heavy(100, |_| 0)).unwrap();
        let few = Config::parse(&heavy(10, |i| i)).unwrap();
        let e = Config::parse(&heavy(100, |i| 100 + i)).unwrap_err();
        assert!(e.contains("`lint.IllegalRegex.regex`: "), "{e}");
        assert!(e.contains("more than 8 MB of memory"), "{e}");
        // what the refused one had is free again, and so is what is dropped
        assert!(!pattern::over());
        drop((same, few));
        for round in 0..5 {
            Config::parse(&heavy(25, |i| 100 * round + i)).unwrap();
        }
        // several configs together
        let held: Vec<_> = (0..5)
            .map(|round| Config::parse(&heavy(10, |i| 100 * round + i)))
            .collect();
        assert!(held[0].is_ok() && held[4].is_err());
        drop(held);
        // those that are too large to compile count for the time that took
        let _hold = pattern::hold();
        for i in 0..100 {
            let p = pattern::Pattern::new(&format!("(?:(?:a{{90}}){{90}}){{90}}{i}")).unwrap();
            assert!(p.check().is_err());
        }
        assert!(pattern::over());
    }

    #[test]
    fn configs_are_kept_until_a_file_of_theirs_changes() {
        let root = std::env::temp_dir().join(format!("groovyfmt-kept-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("sub")).unwrap();
        let write = |name: &str, text: &str| std::fs::write(root.join(name), text).unwrap();
        let mut kept = Kept::default();
        let mut of = || {
            let mut r = Resolver::new(None, None);
            r.kept = Some(std::mem::take(&mut kept));
            let cfg = r.of(&root.join("sub/A.groovy"));
            kept = r.kept.unwrap();
            cfg
        };
        write(".groovyfmt.toml", "indent = 2\n");
        let first = of().unwrap();
        assert!(Arc::ptr_eq(&first, &of().unwrap()), "read once");
        write(".groovyfmt.toml", "indent = 16\n");
        assert_eq!(of().unwrap().style.indent, 16, "changed");
        write(".groovyfmt.toml", "indent = \n");
        assert!(of().is_err() && of().is_err());
        write(".groovyfmt.toml", "indent = 5\n");
        assert_eq!(of().unwrap().style.indent, 5, "mended");
        write("sub/.groovyfmt.toml", "indent = 3\n");
        assert_eq!(of().unwrap().style.indent, 3, "a nearer one");
        std::fs::remove_file(root.join("sub/.groovyfmt.toml")).unwrap();
        assert_eq!(of().unwrap().style.indent, 5, "which is gone");
        std::fs::remove_file(root.join(".groovyfmt.toml")).unwrap();
        // one for npm-groovy-lint, with a ruleset that comes and changes
        write(".groovylintrc.json", "{\"codenarcRulesets\": \"r.xml\"}");
        let set = |rule: &str| {
            let class = format!("org.codenarc.rule.x.{rule}Rule");
            write(
                "r.xml",
                &format!(
                    "<ruleset xmlns=\"http://codenarc.org/ruleset/1.0\"><rule class=\"{class}\"/></ruleset>"
                ),
            );
        };
        assert!(!of().unwrap().rule_enabled("NoDef"));
        set("NoDef");
        assert!(of().unwrap().rule_enabled("NoDef"), "a new ruleset");
        set("SystemExit");
        let cfg = of().unwrap();
        assert!(!cfg.rule_enabled("NoDef") && cfg.rule_enabled("SystemExit"));
        assert!(Arc::ptr_eq(&cfg, &of().unwrap()));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn resolver_finds_the_nearest_config_once_per_directory() {
        let root = std::env::temp_dir().join(format!("groovyfmt-cfg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("a/b")).unwrap();
        std::fs::create_dir_all(root.join("sub/deep")).unwrap();
        std::fs::write(root.join(".groovyfmt.toml"), "indent = 2\n").unwrap();
        std::fs::write(root.join("sub/groovyfmt.toml"), "indent = 3\n").unwrap();
        let mut r = Resolver::new(None, None);
        let top = r.of(&root.join("a/b/A.groovy")).unwrap();
        assert_eq!(top.style.indent, 2, "found in a parent");
        assert_eq!(top.file, Some(root.join(".groovyfmt.toml")));
        assert!(
            Arc::ptr_eq(&top, &r.of(&root.join("T.groovy")).unwrap()),
            "shared"
        );
        let sub = r.of(&root.join("sub/deep/S.groovy")).unwrap();
        assert_eq!(sub.style.indent, 3, "nested replaces, nearest wins");
        assert_eq!(
            r.of(&root.join("sub")).unwrap().style.indent,
            2,
            "a dir: its parent's"
        );
        assert_eq!(r.inside(&root.join("sub")).unwrap().style.indent, 3);
        // memoized: removing the files changes nothing for directories already seen
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(r.of(&root.join("a/b/C.groovy")).unwrap().style.indent, 2);
        assert_eq!(
            r.of(&root.join("sub/deep/D.groovy")).unwrap().style.indent,
            3
        );

        // excludes from the configs above a path, highest first
        let root = root.with_extension("excl");
        let _ = std::fs::remove_dir_all(&root);
        for (dir, toml) in [
            ("", "exclude = [\"vendor\", \"**/gen\"]\n"),
            ("vendor/x", "indent = \n"),
            ("sub", "exclude = [\"skip\"]\n"),
        ] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
            std::fs::write(root.join(dir).join(".groovyfmt.toml"), toml).unwrap();
        }
        let mut r = Resolver::new(None, None);
        let mut ex = |p: &str| r.excluded(&root.join(p));
        assert_eq!(
            ex("vendor/x/A.groovy"),
            Ok(true),
            "broken config never read"
        );
        assert_eq!(ex("gen/A.groovy"), Ok(true));
        assert_eq!(ex("sub/gen/A.groovy"), Ok(false), "replaced inside sub");
        assert_eq!(ex("sub/skip/A.groovy"), Ok(true));
        assert_eq!(ex("sub/A.groovy"), Ok(false));
        assert_eq!(ex("skip/A.groovy"), Ok(false), "sub's patterns stay in sub");
        assert!(r.of(&root.join("vendor/x/A.groovy")).is_err());
        std::fs::remove_dir_all(&root).unwrap();

        let mut fixed = Resolver::new(Some(Config::default()), Some(5));
        assert_eq!(
            fixed.of(&root.join("sub/X.groovy")).unwrap().style.indent,
            5
        );
        assert_eq!(fixed.of(&root.join("sub/X.groovy")).unwrap().file, None);
    }
}
