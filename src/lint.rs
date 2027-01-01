//! Native lint rules, named after their CodeNarc equivalents so CI configs map across.
//! Files with parse errors are not linted (a broken tree would produce false positives).

use std::path::Path;
use tree_sitter::Node;

#[derive(Clone, Copy)]
pub struct Rule {
    pub name: &'static str,
    pub default: bool,
    pub description: &'static str,
    /// Why it matters, for `--explain`.
    pub why: &'static str,
    /// Code it flags, and the same code without the problem.
    pub bad: &'static str,
    pub good: &'static str,
    /// Whether `--lint --fix` fixes it.
    pub fixable: bool,
}

/// How serious a rule's violations are: `[lint] Rule = "error"`, and `warning` for `true` and
/// for a rule the config doesn't name. Ordered, so a fail level is a comparison.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    Info,
    Warning,
    Error,
}

/// `--fail-on` and `[lint] fail_on`: violations of this severity or a higher one fail the run;
/// with `None`, none do.
pub type FailOn = Option<Severity>;

impl Severity {
    /// As the config, the text output and JSON name it.
    pub fn name(self) -> &'static str {
        match self {
            Severity::Info => "info",
            Severity::Warning => "warning",
            Severity::Error => "error",
        }
    }

    pub fn parse(s: &str) -> Option<Severity> {
        [Severity::Info, Severity::Warning, Severity::Error]
            .into_iter()
            .find(|v| v.name() == s)
    }

    /// A fail level by name: a severity or `none`.
    pub fn parse_fail_on(s: &str) -> Option<FailOn> {
        match s {
            "none" => Some(None),
            s => Severity::parse(s).map(Some),
        }
    }

    /// SARIF's `level`.
    pub fn sarif(self) -> &'static str {
        match self {
            Severity::Info => "note",
            s => s.name(),
        }
    }

    /// GitHub's workflow command for an annotation.
    pub fn github(self) -> &'static str {
        match self {
            Severity::Info => "notice",
            s => s.name(),
        }
    }

    /// The Language Server Protocol's DiagnosticSeverity.
    pub fn lsp(self) -> u8 {
        match self {
            Severity::Error => 1,
            Severity::Warning => 2,
            Severity::Info => 3,
        }
    }
}

/// Rules with `fixable: false` whose reports `--lint --fix` fixes only in some cases.
pub const PARTLY_FIXABLE: &[&str] = &[
    "ExplicitCallToEqualsMethod",
    "GradleRemovedApi",
    "UnnecessarySelfAssignment",
];

/// Every rule, named after its CodeNarc equivalent so existing configs map across: each
/// module's own, in this order, which shows in `--rules`, docs/lint.md and SARIF's rule
/// indices.
pub const RULES: &[Rule] = &concat::<{ count(PARTS) }>(PARTS);

const PARTS: &[&[Rule]] = &[
    general::RULES,
    suppress::RULES,
    imports::RULES,
    basic::RULES,
    unused::RULES,
    jenkins::RULES,
    gradle::RULES,
    spock::RULES,
    basic::LATE_RULES,
    exceptions::RULES,
    concurrency::RULES,
    security::RULES,
    serialization::RULES,
    logging::RULES,
    design::RULES,
    calls::RULES,
    junit::RULES,
    naming::RULES,
    sizes::RULES,
    generic::RULES,
    layout::RULES,
    braces::RULES,
    unnecessary::RULES,
    conventions::RULES,
    duplicates::RULES,
    shorter::RULES,
    simplify::RULES,
    explicit::RULES,
    avoided::RULES,
    style::RULES,
    classes::RULES,
    javadoc::RULES,
    grails::RULES,
    unit_tests::RULES,
];

/// CodeNarc's rules that have another name here, with that name.
pub const OTHER_NAMES: &[(&str, &str)] = &[("SpockMissingAssert", "SpockUnassertedCondition")];

/// The name that CodeNarc's rule `name` has here.
pub(crate) fn our_name(name: &str) -> &str {
    let other = OTHER_NAMES.iter().find(|(theirs, _)| *theirs == name);
    other.map_or(name, |(_, ours)| ours)
}

/// The presets `[lint] extends` takes. What each holds is worked out from the rule table
/// (`in_preset`), never listed, so a new rule is in the right ones by its `default` and name.
pub const PRESETS: &[&str] = &["recommended", "all", "gradle", "jenkins", "spock"];

/// Whether `preset` turns `rule` on: `recommended` the rules on by default, `all` every
/// rule, and the others every rule, on by default or not, whose name starts with theirs
/// (`GradleJcenter`), as each rule about one of those tools does.
pub fn in_preset(preset: &str, rule: &Rule) -> bool {
    match preset {
        "recommended" => rule.default,
        "all" => true,
        "gradle" => rule.name.starts_with("Gradle"),
        "jenkins" => rule.name.starts_with("Jenkins"),
        "spock" => rule.name.starts_with("Spock"),
        _ => false,
    }
}

const fn count(parts: &[&[Rule]]) -> usize {
    let (mut n, mut i) = (0, 0);
    while i < parts.len() {
        n += parts[i].len();
        i += 1;
    }
    n
}

const fn concat<const N: usize>(parts: &[&[Rule]]) -> [Rule; N] {
    let mut out = [parts[0][0]; N];
    let (mut k, mut i) = (0, 0);
    while i < parts.len() {
        let mut j = 0;
        while j < parts[i].len() {
            out[k] = parts[i][j];
            (k, j) = (k + 1, j + 1);
        }
        i += 1;
    }
    out
}

pub(crate) mod ast;
mod avoided;
mod basic;
mod braces;
mod calls;
mod classes;
mod concurrency;
mod conventions;
mod declared;
mod design;
mod duplicates;
mod elsewhere;
mod exceptions;
mod explicit;
mod general;
mod generic;
mod gradle;
mod grails;
mod imports;
mod javadoc;
mod jenkins;
mod junit;
mod layout;
mod logging;
mod naming;
pub mod options;
pub mod pattern;
mod security;
mod serialization;
mod shorter;
mod simplify;
mod sizes;
mod spock;
mod style;
mod suppress;
mod themes;
mod unit_tests;
mod unnecessary;
mod unused;

pub(crate) use ast::{Source, loose_lines};
pub(crate) use elsewhere::in_project;
pub use elsewhere::{Context, Projects};
use general::{constant_value, has_interpolation, is_empty_block, is_literal, rebound, words};
pub(crate) use general::{
    dollar_names, dotted, ends_full_name, hubitat_include, import_has, import_name,
    import_property_names, joins_declaration,
};
pub(crate) use gradle::{Stamp, same_assignment, same_call, stamp};
pub(crate) use jenkins::library_step;
#[cfg(test)]
pub(crate) use pattern::done as work_done;
pub(crate) use pattern::fixing;
pub use pattern::refused;

#[derive(Clone, Debug, PartialEq)]
pub struct Violation {
    pub line: usize, // 1-based
    pub col: usize,  // 1-based, in characters
    /// Where the flagged node ends: the line, and the column just after its last character.
    pub end_line: usize,
    pub end_col: usize,
    pub rule: &'static str,
    pub message: String,
    /// What `--fix` does to fix it, for the rules it fixes: delete the `;`, or the import's
    /// whole lines when nothing else is on them; replace a removed Gradle configuration's
    /// name; rewrite a Gradle statement.
    pub fix: Option<Edit>,
    /// The bytes of the flagged code, so `--fix` can tell a report that goes with a deleted
    /// line (an unused import that is also unnecessary) from one that changed.
    pub span: std::ops::Range<usize>,
    /// UnusedPrivateField and UnusedPrivateMethod: the type declaring the member (`None`
    /// at a script's top level), which another file must name to use it
    pub owner: Option<String>,
    /// UnusedMethodParameter and its private form: the line the method starts on, where CodeNarc
    /// reports it, so a comment that suppresses CodeNarc's report is there.
    pub method_line: Option<usize>,
}

/// `--fix`'s change for one violation: the bytes `range` become `with` (empty: deleted).
#[derive(Debug, Clone, PartialEq)]
pub struct Edit {
    pub range: std::ops::Range<usize>,
    pub with: String,
}

pub fn lint(src: &str) -> Result<Vec<Violation>, &'static str> {
    lint_file(Path::new(""), src)
}

/// Fixes that depend on the config: with `gradle_compile_replacement` set (`compile`),
/// GradleRemovedConfiguration on a `compile` dependency replaces the name with it.
pub fn opt_in_fixes(vs: &mut [Violation], src: &str, compile: Option<&str>) {
    if let Some(with) = compile {
        gradle::opt_in_compile(vs, src, with);
    }
}

/// Whether `rule` is on the layout of the code only.
pub(crate) fn is_layout(rule: &str) -> bool {
    layout::holds(rule) || braces::holds(rule)
}

/// Whether the fix of another rule can change what `rule` reports, without anything being
/// wrong: how the code is laid out, how long it is, what is a duplicate, what comes first,
/// whether a `return` can be added, or whether two calls are written the same.
pub(crate) fn depends_on_the_rest(rule: &str) -> bool {
    is_measure(rule)
        || is_layout(rule)
        || duplicates::holds(rule)
        || matches!(
            rule,
            "MisorderedStaticImports" | "ImplicitReturnStatement" | "TernaryCouldBeElvis"
        )
}

/// The tokens a fix of `rule` takes from its range and those it adds to its text, each as
/// places in it, for the rules whose fix keeps the code it goes around.
pub(crate) fn rewritten(rule: &str, src: &str, e: &Edit) -> Option<Rewritten> {
    if braces::adds_braces(rule) {
        return Some((Vec::new(), braces::added(&e.with)));
    }
    declared::rewritten(rule, e)
        .or_else(|| conventions::rewritten(rule, src, e))
        .or_else(|| layout::rewritten(rule, src, e))
}

type Rewritten = (Vec<std::ops::Range<usize>>, Vec<std::ops::Range<usize>>);

/// Pairs of rules of which one asks for what the other reports. While both are on, neither
/// has a fix, as `fix` would go back and forth between them.
const OPPOSED: &[[&str; 2]] = &[["ImplicitReturnStatement", "UnnecessaryReturnKeyword"]];

/// `lint_with`, then `opt_in_fixes`: every violation, enabled or not, that the options in
/// `base` don't leave out, judged without the project's Spock base classes. What `fix` checks
/// its edits against; `run` adds the config's and the project's filters.
pub fn lint_opt_in(
    path: &Path,
    src: &str,
    compile: Option<&str>,
    base: &Context,
) -> Result<Vec<Violation>, &'static str> {
    let mut vs = lint_with(path, src, base)?;
    opt_in_fixes(&mut vs, src, compile);
    if !base.unfixed.is_empty() {
        for v in vs.iter_mut().filter(|v| base.unfixed.contains(&v.rule)) {
            v.fix = None;
        }
    }
    base.options.scope(path, src, &mut vs);
    // whatever the config and the file say of the rule's reports: a run that misses some must
    // not look like one that found none
    let cut = pattern::cut().into_iter().map(|rule| Violation {
        line: 1,
        col: 1,
        end_line: 1,
        end_col: 1,
        rule,
        message: "the patterns for this file take too much work, so this rule may miss places here or report too many".into(),
        fix: None,
        span: 0..0,
        owner: None,
        method_line: None,
    });
    vs.splice(0..0, cut);
    Ok(vs)
}

