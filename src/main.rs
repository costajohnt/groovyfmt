use groovyfmt::baseline::{self, Baseline};
use groovyfmt::codenarc;
use groovyfmt::config::{self, Config, Resolver};
use groovyfmt::fileio::{FORCE, read, read_as, write_atomic, write_new};
use groovyfmt::fix::{self, Fix};
use groovyfmt::format::{Outcome, Style, format, format_lines};
use groovyfmt::git::git_changed;
use groovyfmt::lint::{self, FailOn, RULES, Severity};
use groovyfmt::output::{
    Diag, Out, OutputFormat, PARSE_ERROR, diag_if, die, lint_diagnostic, parse_diagnostics,
    patch_for, print_raw, report_syntax, say, shown, to_stderr,
};
use groovyfmt::printable;
use groovyfmt::report;
use groovyfmt::syntax;
use groovyfmt::walk::{
    Configs, FORMATS, LINTS, WALK_FAILED, WALK_VERBOSE, collect, has_nextflow, par_map,
};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;

/// The static Linux binaries' allocator (see Cargo.toml).
#[cfg(target_env = "musl")]
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

const HELP: &str = "\
groovyfmt: formatter and linter for Groovy, Gradle build scripts, and Jenkinsfiles

Usage: groovyfmt [OPTIONS] [PATH]...

PATHs are files or directories (default: the current directory). Directories are
searched for *.groovy, *.gradle, *.gvy, *.gy, *.gsh, Jenkinsfile, *.jenkinsfile,
Jenkinsfile.*, Jenkinsfile_*, Jenkinsfile-*, *-Jenkinsfile, *_Jenkinsfile and
*.jenkins (those if they parse), and extensionless scripts whose first line is
a groovy #! line, skipping hidden directories (but not .ci, .jenkins, .github,
.gitlab, .circleci, .buildkite, .pipelines, .azure-pipelines), out, target,
node_modules, build (except a package named build under a src directory within
its project), and anything matching the config file's `exclude` patterns
(which also apply to files named here).
Each file uses the nearest .groovyfmt.toml / groovyfmt.toml in its directory or
above it; a nested config replaces its parent's, nothing is merged. Without one, it
uses the nearest .groovylintrc.json, npm-groovy-lint's configuration.

Modes:
      (default)            Format files in place
      --check              List files that would be reformatted; exit 1 if any
      --lint               Report lint violations; exit 1 if any (see --fail-on)
      --syntax             Only parse: report each place groovyfmt could not parse;
                           exit 1 if any file has one
      --stdin              Format stdin to stdout (for editors); with --lint, report the
                           violations in stdin instead
      --stdin-filepath <PATH>
                           With --stdin: find the config as if formatting PATH (which
                           need not exist), name it in messages, lint it as the kind of
                           file PATH is, and if PATH is excluded, echo stdin unchanged
                           (--lint: report nothing)
      --lsp                Serve the Language Server Protocol on stdin/stdout (for
                           editors and coding agents): formatting, diagnostics and
                           fixes, each file with its own config
      --suggest-style      Try a few indent styles without writing anything and print
                           the .groovyfmt.toml lines for the one that changes the
                           fewest files (a table of all of them goes to stderr)
      --import-codenarc <FILE>...
                           Print a .groovyfmt.toml [lint] table that carries over a
                           CodeNarc configuration (ruleset XML or Groovy, codenarc.properties,
                           .groovylintrc.json), and what it can't carry over; with -v, each
                           rule's setting and where it comes from (stderr)