/// The settings that fixing a file needs of `cx`, and the rules it can do without.
pub(crate) fn for_fixing(cx: &Context) -> (options::Options, Vec<&'static str>) {
    let fixes = |rule: &str| {
        PARTLY_FIXABLE.contains(&rule) || RULES.iter().any(|r| r.name == rule && r.fixable)
    };
    cx.options.for_fixing(fixes)
}

/// Whether `rule` measures the file or looks at its text, so that a fix of another rule's
/// report can change what it says.
pub(crate) fn is_measure(rule: &str) -> bool {
    let rules = [sizes::RULES, generic::RULES];
    rules.iter().copied().flatten().any(|r| r.name == rule)
}

/// What `src`, the text of the file at `path`, reports under `cfg`: the one pipeline for
/// `--lint`, `--lint --fix`, the language server's diagnostics and its code actions. Its
/// violations (`lint_opt_in`, Spock bases from the project) of the rules `cfg` enables, less
/// the unused private members another file of the project uses. `real` is where the file is
/// (a named link's target), which decides its project. The baseline is the caller's.
pub fn run(
    path: &Path,
    real: &Path,
    src: &str,
    cfg: &crate::config::Config,
    projects: &Projects,
) -> Result<Vec<Violation>, &'static str> {
    let compile = cfg.gradle_compile_replacement.as_deref();
    // only the Spock rules ask about the project's classes, which take a scan of it to know,
    // and UnusedSuppression, which judges a suppression of a rule that is off too
    let all = cfg.rule_enabled("UnusedSuppression");
    let spock = all || spock::RULES.iter().any(|r| cfg.rule_enabled(r.name));
    let cx = if spock {
        projects.spec_base(real)
    } else {
        projects.gradle_context()
    }
    .for_config(cfg);
    let mut vs = lint_opt_in(path, src, compile, &cx)?;
    vs.retain(|v| cfg.rule_enabled(v.rule));
    projects.filter(real, src, &mut vs);
    Ok(vs)
}

/// The deepest tree linted. The rules look at the nodes around a node, which costs tree-sitter
/// a walk from the root each time, so the time a file takes grows with its size times its depth.
pub(crate) const MAX_DEPTH: usize = 5_000;

/// Lint `src` as the file at `path`, whose name decides the Jenkinsfile and Gradle rules.
pub fn lint_file(path: &Path, src: &str) -> Result<Vec<Violation>, &'static str> {
    lint_with(path, src, &Context::new(|_| None))
}

/// `lint_file`, with `base` telling whether a superclass declared elsewhere is a Spock spec
/// and caching the Gradle files around a build script (`Projects::spec_base`).
pub fn lint_with(path: &Path, src: &str, base: &Context) -> Result<Vec<Violation>, &'static str> {
    let (tree, types) = crate::nextflow::parse(path, src);
    if tree.root_node().has_error() {
        return Err("parse error");
    }
    pattern::start();
    // every node in preorder, and what `kinds` says of each
    let (mut nodes, mut about) = (Vec::new(), Vec::new());
    let table = kinds();
    let mut deepest = 0;
    crate::preorder_depth(tree.root_node(), |n, depth| {
        nodes.push(n);
        let kind = table.get(usize::from(n.kind_id()));
        about.push(kind.copied().unwrap_or(("", 0)));
        deepest = deepest.max(depth);
        true
    });
    if deepest > MAX_DEPTH {
        return Err("nesting too deep to lint");
    }
    let mut v = Vec::new();
    // this file's classes, for the Spock rules, read the first time a class needs them
    let local = std::cell::OnceCell::new();
    let source = ast::lazy(src, tree.root_node());
    general::imports(src, &nodes, &about, &mut v);
    general::unescaped_dollars(src, &nodes, &about, &mut v);
    jenkins::check(path, src, &source, tree.root_node(), &mut v);
    gradle::check(path, &source, tree.root_node(), base.gradle, &mut v);
    let mut kept = std::collections::HashSet::new();
    // the nodes each of basic, unused and imports looks at, in preorder
    let mut by_module: [Vec<Node>; 7] = Default::default();
    let more = base.themes.needs_more_in(src);
    for (i, (&n, &(kind, m))) in nodes.iter().zip(&about).enumerate() {
        if m == 0 {
            continue;
        }
        if m & MORE != 0 && more {
            by_module[THEMED].push(n);
        }
        for (j, list) in by_module.iter_mut().enumerate() {
            if m & (1 << j) != 0 {
                list.push(n);
            }
        }
        if m & GENERAL == 0 {
            continue;
        }
        general::node(
            src,
            &source,
            kind,
            n,
            nodes.get(i + 1..).unwrap_or(&[]),
            &mut kept,
            base.options,
            &mut v,
        );
        if kind == "class_declaration" {
            spock::class(src, &source, n, &local, &*base.spec_base, &mut v);
        }
    }
    let [
        basic_nodes,
        unused_nodes,
        import_nodes,
        name_leaves,
        dynamic,
        directives,
        themed,
    ] = by_module;
    basic::check(path, src, &source, &basic_nodes, &mut v);
    basic::class_name_same_as_filename(path, src, tree.root_node(), &mut v);
    unused::check(
        path,
        src,
        &source,
        &unused_nodes,
        &name_leaves,
        &dynamic,
        base.options,
        &mut v,
    );
    imports::check(path, src, &import_nodes, &mut v);
    if base.themes.any(themes::LAYOUT) || base.themes.any(themes::BRACES) {
        let lines = layout::Lines::new(src, &nodes);
        layout::check(base.themes, base.options, &lines, &about, &mut v);
        if base.themes.any(themes::BRACES) {
            braces::check(base.options, &lines, &about, &mut v);
        }
    }
    if base.themes.any(themes::CONVENTIONS) {
        conventions::check(path, src, base.options, &source, &nodes, &about, &mut v);
    }
    if base.themes.any(themes::JAVADOC) {
        javadoc::check(src, base.themes, base.options, &nodes, &about, &mut v);
    }
    if base.themes.any(themes::DUPLICATES) && !themes::is_test_file(path) {
        duplicates::check(src, base.themes, base.options, &nodes, &about, &mut v);
    }
    themes::check(
        path,
        src,
        base.themes,
        base.options,
        &themed,
        &source,
        &name_leaves,
        &mut v,
    );
    if base.themes.any(themes::NAMING) {
        naming::check(path, src, base.themes, base.options, &nodes, &mut v);
    }
    let mut run = options::Run::new(path, src, base.options);
    if base.themes.any(themes::SIZES) {
        sizes::check(base.themes, &nodes, &mut run, &mut v);
    }
    if base.themes.any(themes::GENERIC) {
        generic::check(base.themes, &nodes, &mut run, &mut v);
    }
    types.correct(src, &mut v);
    suppress::apply(src, &source, &directives, &mut v);
    keep_comments(src, &nodes, &about, &mut v);
    // tree-sitter columns count bytes; report characters, as editors and GitHub do
    let lines: Vec<&str> = src.split('\n').collect();
    // Each counted on from the one before it on its line: from the line's start, a long line
    // with many violations takes quadratic time.
    let mut places: Vec<(usize, usize)> = v
        .iter()
        .flat_map(|x| [(x.line, x.col), (x.end_line, x.end_col)])
        .collect();
    places.sort_unstable();
    places.dedup();
    let mut counted = Vec::with_capacity(places.len());
    let mut last = (0, 0, 0); // a line, a byte offset in it, and the characters before that
    for &(line, col) in &places {
        let l = lines.get(line - 1).copied().unwrap_or("");
        let Some(prefix) = l.get(..col - 1) else {
            counted.push(col);
            continue;
        };
        let n = match last {
            (at, from, n) if at == line && from > 0 => n + prefix[from..].chars().count(),
            _ => crate::chars_before(prefix, line - 1),
        };
        last = (line, col - 1, n);
        counted.push(n + 1);
    }
    let chars = |line, col| {
        places
            .binary_search(&(line, col))
            .map_or(col, |i| counted[i])
    };
    for x in &mut v {
        x.col = chars(x.line, x.col);
        x.end_col = chars(x.end_line, x.end_col);
    }
    v.sort_by_key(|x| (x.line, x.col));
    Ok(v)
}

/// Takes the fix from the violations whose fix would drop a comment that is in the code it
/// replaces, as in `x.getName(/* c */)`. A fix of the comment itself keeps it.
fn keep_comments(src: &str, nodes: &[tree_sitter::Node], about: &[Kind], v: &mut [Violation]) {
    let comments = std::cell::LazyCell::new(|| {
        let all = nodes.iter().zip(about);
        all.filter(|(_, (_, m))| m & COMMENT != 0)
            .map(|(n, _)| n.byte_range())
            .collect::<Vec<_>>()
    });
    // of the search for them, in bytes: a fix of more than a file's worth of comments isn't made
    const MOST: usize = 1 << 24;
    let squeezed = |t: &str| -> String { t.split_whitespace().collect() };
    for x in v {
        let Some(e) = &x.fix else { continue };
        let old = &src[e.range.clone()];
        if !old.contains('/') {
            continue;
        }
        let from = comments.partition_point(|c| c.start < e.range.start);
        let inside = comments[from..]
            .iter()
            .take_while(|c| c.end <= e.range.end)
            .map(|c| &src[c.clone()])
            .filter(|c| c.trim() != old.trim());
        // each with how many of it there are; a fix may put them in another order
        let mut counts = std::collections::BTreeMap::new();
        for c in inside {
            *counts.entry(squeezed(c)).or_insert(0) += 1;
        }
        let with = squeezed(&e.with);
        let kept = counts.len() * with.len() <= MOST
            && (counts.iter()).all(|(c, count)| with.matches(c.as_str()).count() >= *count);
        if !kept {
            x.fix = None;
        }
    }
}

/// A kind's name, and its bits (`kinds`).
type Kind = (&'static str, u16);

/// The bit of the kinds `general::node` looks at, and of comments.
const GENERAL: u16 = 1 << 7;
const COMMENT: u16 = 1 << 8;
/// The bit of `themes::MORE_KINDS`, which go in the list of the themed rules too.
const MORE: u16 = 1 << 9;
const THEMED: usize = 6;

/// By node kind id: the kind's name, and a bit for each list in [basic, unused, imports,
/// unused's name leaves, unused's dynamic member access, suppressions, the themed rules] whose
/// kinds include it, then `GENERAL`, `COMMENT` and `MORE`. Looking the name up here costs one call into
/// tree-sitter per node instead of two, and each module sees only its own nodes: a pass over
/// every node per module cost 25% of `--lint`.
fn kinds() -> &'static [Kind] {
    // the names borrow from the language, so it lives as long as the table
    static LANGUAGE: std::sync::OnceLock<tree_sitter::Language> = std::sync::OnceLock::new();
    static TABLE: std::sync::OnceLock<Vec<Kind>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        let lang = LANGUAGE.get_or_init(|| crate::GROOVY.into());
        let modules = [
            basic::KINDS,
            unused::KINDS,
            imports::KINDS,
            unused::LEAVES,
            unused::DYNAMIC,
            suppress::KINDS,
            themes::KINDS,
        ];
        (0..lang.node_kind_count())
            .map(|id| {
                let id = u16::try_from(id).unwrap_or(u16::MAX);
                let kind = lang.node_kind_for_id(id).unwrap_or("");
                let named = lang.node_kind_is_named(id);
                let bits = modules
                    .iter()
                    .enumerate()
                    .filter(|(_, ks)| named && ks.contains(&kind))
                    .fold(0, |m, (i, _)| m | 1 << i);
                let general = if general::looks_at(kind) { GENERAL } else { 0 };
                let comment = if kind.contains("comment") { COMMENT } else { 0 };
                let more = if named && themes::MORE_KINDS.contains(&kind) {
                    MORE
                } else {
                    0
                };
                (kind, bits | general | comment | more)
            })
            .collect()
    })
}

fn at(n: Node, rule: &'static str, message: String) -> Violation {
    let (p, e) = (n.start_position(), n.end_position());
    Violation {
        line: p.row + 1,
        col: p.column + 1,
        end_line: e.row + 1,
        end_col: e.column + 1,
        rule,
        message,
        fix: None,
        span: n.byte_range(),
        owner: None,
        method_line: None,
    }
}

/// `s` as a message quotes it, at most 100 characters: a name or a pattern can be as long as
/// the file or the config, and every report has its own copy.
fn quoted(s: &str) -> std::borrow::Cow<'_, str> {
    match s.char_indices().nth(100) {
        Some(_) => {
            let cut = s.char_indices().nth(97).map_or(s.len(), |(i, _)| i);
            format!("{}...", &s[..cut]).into()
        }
        None => s.into(),
    }
}

/// The lines holding `n`, with the line break after them, when nothing but whitespace and
/// a `;` shares them.
fn own_lines(src: &str, n: Node) -> Option<Edit> {
    // a UTF-8 BOM stays, and isn't something sharing the line
    let bom = if src.starts_with('\u{feff}') { 3 } else { 0 };
    let start = src[..n.start_byte()]
        .rfind('\n')
        .map_or(bom.min(n.start_byte()), |i| i + 1);
    let end = src[n.end_byte()..]
        .find('\n')
        .map_or(src.len(), |i| n.end_byte() + i + 1);
    let after = src[n.end_byte()..end].trim();
    (src[start..n.start_byte()].trim().is_empty() && (after.is_empty() || after == ";")).then(
        || Edit {
            range: start..end,
            with: String::new(),
        },
    )
}