Options:
      --config <FILE>      Use FILE for every file instead of the nearest config
      --indent <N>         Spaces per indent level, or the tab width with use_tabs
                           (overrides the config file)
      --output-format <F>  text (default), github (GitHub Actions annotations), json
                           (--check, --lint, --syntax, in place: one JSON document on
                           stdout, schema in docs/output-formats.md), or for --lint and
                           --syntax: sarif, checkstyle, gitlab (Code Quality) or html
      --fail-on <LEVEL>    With --lint: exit 1 only for violations of this severity or
                           above: error, warning, info (the default: any violation) or
                           none (overrides the config's `fail_on`)
      --rules              List lint rules and whether each is on, and in brackets what
                           in the config decides it, then exit
      --explain <RULE>     Explain a lint rule: why it matters, an example, whether
                           --fix fixes it and how to turn it off
      --strict             List skipped files (unparseable, not UTF-8, too large) and
                           exit 1 if there are any, or if no Groovy file was found, so
                           CI can't pass on unchecked files
      --force              Read every file named here as Groovy, whatever its name
                           (by default one that isn't *.groovy, *.gradle, *.gvy, *.gy,
                           *.gsh, Jenkinsfile, Jenkinsfile.*, Jenkinsfile_*,
                           Jenkinsfile-*, *-Jenkinsfile, *_Jenkinsfile,
                           *.jenkinsfile, *.jenkins or a groovy #! script is
                           skipped)
      --diff               With --check, or --lint --fix: print a unified diff of the
                           changes (for git apply / patch -p1) and write nothing
      --lines <A-B>        Change only lines A to B (repeatable; one file or --stdin)
      --changed-since <REV>
                           Only the files that differ from git revision REV, or are
                           untracked (in the working directory, whole files)
      --baseline <FILE>    With --lint: report only violations not recorded in FILE
                           (overrides the config's `baseline`; '' for none)
      --write-baseline[=FILE]
                           With --lint: record the current violations in FILE (default:
                           --baseline, the config's `baseline`, .groovyfmt-baseline.json)
      --fix[=RULE,...]     With --lint: fix in place what docs/lint.md marks fixable
                           (imports, semicolons, removed Gradle syntax and more; violations
                           marked \"(fixable)\"), then report what remains. With rules, fix
                           only theirs; with a - before each (--fix=-A,-B), all but theirs
  -v, --verbose            Also report skipped files and directories, where each file
                           failed to parse, and timing
  -h, --help               Print help
  -V, --version            Print version
      --                   Treat every later argument as a PATH

Formatting changes whitespace only and never touches a file it can't parse, or
one whose tokens would change. Exit status: 0 clean, 1 files to format or lint
violations found (or, with --strict, files skipped), 2 error.
";

#[derive(Default)]
struct Args {
    mode: Mode,
    paths: Vec<PathBuf>,
    config: Option<PathBuf>,
    /// `--stdin`: `Mode::Stdin`, or `Mode::Lint` on stdin
    stdin: bool,
    stdin_filepath: Option<PathBuf>,
    indent: Option<usize>,
    /// `--output-format`
    format: OutputFormat,
    /// `--lint --fix`
    fix: bool,
    /// `--fix=A,B` (true: only these rules' fixes) or `--fix=-A,-B` (false: all but these)
    fix_rules: Option<(bool, Vec<&'static str>)>,
    /// `--diff`: print patches instead of names (with `--check`) or writing (`--lint --fix`)
    diff: bool,
    /// `--lines`: only these lines (1-based, inclusive) change
    lines: Vec<(usize, usize)>,
    /// `--changed-since`: only files that differ from this git revision, or are untracked
    changed_since: Option<String>,
    verbose: bool,
    strict: bool,
    /// `--baseline`: the baseline for every file instead of the config's; empty for none
    baseline: Option<PathBuf>,
    /// `--fail-on`, instead of each config's `fail_on`
    fail_on: Option<FailOn>,
    /// `--write-baseline`, with the file it names if any
    write_baseline: Option<Option<PathBuf>>,
}
#[derive(Default, PartialEq)]
enum Mode {
    #[default]
    Write,
    Check,
    Lint,
    Syntax,
    Stdin,
    Rules,
    Explain(String),
    Lsp,
    SuggestStyle,
    ImportCodenarc,
    // development diagnostics, not in --help
    Stats,
    LintStats,
    Errors,
    Tree,
}

/// `--flag=value` whose value isn't UTF-8 (a path): the flag, and the value as it is.
#[cfg(unix)]
fn flag_and_value(arg: &std::ffi::OsStr) -> Option<(String, OsString)> {
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    let b = arg.as_bytes();
    let eq = b.iter().position(|&c| c == b'=')?;
    let flag = std::str::from_utf8(&b[..eq]).ok()?;
    flag.starts_with("--")
        .then(|| (flag.to_string(), OsString::from_vec(b[eq + 1..].to_vec())))
}

/// Windows arguments that aren't Unicode can't be split safely: an error, as before.
#[cfg(not(unix))]
fn flag_and_value(_: &std::ffi::OsStr) -> Option<(String, OsString)> {
    None
}

fn parse_args() -> Args {
    let mut a = Args::default();
    // paths needn't be UTF-8 (a Latin-1 name from `xargs`); options and their text are
    let mut it = std::env::args_os().skip(1);
    let set_mode = |a: &mut Args, m: Mode| {
        // --lint --stats is the one allowed combination
        a.mode = match (std::mem::take(&mut a.mode), m) {
            (Mode::Write, m) => m,
            (Mode::Lint, Mode::Stats) | (Mode::Stats, Mode::Lint) => Mode::LintStats,
            _ => die(
                "--check, --lint, --syntax, --stdin, --rules, --suggest-style and --import-codenarc can't be combined",
            ),
        };
    };
    let mut only_paths = false;
    while let Some(arg) = it.next() {
        // `--` ends the options: everything after it is a path, even `-x` or `--check`
        if only_paths {
            a.paths.push(PathBuf::from(arg));
            continue;
        }
        let (arg, flag, mut inline) = match arg.into_string() {
            Ok(arg) if arg == "--" => {
                only_paths = true;
                continue;
            }
            Ok(arg) => match arg.split_once('=') {
                Some((f, v)) if f.starts_with("--") => {
                    (arg.clone(), f.to_string(), Some(OsString::from(v)))
                }
                _ => (arg.clone(), arg, None),
            },
            Err(arg) => match flag_and_value(&arg) {
                Some((f, v)) => (f.clone(), f, Some(v)),
                None if arg.to_string_lossy().starts_with('-') => die(format!(
                    "`{}` is not UTF-8 (see --help)",
                    printable(&arg.to_string_lossy())
                )),
                None => {
                    a.paths.push(PathBuf::from(arg));
                    continue;
                }
            },
        };
        // a path option's value may be any OsString; `text` is for the others
        let mut value = |name: &str| {
            inline
                .take()
                .or_else(|| it.next())
                .unwrap_or_else(|| die(format!("{name} needs a value")))
        };
        let text = |name: &str, v: OsString| {
            v.into_string()
                .unwrap_or_else(|_| die(format!("{name} needs a UTF-8 value")))
        };
        match flag.as_str() {
            "-h" | "--help" => {
                print!("{HELP}");
                std::process::exit(0);
            }
            "-V" | "--version" => {
                println!("groovyfmt {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            "--check" => set_mode(&mut a, Mode::Check),
            "--lint" => set_mode(&mut a, Mode::Lint),
            "--syntax" => set_mode(&mut a, Mode::Syntax),
            "--stdin" => a.stdin = true,
            "--rules" => set_mode(&mut a, Mode::Rules),
            "--explain" => {
                let rule = text("--explain", value("--explain"));
                set_mode(&mut a, Mode::Explain(rule));
            }
            "--suggest-style" => set_mode(&mut a, Mode::SuggestStyle),
            "--import-codenarc" => set_mode(&mut a, Mode::ImportCodenarc),
            "--lsp" => set_mode(&mut a, Mode::Lsp),
            "--stats" => set_mode(&mut a, Mode::Stats),
            "--errors" => set_mode(&mut a, Mode::Errors),
            "--tree" => set_mode(&mut a, Mode::Tree),
            "-v" | "--verbose" => a.verbose = true,
            "--strict" => {
                a.strict = true;
                config::STRICT.store(true, Ordering::Relaxed);
            }
            // only `--fix=RULES`: a separate word is a path to fix
            "--fix" => {
                a.fix = true;
                if let Some(v) = inline.take() {
                    fix_rules(&text("--fix", v), &mut a.fix_rules);
                }
            }
            "--force" => FORCE.store(true, Ordering::Relaxed),
            "--diff" => a.diff = true,
            "--lines" => {
                let v = text("--lines", value("--lines"));
                let range = v
                    .split_once('-')
                    .and_then(|(s, e)| Some((s.parse().ok()?, e.parse().ok()?)))
                    .filter(|&(s, e): &(usize, usize)| 1 <= s && s <= e);
                a.lines.push(range.unwrap_or_else(|| {
                    die(format!(
                        "--lines takes START-END, 1 <= START <= END, not `{v}`"
                    ))
                }));
            }
            "--changed-since" => {
                a.changed_since = Some(text("--changed-since", value("--changed-since")))
            }
            "--fail-on" => {
                let v = text("--fail-on", value("--fail-on"));
                a.fail_on = Some(Severity::parse_fail_on(&v).unwrap_or_else(|| {
                    die(format!(
                        "unknown --fail-on `{v}` (error, warning, info or none)"
                    ))
                }));
            }
            "--baseline" => a.baseline = Some(PathBuf::from(value("--baseline"))),
            // only `--write-baseline=FILE`: a separate word would read as a path to lint
            "--write-baseline" => a.write_baseline = Some(inline.take().map(PathBuf::from)),
            "--config" => a.config = Some(PathBuf::from(value("--config"))),
            "--stdin-filepath" => a.stdin_filepath = Some(PathBuf::from(value("--stdin-filepath"))),
            "--indent" => {
                let v = text("--indent", value("--indent"));
                a.indent = Some(
                    v.parse()
                        .ok()
                        .filter(|n| (1..=16).contains(n))
                        .unwrap_or_else(|| die("--indent must be 1 to 16")),
                );
            }
            "--output-format" => {
                let v = text("--output-format", value("--output-format"));
                a.format = OutputFormat::ALL
                    .iter()
                    .find(|f| f.0 == v)
                    .unwrap_or_else(|| {
                        let known = OutputFormat::ALL.map(|f| f.0).join(", ");
                        die(format!("unknown --output-format `{v}` (known: {known})"))
                    })
                    .1;
            }
            f if f.starts_with('-') && f != "-" => {
                die(format!("unknown option `{f}` (see --help)"))
            }
            _ => a.paths.push(PathBuf::from(arg)),
        }
        // `--check=false` would otherwise turn check on
        if inline.is_some() {
            die(format!("{flag} doesn't take a value"));
        }
    }
    if a.stdin {
        match a.mode {
            Mode::Write => a.mode = Mode::Stdin,
            Mode::Lint => {}
            _ => die(
                "--stdin formats, or with --lint reports; no other mode reads stdin (can't be combined)",
            ),
        }
    }
    if a.stdin && (a.fix || a.write_baseline.is_some() || a.changed_since.is_some()) {
        die(
            "--lint --stdin only reports: it can't be combined with --fix, --write-baseline or --changed-since",
        );
    }
    if a.stdin_filepath.is_some() && !a.stdin {
        die("--stdin-filepath needs --stdin");
    }
    if a.stdin && !a.paths.is_empty() {
        die("--stdin reads stdin and takes no paths (name the file with --stdin-filepath)");
    }
    match (a.format, &a.mode) {
        (OutputFormat::Json, Mode::Write | Mode::Check | Mode::Lint | Mode::Syntax)
        | (_, Mode::Lint | Mode::Syntax)
        | (OutputFormat::Text | OutputFormat::Github, _) => {}
        (OutputFormat::Json, _) => {
            die("--output-format json works with --check, --lint, --syntax and formatting in place")
        }
        (f, _) => die(format!(
            "--output-format {} works with --lint and --syntax",
            f.name()
        )),
    }
    if a.fix && a.mode != Mode::Lint {
        die("--fix needs --lint");
    }
    if a.fail_on.is_some() && a.mode != Mode::Lint {
        die("--fail-on needs --lint");
    }
    if (a.baseline.is_some() || a.write_baseline.is_some()) && a.mode != Mode::Lint {
        die("--baseline and --write-baseline need --lint");
    }
    if a.write_baseline.is_some() && (a.fix || a.format != OutputFormat::Text) {
        die("--write-baseline can't be combined with --fix or --output-format");
    }
    if a.diff && !(a.mode == Mode::Check || a.fix) {
        die("--diff works with --check and --lint --fix");
    }
    if a.diff && a.format != OutputFormat::Text {
        die("--diff prints a patch and can't be combined with --output-format");
    }
    if !a.lines.is_empty()
        && !(a.mode == Mode::Stdin
            || (matches!(a.mode, Mode::Write | Mode::Check)
                && a.paths.len() == 1
                && !a.paths[0].is_dir()))
    {
        die("--lines works on one file, or with --stdin");
    }
    if let Some(r) = &a.changed_since {
        if !matches!(
            a.mode,
            Mode::Write | Mode::Check | Mode::Lint | Mode::Syntax
        ) {
            die("--changed-since works with --check, --lint, --syntax and formatting in place");
        }
        // a revision, never an option git would act on
        if r.is_empty() || r.starts_with('-') {
            die(format!("--changed-since needs a git revision, not `{r}`"));
        }
    }
    if a.indent.is_some() && a.mode == Mode::SuggestStyle {
        die("--indent can't be combined with --suggest-style, which tries the indents itself");
    }
    if a.mode == Mode::Lsp && !a.paths.is_empty() {
        die("--lsp takes no paths (the editor sends the documents)");
    }
    if a.mode == Mode::ImportCodenarc && a.paths.is_empty() {
        die("--import-codenarc needs the CodeNarc configuration files to read");
    }
    if a.paths.is_empty() && !a.stdin && a.mode != Mode::Lsp {
        a.paths.push(PathBuf::from("."));
    }
    a
}

fn rule_hint(name: &str) -> String {
    match config::near(name, RULES.iter().map(|r| r.name)) {
        Some(n) => format!("did you mean `{n}`?"),
        None => "--rules lists them".into(),
    }
}

/// Adds the rules of one `--fix=RULES` to `to`. A name that isn't a rule, or one to fix that
/// has no fix, is an error: the run would otherwise fix less, or more, than was asked for.
fn fix_rules(list: &str, to: &mut Option<(bool, Vec<&'static str>)>) {
    for item in list.split(',').map(str::trim) {
        let (only, name) = match item.strip_prefix('-') {
            Some(name) => (false, name),
            None => (true, item),
        };
        let Some(rule) = RULES.iter().find(|r| r.name == name) else {
            die(format!(
                "--fix: unknown rule `{name}` ({})",
                rule_hint(name)
            ));
        };
        if only && !rule.fixable && !lint::PARTLY_FIXABLE.contains(&rule.name) {
            die(format!("--fix: {name} has no automatic fix"));
        }
        let (mode, names) = to.get_or_insert((only, Vec::new()));
        if *mode != only {
            die("--fix takes rules to fix (A,B) or rules to leave (-A,-B), not both");
        }
        names.push(rule.name);
    }
}

fn resolver(a: &Args) -> Resolver {
    // the others only format or parse
    if !matches!(
        a.mode,
        Mode::Lint | Mode::LintStats | Mode::Rules | Mode::Explain(_) | Mode::Lsp
    ) {
        lint::pattern::UNUSED.store(true, Ordering::Relaxed);
    }
    let fixed = match a.mode {
        // the parse-only diagnostics never read a config
        Mode::Errors | Mode::Tree => Some(Config::default()),
        _ => a
            .config
            .as_ref()
            .map(|p| Config::load(p).unwrap_or_else(|e| die(e))),
    };
    let mut res = Resolver::new(fixed, a.indent);
    // the development reports keep using the working directory's config for every file
    if matches!(a.mode, Mode::Stats | Mode::LintStats) {
        let cwd = std::env::current_dir().unwrap_or_default();
        let cfg = res.dir(&cwd).unwrap_or_else(|e| die(e));
        res = Resolver::new(Some((*cfg).clone()), None);
    }
    res
}

/// `-v`: one line per config in play, in first-use order.
fn report<'a>(cfgs: impl IntoIterator<Item = &'a Config>) {
    let mut seen = HashSet::new();
    for c in cfgs {
        if seen.insert(&c.file) {
            match &c.file {
                Some(p) => eprintln!("config: {}", shown(p)),
                None if c.notice.is_some() => {
                    eprintln!("config: none that is read, using defaults")
                }
                None => eprintln!("config: none found, using defaults"),
            }
        }
    }
}

/// What to say of each configuration for npm-groovy-lint in play, once: that it isn't read, or
/// for a run that lints, what of it isn't used. On stderr, last, where it is seen.
fn notices<'a>(cfgs: impl IntoIterator<Item = &'a Config>, lints: bool) {
    let mut seen = HashSet::new();
    for c in cfgs {
        if let Some(n) = c.notice.as_ref().filter(|_| lints || c.file.is_none())
            && seen.insert(n)
        {
            eprintln!("groovyfmt: {n}");
        }
    }
}

/// `format`, or with `--lines` only the lines in those ranges.
fn format_some(src: &str, style: &Style, lines: &[(usize, usize)]) -> Outcome {
    if lines.is_empty() {
        format(src, style)
    } else {
        format_lines(src, style, lines)
    }
}

fn main() {
    // a panic message can quote source text (a bad string slice prints the string), and
    // par_map turns the panic into an error but the hook still prints it first
    std::panic::set_hook(Box::new(|info| {
        eprintln!("groovyfmt: {}", printable(&info.to_string()));
    }));
    let a = parse_args();
    if a.mode == Mode::ImportCodenarc {
        std::process::exit(import_codenarc(&a));
    }
    let mut res = resolver(&a);
    let code = match a.mode {
        Mode::Rules | Mode::Explain(_) => {
            let cfg = one_config(&mut res, &a);
            let code = match a.mode {
                Mode::Explain(ref rule) => explain(rule, &cfg),
                _ => rules(&cfg),
            };
            notices([&*cfg], true);
            code
        }
        Mode::Stdin => stdin(&mut res, &a),
        Mode::Lint if a.stdin => lint_stdin(&mut res, &a),
        // the --config file, read once; any other config is read afresh for each request
        Mode::Lsp => groovyfmt::lsp::run(
            a.config
                .as_ref()
                .map(|p| Config::load(p).unwrap_or_else(|e| die(e))),
            a.indent,
        ),
        _ => {
            // only write mode and --fix rewrite; reading through a named link is reading its target
            let write = a.mode == Mode::Write || (a.fix && !a.diff);
            WALK_VERBOSE.store(
                a.verbose && !matches!(a.mode, Mode::Errors | Mode::Tree),
                Ordering::Relaxed,
            );
            let lints = matches!(a.mode, Mode::Lint | Mode::LintStats);
            LINTS.store(lints, Ordering::Relaxed);
            let formats = matches!(a.mode, Mode::Write | Mode::Check);
            FORMATS.store(formats, Ordering::Relaxed);
            let (mut files, links, cfgs) = collect(&a.paths, &mut res, write);
            if let Some(rev) = &a.changed_since {
                let changed = git_changed(rev);
                files.retain(|f| std::fs::canonicalize(f).is_ok_and(|c| changed.contains(&c)));
            }
            if a.verbose && !matches!(a.mode, Mode::Errors | Mode::Tree) {
                report(files.iter().map(|f| &*cfgs[f]));
            }
            // a walk that found nothing (every pipeline in a skipped directory, a typo'd
            // path) would pass CI having checked nothing; with --changed-since an empty
            // list is a clean change set (#202)
            let nothing = a.strict && files.is_empty() && a.changed_since.is_none();
            if nothing {
                eprintln!("groovyfmt: --strict: no Groovy files found");
            }
            let code = match a.mode {
                Mode::Lint => {
                    // where --write-baseline writes: its own value, else --baseline, else the
                    // working directory's config, else the default name
                    let writing = a.write_baseline.as_ref().map(|w| {
                        let given = w
                            .clone()
                            .or_else(|| a.baseline.clone().filter(|b| !b.as_os_str().is_empty()));
                        if let Some(f) = given {
                            return f;
                        }
                        // one the config names must stay in the config's directory
                        let cfg = one_config(&mut res, &a);
                        match &cfg.baseline {
                            Some(f) => {
                                baseline::confined(&cfg.root, f).unwrap_or_else(|e| die(e));
                                f.clone()
                            }
                            None => PathBuf::from(baseline::DEFAULT_FILE),
                        }
                    });
                    lint_files(
                        &files,
                        &links,
                        &cfgs,
                        &a,
                        writing.as_deref(),
                        res.fixed(),
                        None,
                    )
                }
                Mode::Syntax => syntax(&files, &a),
                Mode::LintStats => lint_files(&files, &links, &cfgs, &a, None, res.fixed(), None),
                Mode::Stats => stats(&files, &cfgs),
                Mode::SuggestStyle => suggest_style(&files, &cfgs),
                Mode::Errors => errors(&files),
                Mode::Tree => tree(&files),
                _ => fmt(&files, &links, &cfgs, &a),
            };
            // once, however many configurations there are
            if matches!(a.mode, Mode::Lint)
                && let Some(l) = files.iter().find_map(|f| cfgs[f].layout.as_ref())
            {
                eprintln!("groovyfmt: {l}");
            }
            if lints || matches!(a.mode, Mode::Write | Mode::Check) {
                notices(files.iter().map(|f| &*cfgs[f]), lints);
            }
            if nothing { code.max(1) } else { code }
        }
    };
    std::process::exit(if WALK_FAILED.load(Ordering::Relaxed) {
        2
    } else {
        code
    });
}

/// `--explain`: one rule in full, from the rule table.
fn explain(name: &str, cfg: &Config) -> i32 {
    // CodeNarc's configurations write a rule's category before its name: `unused.UnusedArray`
    let bare = name.rsplit('.').next().unwrap_or(name);
    let renamed = lint::OTHER_NAMES
        .iter()
        .find(|(theirs, _)| theirs.eq_ignore_ascii_case(bare));
    let ours = renamed.map_or(bare, |(_, ours)| ours);
    let Some(r) = RULES.iter().find(|r| r.name.eq_ignore_ascii_case(ours)) else {
        die(format!("unknown rule `{name}` ({})", rule_hint(bare)))
    };
    let indent = |code: &str| {
        code.lines()
            .map(|l| format!("    {l}"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let here = match cfg.severity(r.name) {
        Some(Severity::Warning) => "on".to_string(),
        Some(s) => format!("on ({})", s.name()),
        None => "off".to_string(),
    };
    let fix = if r.fixable {
        "`groovyfmt --lint --fix` fixes it."
    } else if lint::PARTLY_FIXABLE.contains(&r.name) {
        "Partly fixed automatically (see lint.md#fixing)."
    } else {
        "Not fixed automatically."
    };
    let own = lint::options::own(r.name);
    let options = if own.is_empty() {
        String::new()
    } else {
        let list = own.iter().map(|o| format!("    {}: {}\n", o.name, o.about));
        format!("Options:\n{}\n", list.collect::<String>())
    };
    let set = match cfg.options.shown(r.name) {
        Some(set) => format!("Its options here:\n    {} = {set}\n\n", r.name),
        None => String::new(),
    };
    let example = lint::options::example(r.name);
    let (other, setting) = if cfg.rule_enabled(r.name) {
        ("Turn it off", "false")
    } else {
        let needed = example.filter(|_| lint::options::needs_option(r.name));
        ("Turn it on", needed.unwrap_or("true"))
    };
    let with = match example {
        Some(to) => format!(" with {} = {to}", r.name),
        None => String::new(),
    };
    let note = renamed.map_or(String::new(), |(theirs, ours)| {
        format!("CodeNarc's {theirs} is {ours} here.\n\n")
    });
    print_raw(&format!(
        "{note}{name}: {description}\n\nOn by default: {d}. Here: {here}. {fix}\n\nWhy: {why}\n\nFlagged{with}:\n{bad}\n\nInstead:\n{good}\n\n{options}{set}{other} in .groovyfmt.toml:\n    [lint]\n    {name} = {setting}\n",
        name = r.name,
        description = r.description,
        d = if r.default { "yes" } else { "no" },
        why = r.why,
        bad = indent(r.bad),
        good = indent(r.good),
    ));
    let other = cfg
        .file
        .as_ref()
        .filter(|f| groovyfmt::codenarc::for_npm(f));
    if let Some(f) = other {
        let cwd = std::env::current_dir().unwrap_or_default();
        let f = shown(f.strip_prefix(cwd).unwrap_or(f));
        print_raw(&format!(
            "\nThe settings here come from {f}, which a .groovyfmt.toml replaces. To start from them:\n    groovyfmt --import-codenarc {} > .groovyfmt.toml\n",
            config::shell_word(&f)
        ));
    }
    0
}

/// `--import-codenarc`: the config on stdout, with `-v` each rule's source on stderr.
fn import_codenarc(a: &Args) -> i32 {
    let im = codenarc::import(&a.paths).unwrap_or_else(|e| die(e));
    // text from the files (values, statements in notes) can't carry terminal controls
    let shown = |s: String| s.lines().map(|l| printable(l) + "\n").collect::<String>();
    if a.verbose {
        eprint!("{}", shown(im.details()));
    }
    let _hold = lint::pattern::hold();
    let toml = im.toml();
    if lint::pattern::over() {
        let names: Vec<_> = a.paths.iter().map(|p| self::shown(p)).collect();
        die(format!(
            "{}: {}",
            names.join(", "),
            lint::pattern::too_much()
        ));
    }
    print_raw(&shown(toml));
    let npm = a.paths.iter().filter(|p| codenarc::for_npm(p));
    let mut dirs = npm.map(|p| match p.parent() {
        Some(d) if d != Path::new("") => d,
        _ => Path::new("."),
    });
    if dirs.any(has_nextflow) {
        say(
            "#\n# There are Nextflow files (*.nf) here. npm-groovy-lint takes them, and so does groovyfmt as long as\n# it reads npm-groovy-lint's configuration. With a .groovyfmt.toml it doesn't look for them.",
        );
    }
    0
}

fn rules(cfg: &Config) -> i32 {
    for r in RULES {
        let severity = cfg.severity(r.name);
        let on = if severity.is_some() { "on " } else { "off" };
        // a severity other than the usual one, and where a state other than the default is
        // from, go last, so the other columns stay put
        let notes: Vec<String> = severity
            .filter(|s| *s != Severity::Warning)
            .map(|s| s.name().to_string())
            .into_iter()
            .chain(cfg.source(r.name))
            .collect();
        let notes = if notes.is_empty() {
            String::new()
        } else {
            format!(" [{}]", notes.join(", "))
        };
        let options = cfg.options.shown(r.name);
        let options = options.map_or(String::new(), |o| format!(" {o}"));
        say(&format!(
            "{on}  {:<22} {}{options}{notes}",
            r.name, r.description
        ));
    }
    0
}

/// The config for `--rules` and `--stdin`: the one formatting the file at `--stdin-filepath`
/// from disk would use, else the working directory's.
fn one_config(res: &mut Resolver, a: &Args) -> Arc<Config> {
    let cfg = match &a.stdin_filepath {
        Some(p) => res.of(p),
        None => res.dir(&std::env::current_dir().unwrap_or_default()),
    }
    .unwrap_or_else(|e| die(e));
    if a.verbose {
        report([&*cfg]);
    }
    cfg
}

fn read_stdin() -> Vec<u8> {
    let mut src = Vec::new();
    if let Err(e) = std::io::stdin().read_to_end(&mut src) {
        die(format!("reading stdin: {e}"));
    }
    src
}

/// `--lint --stdin`: stdin linted as the file at `--stdin-filepath` would be, through the
/// same code and with the same output. Without a path it is `<stdin>` in the working
/// directory, and rules that go by a file's name don't apply.
fn lint_stdin(res: &mut Resolver, a: &Args) -> i32 {
    let bytes = read_stdin();
    let src = if bytes.len() as u64 > groovyfmt::MAX_FILE_BYTES {
        Err("larger than 10 MB")
    } else {
        String::from_utf8(bytes).map_err(|_| "not valid UTF-8")
    };
    let given = a.stdin_filepath.as_deref();
    let (mut files, mut cfgs) = (Vec::new(), Configs::new());
    if !given.is_some_and(|p| res.excluded(p).unwrap_or_else(|e| die(e))) {
        let path = given.unwrap_or(Path::new("<stdin>")).to_path_buf();
        cfgs.insert(path.clone(), one_config(res, a));
        files.push(path);
    }
    let code = lint_files(
        &files,
        &HashMap::new(),
        &cfgs,
        a,
        None,
        res.fixed(),
        Some(&src),
    );
    notices(cfgs.values().map(|c| &**c), true);
    code
}

fn stdin(res: &mut Resolver, a: &Args) -> i32 {
    let src = read_stdin();
    let path = a.stdin_filepath.as_deref();
    // excluded: hand the buffer back byte for byte, so editors and hooks see no change
    if path.is_some_and(|p| res.excluded(p).unwrap_or_else(|e| die(e))) {
        return std::io::stdout().write_all(&src).map_or(2, |_| 0);
    }
    let cfg = one_config(res, a);
    let src = String::from_utf8(src)
        .unwrap_or_else(|_| die("reading stdin: stream did not contain valid UTF-8"));
    let formatted = format_some(&src, &cfg.style.of(path.unwrap_or(Path::new(""))), &a.lines);
    notices([&*cfg], false);
    if let Some(why) = groovyfmt::wrap::take_fallback().filter(|_| a.verbose) {
        let name = path.map_or_else(|| "<stdin>".to_string(), shown);
        eprintln!("not wrapped {name}: {why}");
    }
    let out = match formatted {
        Outcome::Unchanged => src,
        Outcome::Formatted(out) => out,
        Outcome::Skipped(why) => {
            let name = path.map_or_else(|| "<stdin>".to_string(), shown);
            let github = a.format == OutputFormat::Github;
            if github {
                let message = format!("Not formatted: {why}");
                eprintln!("{}", report::github("error", &name, None, None, &message));
            } else {
                eprintln!("groovyfmt: {name}: not formatted: {why}");
            }
            let at = path.unwrap_or(Path::new(""));
            report_syntax(&name, &syntax::check(at, &src), github, to_stderr);
            std::process::exit(2);
        }
    };
    std::io::stdout().write_all(out.as_bytes()).map_or(2, |_| 0)
}

fn fmt(files: &[PathBuf], links: &HashMap<PathBuf, PathBuf>, cfgs: &Configs, a: &Args) -> i32 {
    let t = Instant::now();
    let check = a.mode == Mode::Check;
    let mut out = Out::new(a.format, a.verbose || a.strict);
    let want_diag = out.listed || !out.text();
    // Each worker writes (or, for --check, drops) the new text itself, so no more than one
    // output per thread is alive at once; only the small per-file results are kept, and
    // they're reported below in input order.
    let results = par_map(files, |p| {
        let real = links.get(p).map_or(p, PathBuf::as_path);
        let (src, id) = match read_as(real, p)? {
            Ok(read) => read,
            Err(why) => return Ok((Err((why, Diag::default())), None)),
        };
        let formatted = format_some(&src, &cfgs[p].style.of(p), &a.lines);
        let fallback = groovyfmt::wrap::take_fallback();
        let r = match formatted {
            Outcome::Unchanged => Ok(None),
            Outcome::Skipped(why) => Err((why, diag_if(want_diag, p, &src))),
            Outcome::Formatted(out) if check => {
                Ok(Some((Ok(()), a.diff.then(|| patch_for(p, &src, &out)))))
            }
            Outcome::Formatted(out) => Ok(Some((write_atomic(real, &out, id), None))),
        };
        Ok((r, fallback))
    });
    let mut changed = 0usize;
    for (path, r) in files.iter().zip(results) {
        // `max_line_length` was set but the file was formatted without wrapping: worth knowing
        let r = r.map(|(r, fallback)| {
            if let Some(why) = fallback.filter(|_| out.listed) {
                eprintln!("not wrapped {}: {why}", shown(path));
            }
            r
        });
        match r {
            Err(e) => out.error(path, &e),
            Ok(Ok(None)) => out.file(path, "unchanged", None, Vec::new()),
            Ok(Err((why, diag))) => out.skip(path, why, diag),
            Ok(Ok(Some((written, patch)))) => {
                // a file whose write failed is an error, not reformatted
                if let Err(e) = written {
                    out.error(path, &e.to_string());
                    continue;
                }
                changed += 1;
                if let Some(patch) = patch {
                    print_raw(&patch);
                } else if !out.text() {
                    let status = if check {
                        "would_reformat"
                    } else {
                        "reformatted"
                    };
                    out.file(path, status, None, Vec::new());
                } else if check && a.format == OutputFormat::Github {
                    let message = "File is not formatted. Run groovyfmt to fix.";
                    say(&report::github("error", &shown(path), None, None, message));
                } else if check {
                    say(&shown(path));
                }
            }
        }
    }
    let verb = if check {
        "would reformat"
    } else {
        "reformatted"
    };
    let summary = format!("{verb} {changed} of {} files", files.len());
    out.finish(
        summary,
        a.verbose.then_some(t),
        check && changed > 0,
        a.strict,
    )
}

/// One file's lint result: the violations (after any fix), and with `--fix` what was fixed,
/// why a fix was refused, and whether the write failed.
struct Linted {
    violations: Vec<lint::Violation>,
    fixed: Vec<lint::Violation>,
    refused: Option<&'static str>,
    written: std::io::Result<()>,
    /// `--lint --fix --diff`: the patch, instead of writing
    patch: Option<String>,
    /// Violations the baseline held back, and its entries for this file that matched nothing
    held: usize,
    stale: usize,
    /// `--write-baseline`: the file's baseline path and its violations' keys
    keys: Option<(String, baseline::Keys)>,
    /// For a format that prints them, each violation's fingerprint and index in the file
    prints: Vec<(String, usize)>,
}

/// The baseline file for a file governed by `cfg`: `--baseline` (`''` for none), else the
/// config's, which must stay in the config's directory (an error, exit 2, otherwise).
fn baseline_file(a: &Args, cfg: &Config) -> Option<PathBuf> {
    baseline::file_for(cfg, a.baseline.as_deref()).unwrap_or_else(|e| die(e))
}

/// `stdin`: the text of the one file in `files`, or why it is skipped, instead of reading it.
fn lint_files(
    files: &[PathBuf],
    links: &HashMap<PathBuf, PathBuf>,
    cfgs: &Configs,
    a: &Args,
    writing: Option<&Path>,
    fixed: Option<Config>,
    stdin: Option<&Result<String, &'static str>>,
) -> i32 {
    let stats_only = a.mode == Mode::LintStats;
    let t = Instant::now();
    // each project's other files, which may use a private member reported as unused
    let projects = lint::Projects::new(fixed);
    let mut out = Out::new(a.format, a.verbose || a.strict);
    // each file's baseline and its path in it; each baseline file is read once, and one that
    // can't be read or isn't a valid baseline is an error
    let mut loaded: HashMap<PathBuf, Arc<Baseline>> = HashMap::new();
    let mut load = |f: &Path| {
        loaded
            .entry(f.to_path_buf())
            .or_insert_with(|| Arc::new(Baseline::load(f).unwrap_or_else(|e| die(e))))
            .clone()
    };
    let bases: HashMap<&Path, (Arc<Baseline>, String)> = match writing {
        // writing: the whole of every file is recorded, relative to the file written
        Some(target) => files
            .iter()
            .filter_map(|p| {
                let Some(rel) = baseline::name_in(p, target) else {
                    eprintln!(
                        "groovyfmt: warning: {}: the name isn't UTF-8, so its violations aren't recorded in the baseline",
                        shown(p)
                    );
                    return None;
                };
                Some((p.as_path(), (Arc::new(Baseline::default()), rel)))
            })
            .collect(),
        // a file whose name isn't UTF-8 has no entries: all of its violations are reported
        None => files
            .iter()
            .filter_map(|p| {
                let f = baseline_file(a, &cfgs[p])?;
                Some((p.as_path(), (load(&f), baseline::name_in(p, &f)?)))
            })
            .collect(),
    };
    let want_diag = out.listed || !out.text();
    let results = par_map(files, |p| {
        // with --fix, as when formatting: a named link's target is read and rewritten
        let real = links.get(p).map_or(p, PathBuf::as_path);
        let read = match stdin {
            Some(src) => src.clone().map(|s| (s, Default::default())),
            None => read_as(real, p)?,
        };
        let (src, id) = match read {
            Ok(read) => read,
            Err(why) => return Ok(Err((why, Diag::default()))),
        };
        let cfg = &cfgs[p];
        // no name to go by when stdin has none
        let name = if stdin.is_some() && a.stdin_filepath.is_none() {
            Path::new("")
        } else {
            p
        };
        let violations = match lint::run(name, real, &src, cfg, &projects) {
            Ok(vs) => vs,
            Err(why) => return Ok(Err((why, diag_if(want_diag, name, &src)))),
        };
        // with too much work for the patterns, a report with a fix can be missing here
        let refused = lint::refused();
        let mut r = Linted {
            violations,
            fixed: Vec::new(),
            refused: None,
            written: Ok(()),
            patch: None,
            held: 0,
            stale: 0,
            keys: None,
            prints: Vec::new(),
        };
        let mut new_text: Option<String> = None;
        if a.fix {
            // a violation the baseline has on a line like this one is left alone
            let base = bases.get(&p);
            let wanted = |v: &lint::Violation, text: &str| {
                cfg.rule_enabled(v.rule)
                    && a.fix_rules
                        .as_ref()
                        .is_none_or(|(only, names)| names.contains(&v.rule) == *only)
                    && !base.is_some_and(|(b, rel)| b.covers_line(rel, v.rule, text, v.line))
            };
            let compile = cfg.gradle_compile_replacement.as_deref();
            // most files have nothing to fix, and `fix` would lint them again to say so
            let any = refused
                || r.violations
                    .iter()
                    .any(|v| v.fix.is_some() && wanted(v, &src));
            let fixed = if any {
                let cx = projects.gradle_context().for_config(cfg);
                fix::fix(p, &src, compile, &cx, wanted)
            } else {
                Fix::Nothing
            };
            match fixed {
                Fix::Nothing => {}
                Fix::Refused(why) => r.refused = Some(why),
                Fix::Fixed(text, fixed) => {
                    if a.diff {
                        r.patch = Some(patch_for(p, &src, &text));
                    } else {
                        r.written = write_atomic(real, &text, id);
                    }
                    if r.written.is_ok() {
                        // the fix checked that the fixed text lints
                        r.violations =
                            lint::run(p, real, &text, cfg, &projects).unwrap_or_default();
                        r.fixed = fixed;
                        new_text = Some(text);
                    }
                }
            }
        }
        let text = new_text.as_deref().unwrap_or(&src);
        if let Some((b, rel)) = bases.get(&p) {
            if writing.is_some() {
                r.keys = Some((rel.clone(), baseline::keys(text, &r.violations)));
            } else {
                let (kept, held, stale) = b.filter(rel, text, std::mem::take(&mut r.violations));
                (r.violations, r.held, r.stale) = (kept, held, stale);
            }
        }
        if a.format.fingerprints() {
            // the index counts the ones the baseline holds, so adopting one changes none
            let base = bases.get(&p);
            let held = |rule: &str, fp: &str| base.map_or(0, |(b, rel)| b.count(rel, rule, fp));
            r.prints = baseline::keys(text, &r.violations)
                .into_iter()
                .map(|(rule, fp, i)| {
                    let i = i + held(&rule, &fp);
                    (fp, i)
                })
                .collect();
        }
        Ok(Ok(r))
    });
    let mut total = 0usize;
    let mut by_rule: BTreeMap<&str, usize> = BTreeMap::new();
    let mut by_severity: BTreeMap<Severity, usize> = BTreeMap::new();
    // violations that fail the run, and ones below the fail level
    let (mut failing, mut below, mut level_set) = (0usize, 0usize, a.fail_on.is_some());
    let (mut fixed_files, mut fixed_by_rule) = (0usize, BTreeMap::<&str, usize>::new());
    let (mut held, mut stale) = (0usize, 0usize);
    // --write-baseline: the entries, and the files they cover
    let (mut entries, mut recorded) = (Vec::new(), std::collections::BTreeSet::new());
    for (path, r) in files.iter().zip(results) {
        match r {
            Err(e) => out.error(path, &e),
            Ok(Err((why, diag))) => out.skip(path, why, diag),
            Ok(Ok(r)) => {
                if let Err(e) = &r.written {
                    out.error(path, &e.to_string());
                    continue;
                }
                fixed_files += usize::from(!r.fixed.is_empty());
                (held, stale) = (held + r.held, stale + r.stale);
                if let Some((rel, keys)) = r.keys {
                    entries.extend(
                        keys.into_iter()
                            .map(|(rule, fp, i)| (rel.clone(), rule, fp, i)),
                    );
                    recorded.insert(rel);
                    continue;
                }
                for v in &r.fixed {
                    *fixed_by_rule.entry(v.rule).or_default() += 1;
                }
                let refused = r.refused.map(|why| format!("not fixed: {why}"));
                if let Some(why) = &refused
                    && out.text()
                {
                    eprintln!("{} {why}", shown(path));
                }
                if let Some(patch) = &r.patch {
                    print_raw(patch);
                }
                let vs = r.violations;
                total += vs.len();
                let cfg = &cfgs[path];
                let severity =
                    |v: &lint::Violation| cfg.severity(v.rule).unwrap_or(Severity::Warning);
                level_set |= cfg.fail_on.is_some();
                let level = a.fail_on.or(cfg.fail_on).unwrap_or(Some(Severity::Info));
                let fails = |v: &&lint::Violation| level.is_some_and(|l| severity(v) >= l);
                let n = vs.iter().filter(fails).count();
                (failing, below) = (failing + n, below + vs.len() - n);
                if a.diff {
                    // nothing was written, so the fixable violations are still there
                    failing += r.fixed.iter().filter(fails).count();
                }
                for v in &vs {
                    *by_rule.entry(v.rule).or_default() += 1;
                    *by_severity.entry(severity(v)).or_default() += 1;
                }
                if !out.text() {
                    let status = if r.fixed.is_empty() {
                        "unchanged"
                    } else {
                        "fixed"
                    };
                    let mut prints = r.prints.into_iter();
                    let diagnostics = vs
                        .into_iter()
                        .map(|v| {
                            let s = severity(&v);
                            lint_diagnostic(v, s, prints.next())
                        })
                        .collect();
                    out.file(path, status, refused.as_deref(), diagnostics);
                    continue;
                }
                for v in vs {
                    // with --diff, stdout is the patch alone
                    if stats_only || a.diff {
                        continue;
                    }
                    let message = printable(&v.message);
                    let severity = severity(&v);
                    say(&if a.format == OutputFormat::Github {
                        let at = Some((v.line, v.col));
                        report::github(severity.github(), &shown(path), at, Some(v.rule), &message)
                    } else {
                        let fixable = if v.fix.is_some() { " (fixable)" } else { "" };
                        // after the message, so whatever reads `path:line:col: Rule: ` still does
                        let severity = match severity {
                            Severity::Warning => String::new(),
                            s => format!(" ({})", s.name()),
                        };
                        format!(
                            "{}:{}:{}: {}: {message}{severity}{fixable}",
                            shown(path),
                            v.line,
                            v.col,
                            v.rule
                        )
                    });
                }
            }
        }
    }
    if a.fix && out.text() {
        let n: usize = fixed_by_rule.values().sum();
        let parts: Vec<_> = fixed_by_rule
            .iter()
            .map(|(r, n)| format!("{r} {n}"))
            .collect();
        let rules = if parts.is_empty() {
            String::new()
        } else {
            format!(" ({})", parts.join(", "))
        };
        let verb = if a.diff { "would fix" } else { "fixed" };
        eprintln!("{verb} {n} violations in {fixed_files} files{rules}");
    }
    if let Some(target) = writing {
        // entries for files this run didn't lint (or couldn't parse) are kept
        let old = if target.exists() {
            Baseline::load(target).unwrap_or_else(|e| die(e))
        } else {
            Baseline::default()
        };
        let n = entries.len();
        let doc = baseline::write(entries, &old, &recorded);
        if let Err(e) = write_new(target, &doc) {
            eprintln!("groovyfmt: {}: {e}", shown(target));
            return 2;
        }
        eprintln!(
            "wrote {n} violations in {} files to {}",
            recorded.len(),
            shown(target)
        );
        return if out.failed {
            2
        } else {
            i32::from(a.strict && out.skipped > 0)
        };
    }
    let mut summary = format!("{total} violations in {} files", files.len());
    if !by_rule.is_empty() {
        let parts: Vec<_> = by_rule.iter().map(|(r, n)| format!("{r} {n}")).collect();
        summary += &format!(" ({})", parts.join(", "));
    }
    // all warnings, as they are unless the config says otherwise, needs no saying
    if by_severity.keys().any(|s| *s != Severity::Warning) {
        for (s, n) in by_severity.iter().rev() {
            summary += &format!(", {n} {}", s.name());
        }
    }
    if below > 0 {
        summary += &format!(", {below} below the fail level");
    }
    if held > 0 {
        summary += &format!(", {held} in the baseline");
    }
    if stale > 0 {
        summary += &format!(", {stale} stale baseline entries (--write-baseline drops them)");
    }
    if !bases.is_empty() {
        out.extra = vec![("baselined", held), ("stale_baseline_entries", stale)];
    }
    if level_set {
        out.extra.push(("below_fail_level", below));
    }
    // with --strict, a stale baseline fails too, so it can only shrink
    let found = failing > 0 || (a.strict && stale > 0);
    out.finish(
        summary,
        (a.verbose || stats_only).then_some(t),
        found,
        a.strict,
    )
}

/// `--syntax`: parse only, and report every file that doesn't parse cleanly.
fn syntax(files: &[PathBuf], a: &Args) -> i32 {
    let t = Instant::now();
    let results = par_map(files, |p| {
        read(p).map(|src| src.map(|s| syntax::check(p, &s)))
    });
    let mut out = Out::new(a.format, a.verbose || a.strict);
    let mut bad = 0usize;
    for (path, r) in files.iter().zip(results) {
        match r {
            Err(e) => out.error(path, &e),
            Ok(Err(why)) => out.skip(path, why, Diag::default()),
            Ok(Ok((_, 0))) => out.file(path, "unchanged", None, Vec::new()),
            Ok(Ok(diag)) => {
                bad += 1;
                if out.text() {
                    report_syntax(&shown(path), &diag, a.format == OutputFormat::Github, say);
                }
                out.file(path, "skipped", Some(PARSE_ERROR), parse_diagnostics(diag));
            }
        }
    }
    let summary = format!("could not parse {bad} of {} files", files.len());
    out.finish(summary, a.verbose.then_some(t), bad > 0, a.strict)
}

/// Development: corpus report with an idempotence probe.
fn stats(files: &[PathBuf], cfgs: &Configs) -> i32 {
    let t = Instant::now();
    let results = par_map(files, |p| {
        let src = match read(p)? {
            Ok(src) => src,
            Err(why) => return Ok((0, Outcome::Skipped(why), false, 0)),
        };
        let style = &cfgs[p].style.of(p);
        let out = format(&src, style);
        let nonidem =
            matches!(&out, Outcome::Formatted(o) if format(o, style) != Outcome::Unchanged);
        let lines = match &out {
            Outcome::Formatted(o) => lines_changed(&src, o),
            _ => 0,
        };
        Ok((src.len(), out, nonidem, lines))
    });
    let (mut bytes, mut unchanged, mut changed, mut nonidem, mut lines, mut skipped) =
        (0, 0, 0, 0, 0, 0);
    for (path, r) in files.iter().zip(results) {
        let Ok((len, out, ni, l)) = r else {
            skipped += 1;
            continue;
        };
        bytes += len;
        lines += l;
        match out {
            Outcome::Unchanged => unchanged += 1,
            Outcome::Formatted(_) => changed += 1,
            Outcome::Skipped(_) => skipped += 1,
        }
        if ni {
            nonidem += 1;
            say(&format!("NONIDEMPOTENT {}", shown(path)));
        }
    }
    let secs = t.elapsed().as_secs_f64();
    say(&format!(
        "files={} unchanged={unchanged} formatted={changed} lines_changed={lines} nonidempotent={nonidem} skipped={skipped} MB={:.1} secs={secs:.2}",
        files.len(),
        bytes as f64 / 1e6
    ));
    // nothing formatted or left as it was: a wrong directory, or a parser that reads nothing
    i32::from(nonidem > 0 || unchanged + changed == 0)
}

/// Lines that differ between `src` and its formatted text `out`.
fn lines_changed(src: &str, out: &str) -> usize {
    src.lines().zip(out.lines()).filter(|(a, b)| a != b).count()
        + src.lines().count().abs_diff(out.lines().count())
}

/// `--suggest-style` candidates as (indent, continuation_indent, use_tabs), simplest first:
/// the defaults, then one key, then two. A tie on files unchanged goes to the one changing
/// fewer lines, then to the earlier one.
const CANDIDATES: [(usize, Option<usize>, bool); 6] = [
    (4, None, false),
    (2, None, false),
    (4, None, true),
    (4, Some(8), false),
    (2, Some(4), false),
    (4, Some(8), true),
];

/// The config lines for a candidate; none for the defaults.
fn style_lines((indent, continuation, tabs): (usize, Option<usize>, bool)) -> Vec<String> {
    let mut v = Vec::new();
    if indent != 4 {
        v.push(format!("indent = {indent}"));
    }
    if let Some(c) = continuation {
        v.push(format!("continuation_indent = {c}"));
    }
    if tabs {
        v.push("use_tabs = true".into());
    }
    v
}

/// Format every file under each candidate style in memory, keeping each file's other config
/// settings, and print the config lines for the one leaving the most files unchanged.
fn suggest_style(files: &[PathBuf], cfgs: &Configs) -> i32 {
    if files.is_empty() {
        die("no Groovy files found, nothing to suggest");
    }
    let t = Instant::now();
    // per file and candidate: `None` when skipped, else whether the file changes and how
    // many lines do (0 when only the final newline does)
    let results = par_map(files, |p| {
        let src = match read(p)? {
            Ok(src) => src,
            Err(_) => return Ok([None; CANDIDATES.len()]),
        };
        // ponytail: one full format per candidate, about 6x a --check run; parsing the
        // input once for all candidates would save roughly 40% if this ever matters
        Ok(CANDIDATES.map(|(indent, continuation, use_tabs)| {
            // indent styles only: wrapping would make every candidate change long lines
            let style = Style {
                indent,
                continuation,
                use_tabs,
                max_line_length: None,
                ..cfgs[p].style.of(p)
            };
            match format(&src, &style) {
                Outcome::Unchanged => Some((false, 0)),
                Outcome::Formatted(out) => Some((true, lines_changed(&src, &out))),
                Outcome::Skipped(_) => None,
            }
        }))
    });
    let mut tally = [(0usize, 0usize, 0usize); CANDIDATES.len()]; // unchanged, changed, lines
    let (mut measured, mut failed) = (0usize, false);
    for r in results {
        let per = r.unwrap_or_else(|e| {
            eprintln!("groovyfmt: {e}");
            failed = true;
            [None; CANDIDATES.len()]
        });
        measured += usize::from(per.iter().any(Option::is_some));
        for (c, l) in tally.iter_mut().zip(per) {
            match l {
                Some((false, _)) => c.0 += 1,
                Some((true, l)) => (c.1, c.2) = (c.1 + 1, c.2 + l),
                None => {}
            }
        }
    }
    if measured == 0 {
        die(format!(
            "none of the {} files could be formatted, nothing to suggest",
            files.len()
        ));
    }
    let best = (0..CANDIDATES.len())
        .max_by_key(|&i| {
            use std::cmp::Reverse;
            (tally[i].0, Reverse(tally[i].2), Reverse(i))
        })
        .unwrap_or(0);
    eprintln!("  {:<42} {:>7} {:>7}", "style", "files", "lines");
    for (i, (c, (_, changed, lines))) in CANDIDATES.iter().zip(tally).enumerate() {
        let name = style_lines(*c).join(", ");
        let name = if name.is_empty() { "defaults" } else { &name };
        let mark = if i == best { "*" } else { " " };
        eprintln!("{mark} {name:<42} {changed:>7} {lines:>7}");
    }
    eprintln!(
        "files: files changed, of {} ({} skipped under every style); lines: lines changed; in {:.2}s",
        files.len(),
        files.len() - measured,
        t.elapsed().as_secs_f64()
    );
    let lines = style_lines(CANDIDATES[best]);
    let unchanged = format!("{} of {} files unchanged", tally[best].0, files.len());
    if lines.is_empty() {
        say(&format!("# the defaults fit best: {unchanged}"));
    } else {
        say(&format!(
            "# suggested by groovyfmt --suggest-style: {unchanged}"
        ));
        for l in lines {
            say(&l);
        }
    }
    if failed { 2 } else { 0 }
}

/// Development: "<parent kind>\t<ERROR|MISSING x>\t<line>\t<path:line>" per file that fails to parse.
fn errors(files: &[PathBuf]) -> i32 {
    let rows = par_map(files, |p| {
        let Ok(src) = read(p)? else { return Ok(None) };
        let tree = groovyfmt::nextflow::parse(p, &src).0;
        let Some((e, parent)) = groovyfmt::first_error(&tree) else {
            return Ok(None);
        };
        let line = src.lines().nth(e.start_position().row).unwrap_or("").trim();
        let parent = parent.map_or("-", |p| p.kind());
        let kind = if e.is_missing() {
            format!("MISSING {}", e.kind())
        } else {
            "ERROR".into()
        };
        Ok(Some(format!(
            "{parent}\t{kind}\t{}\t{}:{}",
            printable(&line.chars().take(100).collect::<String>()),
            shown(p),
            e.start_position().row + 1
        )))
    });
    for r in rows.into_iter().flatten().flatten() {
        say(&r);
    }
    0
}

/// Development: dump each file's parse tree.
fn tree(files: &[PathBuf]) -> i32 {
    for f in files {
        match read(f) {
            Ok(Ok(src)) => say(&groovyfmt::nextflow::parse(f, &src).0.root_node().to_sexp()),
            Ok(Err(why)) => eprintln!("groovyfmt: {}: {why}", shown(f)),
            Err(e) => eprintln!("groovyfmt: {e}"),
        }
    }
    0
}