/// The file to run the examples of `rule` in, for the rules on files of one kind; else `other`.
#[cfg(test)]
pub(crate) fn example_path(rule: &str, other: &'static str) -> &'static str {
    match rule {
        "GrailsDomainGormMethods" => other,
        "JUnitAssertEqualsConstantActualValue" => "CartTest.groovy",
        "GrailsStatelessService" => "grails-app/services/BookService.groovy",
        "GrailsPublicControllerMethod" | "GrailsServletContextReference" => {
            "grails-app/controllers/BookController.groovy"
        }
        "ClosureInGString" => "Jenkinsfile",
        _ if rule.starts_with("GrailsD") => "grails-app/domain/Book.groovy",
        _ if rule.starts_with("Jenkins") => "Jenkinsfile",
        _ if rule.starts_with("Gradle") => "build.gradle",
        _ => other,
    }
}

#[cfg(test)]
mod tests {
    use super::themes::tests::unthemed;
    use super::*;
    use std::collections::HashSet;

    fn rules(src: &str) -> Vec<(&'static str, usize)> {
        lint(src)
            .expect("parses")
            .into_iter()
            .filter(|v| !themes::themed(v.rule))
            .map(|v| (v.rule, v.line))
            .collect()
    }

    #[test]
    fn a_long_line_of_violations_is_linted_in_linear_time() {
        let run = |n: usize| {
            let src = format!("m = ['\u{e9}': 1{}]\n", ", a: 1".repeat(n));
            let v = lint(&src).unwrap();
            // the last `a: 1`, 6 characters each after `m = ['\u{e9}': 1, a`
            assert_eq!(v.last().map(|v| v.col), Some(14 + 6 * (n - 1)));
        };
        crate::scaling::assert_scales_up_to("violations on a line", run, 1_000, 256_000, 4, 8);
    }

    #[test]
    fn nesting_too_deep_to_lint_is_refused() {
        let nested = |n: usize| format!("x.y = {}1{}\n", "[".repeat(n), "]".repeat(n));
        let v = lint(&nested(1_000)).unwrap();
        assert!(v.iter().all(|v| v.rule == "LineLength"));
        assert_eq!(lint(&nested(6_000)), Err("nesting too deep to lint"));
    }

    #[test]
    fn imports_unused_duplicate_and_used() {
        let src = "import a.b.Used\nimport a.b.Unused\nimport a.b.Used\nimport a.c.*\nimport a.b.Linked\n\n/** see {@link Linked} */\nclass X { Used u }\n";
        assert_eq!(
            rules(src),
            vec![("UnusedImport", 2), ("DuplicateImport", 3)]
        );
    }

    #[test]
    fn import_names_are_read_without_spaces_or_comments_around_dots() {
        // #171: the name was the text after the last `.`, ` TimeUnit` here, so a used import
        // was reported, and --fix deleted it
        let forms = [
            "import java.util.concurrent. TimeUnit",
            "import java.util.concurrent .TimeUnit",
            "import java.util.concurrent . TimeUnit",
            "import java.util.concurrent.\tTimeUnit",
            "import java.util.concurrent.\n    TimeUnit",
            "import java.util.concurrent\n    .TimeUnit",
            "import java. util . concurrent. TimeUnit",
            "import java.util.concurrent./* c */TimeUnit",
            "import java.util.concurrent. // c\n TimeUnit",
        ];
        for f in forms {
            let src = format!("{f}\nTimeUnit t = TimeUnit.SECONDS\n");
            assert_eq!(rules(&src), vec![], "{src:?}");
            // the same import twice, however it is spaced
            let src = format!("{f}\nimport java.util.concurrent.TimeUnit\nTimeUnit t\n");
            assert_eq!(
                rules(&src),
                vec![("DuplicateImport", 2 + f.matches('\n').count())],
                "{src:?}"
            );
            // and unused, named as Groovy reads it
            let vs = unthemed(&format!("{f}\nx()\n"));
            assert_eq!(
                vs.iter().map(|v| v.message.as_str()).collect::<Vec<_>>(),
                vec!["The [java.util.concurrent.TimeUnit] import is never referenced"],
                "{f:?}"
            );
        }
        for (import, usage) in [
            (
                "import static java.util.concurrent.TimeUnit. SECONDS",
                "println SECONDS",
            ),
            (
                "import static java.util.concurrent.TimeUnit .SECONDS",
                "println SECONDS",
            ),
            (
                "import static java.util.concurrent.TimeUnit.\n  SECONDS",
                "println SECONDS",
            ),
            ("import static a.U. getSvc", "svc.go()"),
            ("import a.b. C as D", "D d = null"),
            ("import a.b.C as\n D", "D d = null"),
            ("import a.b .*", "x()"),
            ("import static a.B\n.*", "x()"),
        ] {
            let src = format!("{import}\n{usage}\n");
            assert_eq!(rules(&src), vec![], "{src:?}");
        }
        // an alias, star or static import is a duplicate only of the same alias, star or
        // static import, however spaced
        assert_eq!(
            rules("import a.b .*\nimport a.b.*\nimport static a.b.*\nx()\n"),
            vec![("DuplicateImport", 2)]
        );
        assert_eq!(
            rules("import a.b. C as D\nimport a.b.C as D\nimport a.b.C as E\nD d; E e\n"),
            vec![("DuplicateImport", 2)]
        );
        assert_eq!(
            rules("import static a.B. c\nimport static a.B.c\nimport a.B.c\nc()\n"),
            vec![("DuplicateImport", 2)]
        );
    }

    #[test]
    fn dollar_interpolation_is_a_use() {
        for s in [
            "\"$N\"",
            "\"${M.X} $N\"",
            "\"$N.CONST\"",
            "\"$N.a.b\"",
            "\"\"\"x\n$N y\"\"\"",
            "/x $N y/",
            "$/x $N y/$",
        ] {
            // in parentheses: Groovy reads `println /x/` as a division
            let src = format!("import a.N\nimport a.M\nprintln({s})\nM.go()\n");
            assert_eq!(rules(&src), vec![], "{s}");
        }
        // escaped, or in a string that doesn't interpolate: not a use
        for s in ["\"\\$N\"", "'$N'", "'''$N'''", "\"$Nx\""] {
            let src = format!("import a.N\nprintln {s}\n");
            assert_eq!(rules(&src), vec![("UnusedImport", 1)], "{s}");
        }
    }

    #[test]
    fn interpolation_the_grammar_left_as_text_is_a_use() {
        // gradle ExternalProcessFixture: in this `"""` the `${...}` parses as plain text
        let src = "import a.TestJavaMain\nimport a.TextUtil\nimport a.Gone\ndef s = \"\"\"\n    mainClass.set(\"${TestJavaMain.class.name}\")\n    classpath(\"${TextUtil.escapeString(x)}\")\n    echo \"\\$Gone\"\n\"\"\"\n";
        assert_eq!(rules(src), vec![("UnusedImport", 3)]);
        // a `$` in a single-quoted string is text
        let src = "import a.X\ndef s = '''\n\"${X}\"\n'''\n";
        assert_eq!(rules(src), vec![("UnusedImport", 1)]);
    }

    /// `a.b.C` is that class without the import too.
    #[test]
    fn a_full_name_is_no_use_of_the_import() {
        for (used, unused) in [
            ("a.b.C.f()", true),
            ("new a.b.C()", true),
            ("a.b.C x = null", true),
            ("x = a.b.C", true),
            ("a.b.C.f(); C.f()", false),
            ("new a.b.C(C)", false),
            ("x.a.b.C.f()", false),
            ("b.C.f()", false),
            ("d.C.f()", false),
            ("C.f()", false),
            ("f(\"${a.b.C.x}\")", false),
            ("// a.b.C", false),
        ] {
            let src = format!("import a.b.C\n{used}\n");
            let found = rules(&src);
            assert_eq!(found.contains(&("UnusedImport", 1)), unused, "{used}");
        }
        // which class `C` is hangs on both imports
        let both = "import a.b.C\nimport d.C\na.b.C.f()\n";
        assert!(rules(both).iter().all(|(rule, _)| *rule != "UnusedImport"));
        // the alias is another name, and a static import another thing
        let src = "import a.b.C as D\nimport static a.b.C.x\na.b.C.f(D, x)\n";
        assert_eq!(rules(src), vec![]);
    }

    #[test]
    fn unescaped_dollar() {
        // each tried on Groovy 2.4.21, 3.0.25, 4.0.33 and 5.0.3; `false` compiles on one of them
        for (code, found) in [
            (r#""a $(b)""#, true),
            (r#""$ a""#, true),
            (r#""a$""#, true),
            (r#""""$""""#, true),
            (r#""$1""#, true),
            (r#""\\$(a)""#, true),
            (r#""$a$""#, true),
            (r#""${a}$(b)""#, true),
            (r#""${"$(b)"}""#, true),
            (r#"["$(a)": 1]"#, true),
            ("\"\"\"a\n $\n\"\"\"", true),
            (r#""\$(a)""#, false),
            (r#""$a ${a} $a.b""#, false),
            (r#""$é""#, false),
            (r#""$\u0061""#, false),
            ("'$(a)'", false),
            ("'''$(a)'''", false),
            ("/$(a)$/", false),
            ("$/$(a)/$", false),
            ("a // $(b)", false),
            // the grammar reads `"${` in `"""` as text
            (r#""""f("${'$'}b/${'$'}c")""""#, false),
            (r#""""{"v":"${a("${b}", '$1')}"}""""#, false),
        ] {
            let found_in = |src: &str| {
                let vs = lint(src).unwrap();
                vs.iter().filter(|v| v.rule == "UnescapedDollar").count()
            };
            let n = found_in(&format!("x = {code}\n"));
            assert_eq!(n, usize::from(found), "{code}");
        }
        // at the dollar, and once for a string
        let mut vs = lint("x = \"\"\"a\n  ${b} $(c) $(d)\n\"\"\"\n").unwrap();
        vs.retain(|v| v.rule == "UnescapedDollar");
        assert_eq!((vs.len(), vs[0].line, vs[0].col), (1, 2, 8));
        let run = |n: usize| {
            let one = "${a} $(b) ".repeat(n);
            let src = format!("x = \"{one}\"\n{}", "y = \"$ a\"\n".repeat(n));
            std::hint::black_box(lint(&src).unwrap());
        };
        crate::scaling::assert_scales_up_to("lone dollars", run, 250, 8_000, 4, 8);
    }

    #[test]
    fn annotation_on_an_import_is_a_use() {
        // #165: JenkinsPipelineUnit's `@Library('x@main') import ...` uses `import ...Library`
        for s in [
            "import a.Gen\n@Gen\nimport b.T\nprintln T.S\n",
            "import a.Gen\n@Gen import b.T\nprintln T.S\n",
            "import a.Gen\n@Gen\nimport static b.T.S\nprintln S\n",
            "import a.Gen\n@a.Gen\nimport b.T\nprintln T.S\n",
            "import a.Lib\n@Lib('x@main') import b.T\nprintln T.S\n",
            "import a.Ann\nimport a.Bar\n@Ann(Bar)\nimport b.T\nprintln T.S\n",
            "import a.Out\nimport a.In\n@Out(@In(Bar.X))\nimport b.T\nimport a.Bar\nprintln T.S\n",
        ] {
            assert_eq!(rules(s), vec![], "{s}");
        }
        // the import's own name and alias still aren't uses of anything
        assert_eq!(
            rules("import a.T\n@Ann\nimport b.T as U\n"),
            vec![("UnusedImport", 1)]
        );
    }

    #[test]
    fn names_used_elsewhere_are_uses() {
        // audited for #165, all already counted: package annotations, annotation arguments,
        // class literals, bounds, throws, instanceof, as, casts, catch, method references
        for (import, usage) in [
            ("import a.Ann", "@Ann\npackage p\nprintln 1"),
            ("import a.Bar", "@Ann(Bar)\nclass X {}"),
            ("import a.Bar", "@Ann(value = Bar.X)\nclass X {}"),
            ("import a.In", "@Out(@In)\nclass X {}"),
            ("import a.Bar", "@Ann(Bar.class)\nclass X {}"),
            ("import a.Bar", "class X<T extends Bar> {}"),
            ("import a.Bar", "def <T extends Bar> void f() {}"),
            ("import a.Bar", "void f() throws Bar {}"),
            ("import a.Bar", "if (x instanceof Bar) {}"),
            ("import a.Bar", "def y = x as Bar"),
            ("import a.Bar", "def y = (Bar) x"),
            ("import a.Bar", "List<Bar> l = []"),
            ("import a.Bar", "try {} catch (Foo | Bar e) {}"),
            ("import a.Bar", "def y = Bar::m"),
            ("import a.Bar", "def f(Bar... b) {}"),
            ("import a.Bar", "class X { void f(@Bar x) {} }"),
            ("import static a.B.c", "c()"),
        ] {
            let src = format!("{import}\n{usage}\n");
            let unused: Vec<_> = rules(&src)
                .into_iter()
                .filter(|r| r.0 == "UnusedImport")
                .collect();
            assert_eq!(unused, vec![], "{src:?}");
        }
    }

    #[test]
    fn unused_aliased_import_names_the_alias() {
        let v = lint("import a.B as C\nimport a.D\n").unwrap();
        let got: Vec<_> = v.iter().map(|v| v.message.as_str()).collect();
        assert_eq!(
            got,
            vec![
                "The alias [C] of the [a.B] import is never referenced",
                "The [a.D] import is never referenced"
            ]
        );
    }

    #[test]
    fn comments_count_whole_words_only() {
        let src = "import a.List\nimport a.Linked\n// Listing, {@link Linked#x}\nclass X {}\n";
        assert_eq!(rules(src), vec![("UnusedImport", 1)]);
    }

    #[test]
    fn small_repetitive_files_stay_fast() {
        // #311: 4,000 of either took 6 to 9 s in a release build
        for line in [";\n", "import a.B\n"] {
            let run = |n: usize| {
                std::hint::black_box(lint(&line.repeat(n)).expect("parses"));
            };
            crate::scaling::assert_scales_up_to(line, run, 1_000, 256_000, 4, 8);
        }
        let run = |n: usize| {
            let src = format!("class A {{\n{}}}\n", "int a;;\n".repeat(n));
            std::hint::black_box(lint(&src).expect("parses"));
        };
        crate::scaling::assert_scales_up_to("; in a class", run, 1_000, 256_000, 4, 8);
        // 2,000 (4 KB) took 12 s: each `a` counted the ones before it on the line, to know
        // whether it is a command or the last one's argument
        for name in ["build.gradle", "Jenkinsfile"] {
            let run = |n: usize| {
                let src = format!("pipeline {{ {}}}\n", "a ".repeat(n));
                std::hint::black_box(lint_file(Path::new(name), &src).expect("parses"));
            };
            crate::scaling::assert_scales_up_to(name, run, 1_000, 64_000, 4, 8);
        }
        // imports times classes, when each class read them all for one of `org.junit`
        let run = |n: usize| {
            let imports: String = (0..n).map(|i| format!("import a.b.C{i}\n")).collect();
            let classes: String = (0..n).map(|i| format!("class D{i} {{ }}\n")).collect();
            std::hint::black_box(lint(&(imports + &classes)).expect("parses"));
        };
        crate::scaling::assert_scales_up_to("imports and classes", run, 1_000, 64_000, 4, 8);
        // 800 deep (3 KB) took 12 s: every name climbed to the root, a step at a time from
        // the root down. 1,600 is as deep as `MAX_DEPTH` lets the last one go.
        for (open, close) in [("x=(", ")"), ("a.b(", ")"), ("tasks.x { ", "}")] {
            let run = |n: usize| {
                let src = format!("{}1{}\n", open.repeat(n), close.repeat(n));
                let path = Path::new("build.gradle");
                std::hint::black_box(lint_file(path, &src).expect("parses"));
            };
            crate::scaling::assert_scales_up_to(open, run, 100, 1_600, 4, 8);
        }
    }

    #[test]
    fn a_comment_before_an_operand_is_not_the_operand() {
        use themes::tests::lines_in;
        let bare = |src: &str| src.replace("/* c */ ", "");
        for (rule, src) in [
            // `return`, `throw`, `assert`
            (
                "BooleanMethodReturnsNull",
                "Boolean f() { return /* c */ null }\n",
            ),
            ("ConstantAssertExpression", "assert /* c */ true\n"),
            (
                "GetterMethodCouldBeProperty",
                "class A { int getX() { return /* c */ 1 } }\n",
            ),
            (
                "IfStatementCouldBeTernary",
                "def f() {\n  if (a) { return /* c */ 1 }\n  return /* c */ 2\n}\n",
            ),
            (
                "MissingNewInThrowStatement",
                "throw /* c */ RuntimeException('x')\n",
            ),
            (
                "RandomDoubleCoercedToZero",
                "int f() { return /* c */ Math.random() }\n",
            ),
            (
                "ReturnNullFromCatchBlock",
                "def f() {\n  try { g() } catch (e) { return /* c */ null }\n}\n",
            ),
            (
                "ReturnsNullInsteadOfEmptyArray",
                "String[] f() { return /* c */ null }\n",
            ),
            ("ThrowError", "throw /* c */ new Error()\n"),
            (
                "ToStringReturnsNull",
                "class A { String toString() { return /* c */ null } }\n",
            ),
            (
                "UnnecessaryCatchBlock",
                "try { a() } catch (E e) { throw /* c */ e }\n",
            ),
            (
                "UnnecessaryIfStatement",
                "def f() {\n  if (a == b) { return /* c */ true }\n  return /* c */ false\n}\n",
            ),
            (
                "UnnecessaryNullCheck",
                "def a\nassert /* c */ a != null && a.b\n",
            ),
            (
                "UnnecessaryOverridingMethod",
                "class A extends B {\n  def f(/* c */ int a) { return /* c */ super.f(/* c */ a) }\n}\n",
            ),
            // an argument, and how many there are
            (
                "CaseConvertedComparison",
                "a = s.toLowerCase(/* c */ ).equals(/* c */ 'X')\n",
            ),
            (
                "ComparisonOfTwoConstants",
                "a = [/* c */ 1, 2] == [1]\nb = 'a'.equals(/* c */ 'b')\n",
            ),
            ("ComparisonWithSelf", "a = x.equals(/* c */ x)\n"),
            (
                "ImpossibleSizeCheck",
                "if (xs.size(/* c */ ) < 0) { f() }\n",
            ),
            ("RemoveAllOnSelf", "xs.removeAll(/* c */ xs)\n"),
            (
                "StringFormatArguments",
                "a = String.format(/* c */ '%s %s', /* c */ 1)\n",
            ),
            (
                "UnintendedRegexPattern",
                "a = s.split(/* c */ '.')\nb = s.replaceAll('.', /* c */ '-')\n",
            ),
            ("UnusedArray", "new int[/* c */ 3]\nf()\n"),
            (
                "UnusedPrivateField",
                "class A {\n  private int x\n  private int y\n  def f() { getProperty(/* c */ 'x') }\n}\n",
            ),
            // a closure's parameters
            ("NoScriptBindings", "f { /* c */ a -> it = a }\n"),
            (
                "UnnecessaryCollectCall",
                "x = xs.collect { a /* c */ -> a.b() }\n",
            ),
            (
                "UseCollectNested",
                "x = xs.collect { a /* c */ -> a.collect { b } }\n",
            ),
            // a superclass
            (
                "SpockBlockOrder",
                "class A extends /* c */ Specification {\n  def f() {\n    then:\n    a\n  }\n}\n",
            ),
        ] {
            let lines = |src: &str| lines_in("", src, rule);
            assert!(!lines(src).is_empty(), "{rule}: {src}");
            assert_eq!(lines(src), lines(&bare(src)), "{rule}: {src}");
        }
        for (name, rule, src) in [
            (
                "",
                "StringFormatArguments",
                "a = String.format('%s %s', /* c */ 1, 2)\n",
            ),
            (
                "",
                "EqualsAndHashCode",
                "class A {\n  boolean equals(Object o) { return /* c */ this.is(/* c */ o) }\n}\n",
            ),
            ("", "Instanceof", "def f() { a /* c */ !instanceof B }\n"),
            ("", "Instanceof", "def f() { a !instanceof B }\n"),
            (
                "",
                "StringLeftShiftDiscarded",
                "def e = 'x'\nxs.each { /* c */ e -> e << 1; f() }\ng(e)\n",
            ),
            (
                "",
                "UnnecessaryReturnKeyword",
                "def f() { return /* c */ { 1 } }\n",
            ),
            (
                "",
                "UnusedVariable",
                "def f() {\n  E e = thrown(/* c */ )\n  g()\n}\n",
            ),
            (
                "",
                "ClosureStatementOnOpeningLineOfMultipleLineClosure",
                "xs.each { /* c */ x ->\n  a(x)\n}\n",
            ),
            (
                "",
                "ModifiedWhileIterating",
                "Iterator i = xs.iterator()\ni.each { i.remove(/* c */ ) }\n",
            ),
            // the two halves of a command, which the grammar reads as two statements
            (
                "Jenkinsfile",
                "JenkinsUnknownSection",
                "pipeline {\n agent /* c */ any\n stages { stage('a') { steps { b() } } }\n}\n",
            ),
            (
                "Jenkinsfile",
                "JenkinsAgentForm",
                "pipeline {\n agent /* c */ /* d */ any\n stages { stage('a') { steps { b() } } }\n}\n",
            ),
        ] {
            assert_eq!(lines_in(name, src, rule), [], "{rule}: {src}");
            assert_eq!(lines_in(name, &bare(src), rule), [], "{rule}: {src}");
        }
        let two = "task /* c */ a << { b() }\n";
        assert_eq!(lines_in("build.gradle", two, "GradleLeftShiftTask"), [1]);
    }

    #[test]
    fn no_fix_drops_a_comment() {
        let fixes = |path: &str, src: &str, rule: &str| -> Vec<bool> {
            let all = lint_file(Path::new(path), src).expect("parses").into_iter();
            all.filter(|v| v.rule == rule)
                .map(|v| v.fix.is_some())
                .collect()
        };
        for (path, rule, with, without) in [
            (
                "a.groovy",
                "UnnecessaryGetter",
                "def f(File a) { b(a.getName(/* c */)) }\n",
                "def f(File a) { /* c */ b(a.getName()) }\n",
            ),
            (
                "build.gradle",
                "GradleDependencyTuple",
                "dependencies {\n  api group: 'a', name: 'b', version: /* c */ '1'\n}\n",
                "dependencies {\n  api group: 'a', name: 'b', version: '1' /* c */\n}\n",
            ),
            (
                "build.gradle",
                "GradleDependencyParentheses",
                "dependencies {\n  api /* c */('a:b:1')\n}\n",
                "dependencies {\n  /* c */ api('a:b:1')\n}\n",
            ),
            (
                "a.groovy",
                "UnusedImport",
                "import a./* c */B\n",
                "/* c */\nimport a.B\n",
            ),
            // the branches change places, with the comments in them
            (
                "a.groovy",
                "InvertedIfElse",
                "if (!a) { b() /* c */ } else /* d */ { d() /* e */ }\n",
                "if (!a) {\n  b() // c\n} else {\n  d() // d\n}\n",
            ),
            // the declaration goes, or all of it before the call
            (
                "a.groovy",
                "UnusedVariable",
                "def f() {\n  def x /* c */ = g()\n  h()\n}\n",
                "def f() {\n  /* c */ def x = g(/* d */ 1)\n  h()\n}\n",
            ),
            (
                "a.groovy",
                "UnusedVariable",
                "def f() {\n  def x = /* c */ 1\n  h()\n}\n",
                "def f() {\n  def x = 1\n  h()\n}\n",
            ),
        ] {
            assert_eq!(fixes(path, with, rule), [false], "{rule}: {with}");
            assert_eq!(fixes(path, without, rule), [true], "{rule}: {without}");
        }
        // a fix of the comment itself
        assert_eq!(
            fixes("a.groovy", "//a\n", "SpaceAfterCommentDelimiter"),
            [true]
        );
        let run = |n: usize| {
            let src = format!("def f(File a) {{\n{}}}\n", "a.getName(/* c */)\n".repeat(n));
            std::hint::black_box(lint(&src).expect("parses"));
        };
        crate::scaling::assert_scales_up_to("comments in fixes", run, 1_000, 32_000, 4, 8);
    }

    #[test]
    fn a_node_s_parent_in_deep_code_is_found_fast() {
        // 8,000 of each took 3 to 10 s in 2,400 blocks: tree-sitter's `parent()` walks down from
        // the root, and `<<` on a String went out through every block
        for (what, head, unit) in [
            ("<<", "", "x = a << 1\n"),
            ("s <<", "String s = 'a'\n", "s << 1\n"),
            ("&&", "", "a(b && (c || d))\n"),
            ("switch", "", "switch (a) { }\n"),
            ("a == a", "", "x = a == a\n"),
        ] {
            let run = |n: usize| {
                let (open, close) = ("if (a) {\n".repeat(n), "}\n".repeat(n));
                let src = format!("{head}{open}{}{close}a()\n", unit.repeat(5 * n));
                std::hint::black_box(lint(&src).expect("parses"));
            };
            crate::scaling::assert_scales_up_to(what, run, 200, 1_600, 4, 8);
        }
    }

    #[test]
    fn checks_that_look_around_a_node_stay_fast() {
        // Each repeats a statement whose rule looks at the ones before it or the blocks around
        // it. Asking tree-sitter for one node's parent walks down from the root, so 500 deep
        // took 2 to 7 s, and 2,000 `a.size() < 0 &&` (31 KB) over 20 s.
        for (what, head, unit, close, tail, max) in [
            // StringLeftShiftDiscarded
            ("s << 1", "def s = 'a'\n", "s << 1\n", "", "a()\n", 64_000),
            ("x << 1", "", "x << 1\n", "", "a()\n", 64_000),
            (
                "s << 1 nested",
                "def s = 'a'\n",
                "if (a) { s << 1\n",
                "}\n",
                "a()\n",
                1_600,
            ),
            // ReturnFromFinallyBlock, ThrowExceptionFromFinallyBlock
            (
                "return",
                "try { a() } finally {\n",
                "if (a) { return 1\n",
                "}\n",
                "}\n",
                1_600,
            ),
            (
                "throw",
                "try { a() } finally {\n",
                "if (a) { throw e\n",
                "}\n",
                "}\n",
                1_600,
            ),
            // ComparisonWithSelf
            ("b == b", "", "a { b == b\n", "}\n", "", 1_600),
            // ComparisonOfSizeWithNegative
            ("size", "x = ", "a.size() < 0 && ", "", "b ? 1 : 2\n", 4_000),
            // JenkinsEnvBooleanComparison
            ("env", "", "if (env.A == true) { a() }\n", "", "", 64_000),
            // SpockUnassertedCondition
            (
                "spock",
                "class ASpec extends spock.lang.Specification { def 'a'() { expect:\n",
                "if (a) { b == 1\n",
                "}\n",
                "} }\n",
                1_600,
            ),
        ] {
            let run = |n: usize| {
                let src = format!("{head}{}{}{tail}", unit.repeat(n), close.repeat(n));
                std::hint::black_box(lint(&src).expect("parses"));
            };
            // the climb itself is as long as the nesting: 16x, where a lookup from the root for
            // each step of it made 64x
            let bound = if max == 64_000 { 8 } else { 32 };
            crate::scaling::assert_scales_up_to(what, run, max / 16, max, 4, bound);
        }
        // the bodies of nested `finally` blocks, and the classes around the members of one
        for (what, unit, close) in [
            ("finally", "try { a() } finally {\n", "return 1\n}\n"),
            // SpockUnassertedCondition, on the call around each closure
            ("nested closures in expect", "x.each {\n", "a.b == 1\n}\n"),
            (
                "nested classes",
                "class A { private int b\nprivate c() { }\nprivate static d() { }\n",
                "}\n",
            ),
        ] {
            let run = |n: usize| {
                let (head, tail) = if what.ends_with("expect") {
                    (
                        "class ASpec extends spock.lang.Specification { def 'a'() { expect:\n",
                        "} }\n",
                    )
                } else {
                    ("", "")
                };
                let src = format!("{head}{}{}{tail}", unit.repeat(n), close.repeat(n));
                std::hint::black_box(lint(&src).expect("parses"));
            };
            crate::scaling::assert_scales_up_to(what, run, 100, 1_600, 4, 8);
        }
        // each private method named as an operator looked for it in the whole class
        let run = |n: usize| {
            let src = format!(
                "class A {{\n{}}}\n",
                "private A minus(T1 a) { a }\n".repeat(n)
            );
            std::hint::black_box(lint(&src).expect("parses"));
        };
        crate::scaling::assert_scales_up_to("operators", run, 1_000, 64_000, 4, 8);
        // the last statement of a block, before the comments at its end
        let run = |n: usize| {
            let src = format!("def f() {{\nreturn 1\n{}}}\n", "// a\n".repeat(n));
            let v = themes::tests::lines(&src, "UnnecessaryReturnKeyword");
            assert_eq!(v, [2]);
        };
        crate::scaling::assert_scales_up_to("comments at the end", run, 1_000, 64_000, 4, 8);
        // DeadCode climbs nothing, so 4 times the nesting is 4 times the work: jumps that are the
        // last of their block, and jumps with code after them
        for (what, unit, close) in [
            ("last return", "if (a) {\nb()\n", "return 1\n}\n"),
            ("dead return", "if (a) { return 1\n", "c()\n}\n"),
        ] {
            let run = |n: usize| {
                let src = format!("{}{}", unit.repeat(n), close.repeat(n));
                std::hint::black_box(lint(&src).expect("parses"));
            };
            crate::scaling::assert_scales_up_to(what, run, 100, 1_600, 4, 8);
        }
        // ComparisonOfTwoConstants, on a name in each comparison
        for (what, unit, close) in [
            ("else if", "if (a == 1) { b() } else ", "c()\n"),
            ("a comparison in each block", "if (a == 1) {\n", "}\n"),
        ] {
            let run = |n: usize| {
                let end = if close == "}\n" {
                    close.repeat(n)
                } else {
                    close.into()
                };
                let src = format!("{}{end}", unit.repeat(n));
                std::hint::black_box(lint(&src).expect("parses"));
            };
            crate::scaling::assert_scales_up_to(what, run, 100, 1_600, 4, 8);
        }
        // EqualsOverloaded, which reads the superclass
        let run = |n: usize| {
            let class =
                |i| format!("class A{i} extends A {{ boolean equals(A{i} o) {{ true }} }}\n");
            let src: String = (0..n).map(class).collect();
            std::hint::black_box(lint(&src).expect("parses"));
        };
        crate::scaling::assert_scales_up_to("equals", run, 1_000, 32_000, 4, 8);
    }

    /// The deepest nesting that is linted fits the stack, here the 2 MiB of a test's thread, as
    /// of a worker's: of all kinds of nodes that a rule follows down.
    #[test]
    fn the_deepest_nesting_fits_the_stack() {
        let spec = "class ASpec extends spock.lang.Specification { def 'a'() { expect:\n";
        let equals = "class A { boolean equals(Object o) { return ";
        let env = "pipeline { agent any\nenvironment { A = ";
        for (name, head, unit, middle, close, tail) in [
            // SpockUnassertedCondition: the code, then a condition
            ("A.groovy", spec, "if (a) {\n", "b == 1\n", "}\n", "} }\n"),
            ("A.groovy", spec, "a.each {\n", "b == 1\n", "}\n", "} }\n"),
            (
                "A.groovy",
                "class ASpec extends spock.lang.Specification { def 'a'() { expect:\nwith(a) {\n",
                "if (a) {\n",
                "b == 1\n",
                "}\n",
                "} } }\n",
            ),
            ("A.groovy", spec, "a.b && ", "a.b\n", "", "} }\n"),
            ("A.groovy", spec, "if (a) { ", "a == 1", " }", "\n} }\n"),
            (
                "A.groovy",
                "class ASpec extends spock.lang.Specification { def 'a'() { expect:\nif (a) { b == 1",
                " && b == 1",
                "",
                "",
                " } } }\n",
            ),
            (
                "A.groovy",
                "class ASpec extends spock.lang.Specification { def 'a'() { expect:\nif (a) {\n",
                "!(",
                "b == 1",
                ")",
                "\n} } }\n",
            ),
            // EqualsOverloaded, EqualsAndHashCode: `this.is(o) || ...`
            ("A.groovy", equals, "false || ", "false", "", " } }\n"),
            ("A.groovy", equals, "(", "false", ")", " } }\n"),
            // JenkinsEnvironmentEntry
            ("Jenkinsfile", env, "'a' + ", "'a'", "", "\n} }\n"),
            ("Jenkinsfile", env, "(", "'a'", ")", "\n} }\n"),
            // paths: `is_path`, `plain_subject`
            ("A.groovy", "x = a", ".b", "", "", " == 1\n"),
            ("A.groovy", "x = a", ".b", " != 1 || a.b != 2", "", "\n"),
            // plain nesting
            ("A.groovy", "", "a {\n", "b()\n", "}\n", ""),
            ("A.groovy", "x = ", "[", "1", "]", "\n"),
            ("A.groovy", "x = ", "a ? 1 : ", "1", "", "\n"),
            (
                "A.groovy",
                "",
                "try { a() } finally {\n",
                "return 1\n",
                "}\n",
                "",
            ),
            ("A.groovy", "", "class A {\n", "", "}\n", ""),
            ("build.gradle", "", "tasks.x {\n", "b 1\n", "}\n", ""),
            (
                "Jenkinsfile",
                "pipeline { agent any\nstages {",
                "stage('a') { stages {\n",
                "",
                "} }\n",
                "} }\n",
            ),
        ] {
            let code = |n: usize| {
                let (open, close) = (unit.repeat(n), close.repeat(n));
                format!("{head}{open}{middle}{close}{tail}")
            };
            let depth = |n: usize| {
                let mut deepest = 0;
                crate::preorder_depth(crate::parse(&code(n)).root_node(), |_, d| {
                    deepest = deepest.max(d);
                    true
                });
                deepest
            };
            let each = (depth(60) - depth(20)) / 40;
            assert!(each > 0, "{unit}");
            let n = 60 + (MAX_DEPTH - depth(60)) / each;
            assert!(depth(n) + each > MAX_DEPTH, "{unit}");
            lint_file(Path::new(name), &code(n)).unwrap_or_else(|e| panic!("{unit}: {e}"));
        }
    }

    #[test]
    fn suppressions_are_linear() {
        for (what, unit) in [
            // a comment for each report
            (
                "groovylint line",
                "import foo.Bar // groovylint-disable-line UnusedImport\n",
            ),
            (
                "codenarc line",
                "import foo.Bar // codenarc-disable-line UnusedImport\n",
            ),
            ("ignore", "import foo.Bar // groovyfmt-ignore\n"),
            // regions that are closed, that stay open, and that name another rule
            (
                "groups",
                "// groovylint-disable UnusedImport\nimport foo.Bar\n// groovylint-enable UnusedImport\n",
            ),
            (
                "open",
                "import foo.Bar\n// groovylint-disable UnusedImport\n",
            ),
            (
                "open for codenarc",
                "import foo.Bar\n// codenarc-disable UnusedImport\n",
            ),
            (
                "none closed",
                "import foo.Bar\n// codenarc-disable UnusedImport\n// codenarc-enable DeadCode\n// groovylint-disable A\n// groovylint-enable B\n",
            ),
            // many on a line, and a region with many ends
            ("one line", "/* groovyfmt-ignore UnusedImport */ "),
            ("ends", "// groovyfmt-ignore-end\n// codenarc-enable\n"),
            // the declaration of an annotation
            (
                "annotations",
                "@SuppressWarnings('UnusedImport') class A { }\n",
            ),
        ] {
            let run = |n: usize| {
                std::hint::black_box(lint(&unit.repeat(n)).expect("parses"));
            };
            crate::scaling::assert_scales_up_to(what, run, 500, 32_000, 4, 8);
        }
    }

    #[test]
    fn unused_import_is_linear_in_comment_text() {
        // a substring search of all comment text per import took over 10 s on this (5 MB) in a
        // release build; one word set takes under 1 s
        let run = |n: usize| {
            let imports: String = (0..n).map(|i| format!("import a.C{i}\n")).collect();
            let src = format!(
                "{imports}{}",
                "// lorem ipsum dolor sit amet\n".repeat(n * 16 / 3)
            );
            assert_eq!(unthemed(&src).len(), n);
        };
        // up to 10 MB, the largest file linted
        crate::scaling::assert_scales_up_to(
            "imports against comment text",
            run,
            7_500,
            60_000,
            4,
            8,
        );
    }

    #[test]
    fn static_accessor_import_used_as_a_property() {
        // hoist-core ClusterTask: `traceContextService.capture()` resolves to getTraceContextService()
        let src = "import static a.U.getSvc\nimport static a.U.setOut\nimport static a.U.getGone\nimport a.getThing\nsvc.go()\nout = 1\nthing\n";
        assert_eq!(rules(src), vec![("UnusedImport", 3), ("UnusedImport", 4)]);
    }

    #[test]
    fn static_accessor_import_used_under_each_property_name_groovy_reads() {
        // #181 (Alipsa/matrix MatrixDbUtil): Groovy 2.4.21, 3.0.25 and 4.0.24 read each of
        // these uses through the import; a name whose first two letters are capitals stays
        for (import, used) in [
            ("getSCOPES", "SCOPES"),
            ("getDECIMAL_PRECISION", "DECIMAL_PRECISION"),
            ("isACTIVE", "ACTIVE"),
            ("getHTTPHost", "HTTPHost"),
            ("getURL2", "URL2"),
            ("getUrl", "url"),
            ("getUrl", "Url"),
            ("getQ", "q"),
            ("getQ", "Q"),
            ("isB", "b"),
            ("isB", "B"),
            ("getA1", "a1"),
            ("getA1", "A1"),
            ("get_foo", "_foo"),
            ("get_Bar", "_Bar"),
            ("getaB", "aB"),
            ("get\u{c4}pfel", "\u{e4}pfel"),
            ("get\u{c4}pfel", "\u{c4}pfel"),
            ("get$d", "$d"),
        ] {
            let src = format!("import static a.U.{import}\nprintln {used}\n");
            assert_eq!(rules(&src), vec![], "{src:?}");
            let src =
                format!("import static a.U.{import}\nclass W {{ def go() {{ id({used}) }} }}\n");
            assert_eq!(rules(&src), vec![], "{src:?}");
        }
        for (import, used) in [
            ("setURLX", "URLX"),
            ("setName", "Name"),
            ("setUrlY", "urlY"),
        ] {
            let src = format!("import static a.U.{import}\n{used} = 1\n");
            assert_eq!(rules(&src), vec![], "{src:?}");
        }
        // still unused: no form of the property appears, the import isn't static, or there
        // is no property (`get` alone)
        for src in [
            "import static a.U.getSCOPES\nprintln scopesList\n",
            "import static a.U.getHTTPHost\nprintln host\n",
            "import static a.U.isACTIVE\nprintln inactive\n",
            "import static a.U.setURLX\nURL = 1\n",
            "import a.getSCOPES\nprintln SCOPES\n",
            "import static a.U.get\nprintln x\n",
        ] {
            assert_eq!(rules(src), vec![("UnusedImport", 1)], "{src:?}");
        }
    }

    #[test]
    fn aliased_import_checks_alias() {
        assert_eq!(rules("import a.b.Long as L\nL x = null\n"), vec![]);
        assert_eq!(
            rules("import a.b.Long as L\nLong x = null\n"),
            vec![("UnusedImport", 1)]
        );
    }

    #[test]
    fn gstrings() {
        let src = "def a = \"plain\"\ndef b = \"hi ${a}\"\ndef c = 'single'\ndef d = \"it's\"\n";
        assert_eq!(rules(src), vec![("UnnecessaryGString", 1)]);
    }

    #[test]
    fn semicolons() {
        assert_eq!(
            rules("def a = 1;\ndef b = 2; def c = 3\n"),
            vec![("UnnecessarySemicolon", 1)]
        );
        assert_eq!(rules("for (int i = 0; i < 3; i++) { println i }\n"), vec![]);
    }

    #[test]
    fn empty_catch_blocks() {
        let src = "try { x() } catch (Exception e) { }\ntry { x() } catch (Exception ignored) { }\ntry { x() } catch (Exception e) { log(e) }\n";
        assert_eq!(rules(src), vec![("EmptyCatchBlock", 1)]);
    }

    #[test]
    fn empty_blocks() {
        let src = "if (a) { }\nif (a) { x() } else { }\ntry { } finally { }\nwhile (a) { }\nfor (i in 0..2) { }\nif (a) {\n  // intentionally nothing\n}\n";
        assert_eq!(
            rules(src),
            vec![
                ("EmptyIfStatement", 1),
                ("EmptyElseBlock", 2),
                ("EmptyTryBlock", 3),
                ("EmptyFinallyBlock", 3),
                ("EmptyWhileStatement", 4),
                ("EmptyForStatement", 5),
            ]
        );
        // a condition that calls, assigns or increments does the loop's work
        let src = "while (reader.read() != -1) { }\nwhile ((line = next()) != null) { }\nwhile (i++ < n) { }\nfor (; it.next() != x; ) { }\nwhile (true) { }\nfor (x in [1, 2]) { }\nfor (int i = 0; i < n; i++) { }\nwhile (a.b) { }\n";
        assert_eq!(
            rules(src),
            vec![
                ("ForLoopShouldBeWhileLoop", 4),
                ("EmptyWhileStatement", 5),
                ("EmptyForStatement", 6),
                ("EmptyForStatement", 7),
                ("EmptyWhileStatement", 8),
            ]
        );
        // a for-in loop over anything but a literal may drain an iterator; a classic `for`
        // whose update calls or assigns walks something
        let src = "for (d in data) { }\nfor (d in rows()) { }\nfor (String s : it) { }\nfor (i in 0..<n) { }\nfor (k in [a: 1]) { }\nfor (c in 'abc') { }\nfor (x in [f(), g()]) { }\nfor (n = head; n.next != null; n = n.next) { }\nfor (; it.hasNext(); it.next()) { }\nfor (;;) { }\n";
        assert_eq!(
            rules(src),
            vec![
                ("EmptyForStatement", 4),
                ("EmptyForStatement", 5),
                ("EmptyForStatement", 6),
                ("EmptyForStatement", 10),
            ]
        );
    }

    #[test]
    fn empty_for_counting_on_locals_is_flagged() {
        // an update that only counts is no work; one that reads a field or calls walks
        let src = "for (int i = 0; i < n; i += 1) { }\nfor (i = 0; i < n; i = i + 1) { }\nfor (int i = n; i > 0; i -= 2) { }\nfor (n = head; n.next != null; n = n.next) {}\nfor (; n; n = n[0]) { }\nfor (; i < n; i = step(i)) { }\nfor (; i < n; i++, j++) { }\nfor (; i < n; i++, it.next()) { }\n";
        assert_eq!(
            rules(src),
            vec![
                ("EmptyForStatement", 1),
                ("EmptyForStatement", 2),
                ("EmptyForStatement", 3),
                ("EmptyForStatement", 7),
            ]
        );
        // a parenthesized literal is a literal; a call in a range's bounds only sizes it
        let src = "for (i in (0..<n)) {}\nfor (x in ([1,2])) {}\nfor (i in 0..<list.size()) {}\nfor (x in (data)) {}\nfor (x in ([f()])) {}\n";
        assert_eq!(
            rules(src),
            vec![
                ("EmptyForStatement", 1),
                ("EmptyForStatement", 2),
                ("EmptyForStatement", 3),
            ]
        );
    }

    #[test]
    fn conditionals() {
        let src = "if (x = 1) { f() }\nwhile ((y = next())) { f() }\nif (x == 1) { f() }\nif (true) { f() }\nif (x == x) { f() }\nif (f() == f()) { g() }\n";
        assert_eq!(
            rules(src),
            vec![
                ("AssignmentInConditional", 1),
                ("ConstantIfExpression", 4),
                ("ComparisonWithSelf", 5),
            ]
        );
    }

    #[test]
    fn an_assigned_match_is_a_fine_condition() {
        let src = "if (m = s =~ /a/) { f(m) }\nif (m = (s =~ /a/)) { f(m) }\nif (b = s ==~ /a/) { f(b) }\nif (x = y) { f(x) }\n";
        assert_eq!(
            rules(src),
            vec![
                ("AssignmentInConditional", 3),
                ("AssignmentInConditional", 4),
            ]
        );
    }

    #[test]
    fn duplicate_keys_and_cases() {
        let src = "def m = [a: 1, 'a': 2, b: 3, 1: 'x', '1': 'y', \"${k}\": 4, \"${k}\": 5]\nswitch (x) {\n  case 1: f(); break\n  case 2: g(); break\n  case 1: h(); break\n  case 'a': f(); break\n  case '1': f(); break\n  case \"a\": f(); break\n  case '''a''': f(); break\n}\n";
        assert_eq!(
            rules(src),
            vec![
                ("DuplicateMapKey", 1),
                ("DuplicateCaseStatement", 5),
                ("DuplicateCaseStatement", 8),
                ("UnnecessaryGString", 8),
                ("DuplicateCaseStatement", 9)
            ]
        );
    }

    #[test]
    fn every_rule_fires_and_every_emitted_rule_is_registered() {
        let src = "import a.B\nimport a.B\nimport c.Unused\ndef s = \"x\";\ntry { f() } catch (e) { }\nif (true) { }\nif (a = 1) { f() } else { }\ntry { } finally { }\nwhile (a) { }\nfor (i in 0..2) { }\ndef m = [a: 1, a: 2]\nswitch (x) { case 1: f(); break\n case 1: g() }\nif (x == x) { f() }\nB.go()\n";
        let mut emitted: HashSet<&str> =
            lint(src).expect("parses").iter().map(|v| v.rule).collect();
        let jenkins = "pipeline {\n agent foo\n agent none\n def x = 1\n bogus { }\n options { parameters([]) }\n stages {\n  stage(\"${x}\") {\n   when { onBranch 'x' }\n   steps { if (x) { } }\n  }\n  stage('a') { }\n  stage('a') { steps { echo 1 } }\n }\n}\n";
        let gradle = "repositories { jcenter() }\ndependencies { compile 'a:b:+' }\ntask t << { }\nversion '1'\ndependencies {\n implementation('a:b:1')\n implementation group: 'a', name: 'b'\n}\n";
        let spock = "class S extends Specification {\n  def 'nested'() {\n    for (x in xs) {\n      expect:\n      x\n    }\n  }\n def f() {\n  when:\n  f()\n  then: 'x'\n  where:\n  a | b\n  2 | 3 | 4\n }\n def g() {\n  then:\n  x\n }\n def h() {\n  expect:\n  xs.each { it > 0 }\n }\n}\n";
        let more = "package p\nimport p.Q\nimport java.util.Date\nclass K {\n private int pf\n private void m() { }\n static { }\n { }\n boolean equals(Object o) { true }\n int hashcode() { 1 }\n String toString() { null }\n}\nclass L {\n boolean equals(String s) { true }\n}\ndef g() {\n def u = 1\n return 1\n f()\n}\ntry { f() } finally { return 1; throw new E(); assert x }\nswitch (x) { }\ndef s = [1, 1] as Set\ndef t = true ? 1 : 2\nassert true\nassert 'a', x.b\nif (1 == 2) { f() }\nif (x != null || x.a) { f() }\nif (x % 2 == 1) { f() }\nl.removeAll(l)\nthrow RuntimeException()\nvoid h() { try { f() } catch (e) { new BadException(e) } }\nDate d = new Q()\ndef bd = new BigDecimal(1.5)\nif (a | b) { f() }\ndef nn = !!x\nsynchronized (l) { }\nfor (; c;) { f() }\nInteger.getInteger('p')\ndef r = (int) Math.random()\ndef io = !x instanceof String\ndef ni = !x in xs\ndef m1 = y.size() % 1\nf(a,,b)\ndef rx = s.split('.')\nif (md != 'a' || md != 'b') { f() }\nif (xs.size() >= 0) { f() }\ndef cc = s.toLowerCase() == 'A'\nif (env.R == true) { f() }\ndef sf = String.format('%s', 1, 2)\nfor (q in qs) { qs.remove(q) }\nif (k == 1) { f() } else if (k == 1) { f() }\nvoid sl(l) {\n def sx = ''\n for (c in l) { sx << c }\n}\nif (z) { def lc = 'a'; lc lc }\n";
        for (name, src) in [
            ("A.groovy", more),
            ("B.groovy", "// groovyfmt-ignore DeadCode\nprintln 1\n"),
            (
                "C.groovy",
                "class D {\n void f() { return 1 }\n def s = \"$(a)\"\n}\n",
            ),
            ("Jenkinsfile", jenkins),
            (
                "Jenkinsfile",
                "pipeline {\n agent any\n environment { A = env.B }\n tools { maven }\n options { retry(1); retry(2) }\n stages {\n  stage('a') {\n   input { ok 'x' }\n   when { beforeAgent 1; not { } }\n   agent any\n   matrix { stages { stage('b') { steps { echo 1 } } } }\n  }\n }\n}\n",
            ),
            ("build.gradle", gradle),
            ("build.gradle", "apply plugin: 'maven'\n"),
            ("S.groovy", spock),
        ] {
            emitted.extend(
                lint_file(Path::new(name), src)
                    .expect("parses")
                    .iter()
                    .map(|v| v.rule),
            );
        }
        for r in themes::PARTS.iter().copied().flatten() {
            let with = options::with_example(r.name);
            let cx = Context::new(|_| None).with_options(&with);
            let path = example_path(r.name, "Example.groovy");
            let vs = lint_with(Path::new(path), r.bad, &cx).expect("parses");
            emitted.extend(vs.iter().map(|v| v.rule));
        }
        let all: HashSet<&str> = RULES.iter().map(|r| r.name).collect();
        assert_eq!(emitted, all);
    }

    /// Every report has its own copy of its message, so a message that quoted a long name in
    /// full would take that much memory for each report.
    #[test]
    fn messages_cut_long_names() {
        let long = "x".repeat(2_000);
        let mut found = std::collections::BTreeSet::new();
        for r in RULES {
            let with = options::with_example(r.name);
            let cx = Context::new(|_| None).with_options(&with);
            let words: HashSet<&str> = r
                .bad
                .split(|c: char| !c.is_alphanumeric() && c != '_')
                .filter(|w| w.starts_with(|c: char| c.is_alphabetic()))
                .collect();
            let path = example_path(r.name, "Example.groovy");
            for w in words {
                for name in [format!("{w}{long}"), format!("{long}{w}")] {
                    let src = replace_word(r.bad, w, &name);
                    for v in lint_opt_in(Path::new(path), &src, None, &cx).unwrap_or_default() {
                        // the string's own text, which no other report has
                        if v.message.len() > 1_000 && v.rule != "UnnecessaryGString" {
                            let start: String = v.message.chars().take(150).collect();
                            found.insert(format!("{} for {w}: {start}", v.rule));
                        }
                    }
                }
            }
        }
        assert!(found.is_empty(), "{found:#?}");
    }

    /// `src` with `to` for each whole word `w`.
    fn replace_word(src: &str, w: &str, to: &str) -> String {
        let part = |c: char| c.is_alphanumeric() || c == '_';
        let mut out = String::new();
        let mut end = 0;
        for (i, _) in src.match_indices(w) {
            if !src[..i].ends_with(part) && !src[i + w.len()..].starts_with(part) {
                out.push_str(&src[end..i]);
                out.push_str(to);
                end = i + w.len();
            }
        }
        out + &src[end..]
    }

    #[test]
    fn exemptions_do_not_fire() {
        // nextflow NextflowDSLImpl: `if( (varX=isVariableX(stm.expression)) )`
        let src = "try { f() } catch (Exception ignore) { }\nif (x += 1) { f() }\nif (\"${x}\") { f() }\nenum E { A, B;\n  int v }\nif ((m = s.find(p))) { f() }\n";
        assert_eq!(rules(src), vec![]);
    }

    #[test]
    fn columns_count_characters_not_bytes() {
        // `é` is two bytes; the `;` is the 12th character but the 13th byte
        let v = unthemed("def s = 'é';\n");
        assert_eq!(
            (v[0].rule, v[0].line, v[0].col, v[0].end_line, v[0].end_col),
            ("UnnecessarySemicolon", 1, 12, 1, 13)
        );
        let v = lint("try { f() } catch (é) {\n}\n").expect("parses");
        assert_eq!(
            (v[0].rule, v[0].line, v[0].col, v[0].end_line, v[0].end_col),
            ("EmptyCatchBlock", 1, 13, 2, 2)
        );
    }

    #[test]
    fn imports_an_include_or_another_import_may_need_are_reported_but_not_fixed() {
        // #192: Hubitat appends the `#include`d library, which uses the file's imports;
        // the last import of a name wins, so removing one can switch the class
        let fixes = |src: &str| -> Vec<(&'static str, usize, bool)> {
            unthemed(src)
                .into_iter()
                .map(|v| (v.rule, v.line, v.fix.is_some()))
                .collect()
        };
        assert_eq!(
            fixes("import a.B\nimport c.D\nimport c.D\nmetadata { }\n#include x.y\n"),
            vec![
                ("UnusedImport", 1, false),
                ("UnusedImport", 2, false),
                ("DuplicateImport", 3, false)
            ]
        );
        assert_eq!(
            fixes("import p.A\nimport q.A\nimport p.A\nA.v\n"),
            vec![("DuplicateImport", 3, false)]
        );
        assert_eq!(
            fixes("import p.A\nimport p.A\nimport q.B\nA.v\nB.v\n"),
            vec![("DuplicateImport", 2, true)]
        );
    }

    #[test]
    fn empty_loop_body_semicolon_is_never_reported() {
        // The `;` is the loop's whole body: removing it would make `println` the body.
        assert_eq!(
            themes::tests::unthemed("while (it.next());\nprintln 'x'\n"),
            []
        );
    }

    #[test]
    fn semicolon_before_a_closure_line_is_kept() {
        // GPars AsyncInvocationWithTimeoutTest: without the `;` the closure becomes an
        // argument of `new DataflowVariable()`
        let src = "final DataflowVariable result = new DataflowVariable();\n{-> result << 20 }.callTimeoutAsync(timeout);\nsleep 3000\n";
        assert_eq!(rules(src), vec![("UnnecessarySemicolon", 2)]);
        // a comment between doesn't matter
        assert_eq!(rules("f();\n// why\n{ -> g() }()\n"), vec![]);
        // bigtop TestBlockRecovery: without the `;`, `x[0]` then `++n` reads as `x[0]++`
        assert_eq!(
            rules("def x = f()[0];\n++n;\nm()\ny();\n--n\n"),
            vec![("UnnecessarySemicolon", 2)]
        );
    }

    #[test]
    fn semicolon_that_keeps_a_method_declaration_away_is_kept() {
        // #211, each checked on Groovy 2.4.21, 3.0.25 and 4.0.24: without the `;`, Groovy 3+
        // reads a top-level type then a call on the next line as a method declaration, an
        // error without a body (`FOO bar()`) and a new method with one (`FOO bar() { 1 }`)
        let semis = |src: &str| {
            lint(src)
                .expect("parses")
                .into_iter()
                .filter(|v| v.rule == "UnnecessarySemicolon")
                .count()
        };
        for src in [
            "FOO;\nbar()\n",
            "Foo;\nbar(int x)\n",
            "FOO;\nbar() { 1 }\n",
            "FOO;\nbar(x) { x }\n",
            "FOO;\nbar()\n{ 1 }\n",
            "a.B;\nbar()\n",
            "java.util.List;\nbar()\n",
            "FOO.BAR;\nbar()\n",
            "Foo.Bar;\nbar(a, b)\n",
            "List<String>;\nbar()\n",
            "Foo<T>;\nbar()\n",
            "String[];\nbar()\n",
            "FOO;\nbar(x)\n",
            "FOO;\nbar(x = 1)\n",
            "FOO;\nbar(Foo)\n",
            "FOO;\nbar(Foo x, int y)\n",
            "FOO;\nbar(it)\n",
            "FOO;\n'bar'()\n",
            "FOO;\n\"bar\"()\n",
            "FOO;\nBar()\n",
            "FOO;\nyield()\n",
            "FOO; // c\n\n// d\nbar()\n",
            "FOO;;\nbar()\n",
            "FOO /* c */;\nbar()\n",
            "FOO;\nbar ()\n",
            "class A {}\nFOO;\nbar()\n",
            // conservative: Groovy reads these two statements, as no argument can be a parameter
            "FOO;\nbar(1)\n",
            "FOO;\nbar(x.y)\n",
            // #308, on 2.5.23, 3.0.22 and 4.0.24: a declaration with no type gives its name
            // as the type, also in a class, where the next member is the constructor
            "def FOO;\nbar()\n",
            "@Field FOO;\nbar()\n",
            "def FOO;\n'bar'()\n",
            "class S {\n  static FOO;\n  S() { }\n}\n",
            "class S {\n  private FOO;\n\n  S() { }\n}\n",
            "class S {\n  @Deprecated FOO;\n  S() { }\n}\n",
            "class S {\n  static FOO; // c\n  /* d */ S() { }\n}\n",
            "class S {\n  static var FOO;\n  S() { }\n}\n",
            "class S {\n  static FOO;\n  S /* c */ () { }\n}\n",
            "FOO;\nbar /* c */ () { 1 }\n",
            "def FOO;\n$/bar/$() { 1 }\n",
            "def FOO;\n/bar/()\n",
            "def FOO;\n'''bar'''()\n",
            "def FOO;\n'it\\'s'()\n",
        ] {
            assert_eq!(semis(src), 0, "{src:?}");
        }
        // still two members or statements without the `;` on all three
        for src in [
            "class S {\n  static foo;\n  S() { }\n}\n",
            "class S {\n  static Object FOO;\n  S() { }\n}\n",
            "class S {\n  static A, FOO;\n  S() { }\n}\n",
            "class S {\n  static A = FOO;\n  S() { }\n}\n",
            "class S {\n  static FOO;\n  private S() { }\n}\n",
            "class S {\n  static FOO;\n  @Deprecated S() { }\n}\n",
            "def f() {\n  def FOO;\n  bar()\n}\n",
        ] {
            assert_eq!(semis(src), 1, "{src:?}");
        }
        // same meaning without the `;` on all three
        for src in [
            "foo;\nbar()\n",
            "a.b;\nbar()\n",
            "A.b;\nbar()\n",
            "this.FOO;\nbar()\n",
            "super.FOO;\nbar()\n",
            "FOO.class;\nbar()\n",
            "L: FOO;\nbar()\n",
            "x = FOO;\nbar()\n",
            "foo();\nbar()\n",
            "FOO();\nbar()\n",
            "String x;\nbar()\n",
            "def x;\nbar()\n",
            "FOO;\nbar x\n",
            "FOO;\nbar\n",
            "FOO;\nbar = 1\n",
            "FOO;\nbar {}\n",
            "FOO;\ndef bar() {}\n",
            // not at the top level, where no method can be declared
            "def m() {\n  FOO;\n  bar()\n}\n",
            "c = {\n  FOO;\n  bar()\n}\n",
            "if (c) {\n  FOO;\n  bar()\n}\n",
        ] {
            assert_eq!(semis(src), 1, "{src:?}");
        }
    }

    #[test]
    fn annotated_imports_are_never_unused() {
        // a Jenkins shared library or a Grape dependency is loaded by the annotation
        let src =
            "@Library('lib@master')\nimport org.foo.Zot\n@Grab('a:b:1') import c.D\nimport e.F\n";
        let v = unthemed(src);
        assert_eq!(
            v.iter().map(|v| (v.rule, v.line)).collect::<Vec<_>>(),
            vec![("UnusedImport", 4)]
        );
        let dup = unthemed("@Grab('a:b:1') import c.D\n@Grab('a:b:1') import c.D\nD.go()\n");
        assert_eq!(dup.len(), 1);
        assert_eq!((dup[0].rule, dup[0].fix.clone()), ("DuplicateImport", None));
    }

    #[test]
    fn gorm_where_queries_compare_a_property_with_a_variable() {
        let cfg = |src: &str| -> Vec<(&'static str, usize)> {
            rules(src)
                .into_iter()
                .filter(|(r, _)| *r == "ComparisonWithSelf")
                .collect()
        };
        // grails-core WhereQueryVariableScopeService, EmbeddedWhereClauseSpec, WhereMethodSpec
        let src = "def f(String title) {\n    Book.where {\n        title == title\n    }.list()\n}\ninterface S {\n    @Where({ contexts { n == n } })\n    List f(String n)\n}\nPerson.where { age > age && pets { age > age } }\nwhere { a == a }\n";
        assert_eq!(cfg(src), vec![]);
        // other closures still count
        let src =
            "xs.findAll { title == title }\ndef where(x) { x == x }\nBook.where(title == title)\n";
        assert_eq!(
            cfg(src),
            vec![
                ("ComparisonWithSelf", 1),
                ("ComparisonWithSelf", 2),
                ("ComparisonWithSelf", 3)
            ]
        );
    }

    #[test]
    fn explain_examples_show_their_rule_and_fixable_matches_the_fixes() {
        for r in RULES {
            // the domain rules look at the file name
            let named = r.name == "ClassJavadoc" || themes::NOT_IN_TESTS.contains(&r.name);
            let other = if named {
                "Example.groovy"
            } else {
                "MathSpec.groovy"
            };
            let path = example_path(r.name, other);
            let with = options::with_example(r.name);
            let cx = Context::new(|_| None).with_options(&with);
            let fired = |src: &str| {
                lint_with(Path::new(path), src, &cx)
                    .expect(src)
                    .into_iter()
                    .filter(|v| v.rule == r.name)
                    .collect::<Vec<_>>()
            };
            let bad = fired(r.bad);
            assert!(!bad.is_empty(), "{}: bad example doesn't fire", r.name);
            assert!(fired(r.good).is_empty(), "{}: good example fires", r.name);
            assert_eq!(bad.iter().all(|v| v.fix.is_some()), r.fixable, "{}", r.name);
            assert!(!r.why.is_empty(), "{}", r.name);
        }
        for name in PARTLY_FIXABLE {
            let r = RULES.iter().find(|r| r.name == *name).expect(name);
            assert!(!r.fixable, "{name}");
        }
    }

    #[test]
    fn presets_follow_the_rules() {
        let of = |p: &str| RULES.iter().filter(|r| in_preset(p, r)).count();
        assert!(PRESETS.iter().all(|p| of(p) > 0), "each has an arm");
        assert_eq!(of("all"), RULES.len());
        assert_eq!(of("nope"), 0);
        // the names the domain presets go by: each module's rules follow them
        for (preset, module) in [
            ("gradle", gradle::RULES),
            ("jenkins", jenkins::RULES),
            ("spock", spock::RULES),
        ] {
            for r in module {
                assert!(in_preset(preset, r), "{} isn't in {preset}", r.name);
            }
        }
    }

    #[test]
    fn docs_rule_counts_match_rules() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        // the crates.io package has no docs/, so the test runs in a checkout only
        if !root.join("docs").is_dir() {
            return;
        }
        let read = |p: &str| std::fs::read_to_string(root.join(p)).expect(p);
        let (n, on) = (RULES.len(), RULES.iter().filter(|r| r.default).count());
        let want = format!("{n} rules, {on} on by default");
        assert!(read("README.md").contains(&want), "README.md: {want}");
        let want = format!("has {n} rules, {on} of them on by default");
        let docs = read("docs/lint.md");
        assert!(docs.contains(&want), "docs/lint.md: {want}");
        // each rule's row: its default, and whether --fix fixes it
        for r in RULES {
            let start = format!("| {} | {} | ", r.name, if r.default { "on" } else { "off" });
            let row = docs.lines().find(|l| l.starts_with(&start));
            let row = row.unwrap_or_else(|| panic!("docs/lint.md: no row `{start}`"));
            let fixable = r.fixable || PARTLY_FIXABLE.contains(&r.name);
            let says = row.contains("Fixable") || row.contains("Partly fixable");
            assert_eq!(says, fixable, "docs/lint.md: {row}");
        }
    }

    #[test]
    fn unparseable_is_not_linted() {
        assert_eq!(lint("def x = {\n"), Err("parse error"));
    }
}
