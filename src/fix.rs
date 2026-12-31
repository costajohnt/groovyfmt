//! `--lint --fix`: apply the edits of the violations that have one (`Violation::fix`):
//! delete what UnusedImport, DuplicateImport, ImportFromSamePackage, UnnecessarySemicolon
//! and Groovy24EmptyElement flag, single-quote what UnnecessaryGString flags, and rewrite
//! what the fixable Gradle rules flag. Then prove the
//! result safe, as `format` does its output. The fixed text must parse cleanly; its tokens
//! outside the edited ranges must be the input's outside them; its parse tree outside them
//! must have the input's shape (so a removed `;` can't join two statements, or make a
//! statement another's body, and a rewritten statement can't take in its neighbor); and
//! linting it must find the input's other violations and nothing new, of the rules that are
//! on. Otherwise the file is left as it was. A rewritten dependency must also parse as the same call. One fix can
//! expose another, and of two overlapping edits only the first is made in a round,
//! so this runs rounds until one finds nothing to fix. A fix failing the checks on its own is
//! dropped, its report left standing, and the others are made without it.

use crate::equiv::{Shape, non_whitespace, shape, tokens, within};
use crate::lint::{Context, Edit, Source, Violation, lint_opt_in};
use std::collections::HashSet;
use std::ops::Range;
use std::path::Path;
use tree_sitter::Node;

#[derive(Debug, PartialEq)]
pub enum Fix {
    /// Nothing to fix.
    Nothing,
    /// The fixed text, and the violations fixed.
    Fixed(String, Vec<Violation>),
    /// The file doesn't parse, or a fix failed a check; nothing changes.
    Refused(&'static str),
}

/// Rounds before leaving a file whose fixes keep exposing more, with the fixes made so far:
/// one per level of nesting (`task a << { task b << { } }`). With every rule on, no file of the
/// 24,000 in the test corpus takes more than four, the last of which finds nothing left. Each
/// round lints and parses the file twice, so this is also what nested code costs at most.
const MAX_ROUNDS: usize = 16;

/// Rules whose fix rewrites a dependency statement, which must parse as the same call.
const CALL_REWRITES: &[&str] = &["GradleDependencyParentheses", "GradleDependencyTuple"];
/// The rule whose fixes come in runs (`a();;;`), each edit a `;`.
const SEMICOLON: &str = "UnnecessarySemicolon";
/// The rule whose fix turns a call into an assignment of the same value to its property.
const ASSIGNMENT_REWRITE: &str = "GradleSpaceAssignment";
/// Rules whose fix takes a word away, which gives the same code around it another kind in the
/// tree: the kind it had, and the one it may have instead. The grammar reads a method without
/// a type as a constructor, whatever its name.
const OTHER_KINDS: &[(&str, &str, &str)] = &[
    (
        "UnnecessaryDefInMethodDeclaration",
        "method_declaration",
        "constructor_declaration",
    ),
    (
        "UnnecessaryPublicModifier",
        "constructor_declaration",
        "method_declaration",
    ),
    (
        "UnnecessaryReturnKeyword",
        "return_statement",
        "expression_statement",
    ),
];

/// Rules whose fix leaves a declaration with a type and without `def`.
const TYPED: &[&str] = &[
    "NoDef",
    "UnnecessaryDefInVariableDeclaration",
    "VariableTypeRequired",
];

/// Fix the violations of `src`, the text of `path` (which decides the Jenkins, Gradle and
/// Spock rules), that have a fix and that `wanted` (a rule enabled in the config, and not
/// in the baseline) accepts; it is also given the text the violation is in. `compile` is
/// the config's `gradle_compile_replacement`, which makes `compile` dependencies fixable.
/// `cx` gives the Gradle files around a build script (`Projects::gradle_context`); every
/// rule is checked, without Spock bases from the project, but for those without a fix that
/// a pattern or a list of names in the config is for, and those on sizes and texts.
pub fn fix(
    path: &Path,
    src: &str,
    compile: Option<&str>,
    cx: &Context,
    wanted: impl Fn(&Violation, &str) -> bool,
) -> Fix {
    // one budget for the patterns in the config, however many lints this takes
    let _fixing = crate::lint::fixing();
    let needed = crate::lint::for_fixing(cx);
    let cx = &cx.for_fixing(&needed);
    let mut text = src.to_string();
    let mut fixed = Vec::new();
    // why a fix was dropped, reported when no other fix is made
    let mut dropped = None;
    for _ in 0..MAX_ROUNDS {
        let vs = match judged(path, &text, compile, cx) {
            Ok(vs) => vs,
            Err(why) => return Fix::Refused(why),
        };
        let (todo, keep): (Vec<_>, Vec<_>) = vs
            .into_iter()
            .partition(|v| v.fix.is_some() && wanted(v, &text));
        if todo.is_empty() {
            break;
        }
        match round(path, &text, todo, &keep, compile, cx, &wanted, &mut dropped) {
            Err(why) => return Fix::Refused(why),
            Ok(None) => break,
            Ok(Some((out, done))) => {
                fixed.extend(done);
                text = out;
            }
        }
    }
    match (fixed.is_empty(), dropped) {
        (false, _) => Fix::Fixed(text, fixed),
        (true, Some(why)) => Fix::Refused(why),
        (true, None) => Fix::Nothing,
    }
}

/// `lint_opt_in` without the reports of rules that are off and that `cx` knows to be: what
/// those say of code that is only half in their shape must not stand in the way of a fix.
fn judged(
    path: &Path,
    text: &str,
    compile: Option<&str>,
    cx: &Context,
) -> Result<Vec<Violation>, &'static str> {
    let mut vs = lint_opt_in(path, text, compile, cx)?;
    vs.retain(|v| !cx.is_off(v.rule));
    Ok(vs)
}

/// One round: the text with `todo`'s edits made, and the violations that fixes. An edit that
/// fails the checks on its own is dropped (`dropped` gets why, the first time; found by
/// `bisect`), and the rest are tried again; `None` when all are dropped. Edits that fail
/// together but not alone wait in part for the next round: of a run of `;`s that can't all go
/// (`case 1: ;;`) those in the first half, else those of the rules that don't go together. An
/// error when other edits of one rule fail so.
#[allow(clippy::too_many_arguments)] // `fix`'s state, passed down
fn round(
    path: &Path,
    text: &str,
    mut todo: Vec<Violation>,
    keep: &[Violation],
    compile: Option<&str>,
    cx: &Context,
    wanted: &impl Fn(&Violation, &str) -> bool,
    dropped: &mut Option<&'static str>,
) -> Result<Option<(String, Vec<Violation>)>, &'static str> {
    let attempt = |es: &[Edit], calls: &[&str]| {
        let (out, inserted) = apply(text, es);
        let auto = |v: &Violation| v.fix.is_some() && wanted(v, &out);
        check(
            path, text, &out, es, &inserted, calls, keep, compile, cx, &auto,
        )
        .map(|()| out)
    };
    while !todo.is_empty() {
        let (made, done) = edits(&todo);
        let es: Vec<Edit> = made.iter().filter_map(|&i| todo[i].fix.clone()).collect();
        let calls: Vec<&str> = made.iter().map(|&i| todo[i].rule).collect();
        match attempt(&es, &calls) {
            Ok(out) => {
                let done = todo
                    .into_iter()
                    .zip(done)
                    .filter(|(_, d)| *d)
                    .map(|(v, _)| v)
                    .collect();
                return Ok(Some((out, done)));
            }
            Err(why) => {
                let mut rules = calls.clone();
                rules.sort_unstable();
                rules.dedup();
                // the edits of each rule may pass without those of the others, which takes two
                // checks for each rule to find, where `bisect` would try each edit: then those
                // that go together are made, and the others wait for the next round
                let of = |rules: &[&str]| {
                    let some = es.iter().zip(&calls).filter(|(_, r)| rules.contains(r));
                    let (es, calls): (Vec<Edit>, Vec<&str>) =
                        some.map(|(e, r)| (e.clone(), *r)).unzip();
                    attempt(&es, &calls).is_ok()
                };
                let mut together: Vec<&str> = Vec::new();
                let apart = rules.len() > 1
                    && rules.iter().all(|r| {
                        together.push(*r);
                        of(&together) || {
                            together.pop();
                            of(&[*r])
                        }
                    });
                let (mut bad, mut split) = (Vec::new(), Vec::new());
                if !apart {
                    bisect(&attempt, &es, &calls, 0, &mut bad, &mut split);
                }
                if !bad.is_empty() {
                    dropped.get_or_insert(why);
                }
                if bad.is_empty() {
                    // the edits just before `mid` that are in one run with the one at it
                    let one_run = |k: &usize| {
                        calls[*k] == SEMICOLON
                            && calls[k + 1] == SEMICOLON
                            && !text[es[*k].range.end..es[k + 1].range.start].contains('\n')
                    };
                    for mid in split {
                        bad.extend((0..mid).rev().take_while(one_run));
                    }
                }
                if bad.is_empty() {
                    if rules.len() == 1 {
                        return Err(why);
                    }
                    if !apart {
                        together = vec![rules[0]];
                    }
                    todo.retain(|v| together.contains(&v.rule));
                    continue;
                }
                let bad: HashSet<usize> = bad.into_iter().map(|k| made[k]).collect();
                let mut i = 0;
                todo.retain(|_| {
                    i += 1;
                    !bad.contains(&(i - 1))
                });
            }
        }
    }
    Ok(None)
}

/// Given edits that fail the checks together, add to `bad` (offset by `at`) each that fails
/// them alone: halves are checked and only failing ones split again, so k bad edits of n
/// take O(k log n) checks, not n. A set failing while both its halves pass fails only in
/// combination: its edits are not dropped, and `split` gets where its second half starts.
// ponytail: an edit failing alone inside a passing half is kept; the round's final check
// covers the whole set anyway, and a set left failing with none found refuses the file
fn bisect<T>(
    attempt: &impl Fn(&[Edit], &[&str]) -> Result<T, &'static str>,
    es: &[Edit],
    calls: &[&str],
    at: usize,
    bad: &mut Vec<usize>,
    split: &mut Vec<usize>,
) {
    if es.len() == 1 {
        bad.push(at);
        return;
    }
    let mid = es.len() / 2;
    let mut whole = true;
    for (lo, hi) in [(0, mid), (mid, es.len())] {
        if attempt(&es[lo..hi], &calls[lo..hi]).is_err() {
            whole = false;
            bisect(attempt, &es[lo..hi], &calls[lo..hi], at + lo, bad, split);
        }
    }
    if whole {
        split.push(at + mid);
    }
}

/// The violations whose edits to make this round (sorted, none overlapping another), and
/// for each violation whether this round fixes it: its edit is made, or lies in a range one
/// made deletes (the `;` of a removed import line goes with the line). An edit overlapping
/// one made otherwise waits for the next round, which lints the text again.
fn edits(todo: &[Violation]) -> (Vec<usize>, Vec<bool>) {
    let mut order: Vec<usize> = (0..todo.len()).collect();
    let range = |i: usize| todo[i].fix.as_ref().map_or(0..0, |e| e.range.clone());
    order.sort_by_key(|&i| (range(i).start, std::cmp::Reverse(range(i).end)));
    let mut out: Vec<usize> = Vec::new();
    let mut done = vec![false; todo.len()];
    for i in order {
        let Some(e) = &todo[i].fix else {
            continue;
        };
        // the same edit for several violations (GradleRemovedApi's import for each use of
        // a name) is made once, and fixes them all
        let same = |l: &&usize| range(**l) == e.range;
        if (out.iter().rev().take_while(same)).any(|&l| todo[l].fix.as_ref() == Some(e)) {
            done[i] = true;
            continue;
        }
        match out.last().and_then(|&l| todo[l].fix.as_ref()) {
            Some(last) if e.range.start < last.range.end => {
                done[i] = last.with.is_empty() && e.range.end <= last.range.end;
            }
            // a blank line after an import that goes may have nothing to follow
            Some(last) if e.range == (last.range.end..last.range.end) && last.with.is_empty() => {}
            _ => {
                out.push(i);
                done[i] = true;
            }
        }
    }
    (out, done)
}

/// The text with `edits` made, and where each edit's new text is in it.
fn apply(src: &str, edits: &[Edit]) -> (String, Vec<Range<usize>>) {
    let mut out = String::with_capacity(src.len());
    let mut inserted = Vec::new();
    let mut at = 0;
    for e in edits {
        out.push_str(&src[at..e.range.start]);
        inserted.push(out.len()..out.len() + e.with.len());
        out.push_str(&e.with);
        at = e.range.end;
    }
    out.push_str(&src[at..]);
    (out, inserted)
}

#[cfg(test)]
thread_local! {
    /// Checks run on this thread, so a test can bound the work of a round.
    static CHECKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// `calls` is each edit's rule, which says whether it rewrites a dependency statement
/// (`CALL_REWRITES`) or turns a call into an assignment (`ASSIGNMENT_REWRITE`).
#[allow(clippy::too_many_arguments)] // the two texts and the edits between them
fn check(
    path: &Path,
    src: &str,
    out: &str,
    edits: &[Edit],
    inserted: &[Range<usize>],
    calls: &[&str],
    keep: &[Violation],
    compile: Option<&str>,
    cx: &Context,
    auto: &impl Fn(&Violation) -> bool,
) -> Result<(), &'static str> {
    #[cfg(test)]
    CHECKS.with(|c| c.set(c.get() + 1));
    let removed: Vec<Range<usize>> = edits.iter().map(|e| e.range.clone()).collect();
    let parse = |src| crate::nextflow::parse(path, src).0;
    let (before, after) = (parse(src), parse(out));
    if after.root_node().has_error() {
        return Err("the fixed file would not parse");
    }
    let (b, a) = (before.root_node(), after.root_node());
    let calls_in = std::cell::LazyCell::new(|| (Source::new(src, b), Source::new(out, a)));
    for ((e, ins), rule) in edits.iter().zip(inserted).zip(calls) {
        if CALL_REWRITES.contains(rule)
            && !crate::lint::same_call(&calls_in.0, b, &e.range, &calls_in.1, a, ins)
        {
            return Err("a rewritten dependency would parse as a different call");
        }
        if *rule == ASSIGNMENT_REWRITE
            && !crate::lint::same_assignment(&calls_in.0, b, &e.range, out, a, ins)
        {
            return Err("a space assignment would not become the same assignment");
        }
    }
    // A net under UnusedImport's own idea of a use (#165 slipped past it, and past the
    // checks below, which compare trees, not names): a removed import's name must not be
    // left as an identifier anywhere but the name or alias of another import, nor a static
    // accessor import's property name (`SCOPES` for `getSCOPES`, #181).
    let gone: Vec<(String, String)> = edits
        .iter()
        .zip(calls)
        .filter(|(_, r)| **r == "UnusedImport")
        .flat_map(|(e, _)| import_symbols(src, b, &e.range))
        .collect();
    // Hubitat appends an `#include`d library to the file, and it can use any import (#192)
    if crate::lint::hubitat_include(src, b)
        && edits
            .iter()
            .any(|e| !import_symbols(src, b, &e.range).is_empty())
    {
        return Err("an #include'd library can use any import of the file");
    }
    if !gone.is_empty()
        && identifiers(out, a).iter().any(|(at, t)| {
            let still = |package: &str| {
                package.is_empty() || !crate::lint::ends_full_name(out, *at, package)
            };
            gone.iter().any(|(g, package)| g == t && still(package))
        })
    {
        return Err("a removed import's name is still used");
    }
    // an edit that changes only whitespace must leave every token as it was, those in its range
    // too
    let spaces = |e: &Edit| non_whitespace(&src[e.range.clone()]).eq(non_whitespace(&e.with));
    let (cut, put): (Vec<_>, Vec<_>) = edits
        .iter()
        .zip(inserted)
        .filter(|(e, _)| !spaces(e))
        .map(|(e, ins)| (e.range.clone(), ins.clone()))
        .unzip();
    // what a rewrite that keeps the code (`rewritten`) takes and adds, instead of all of its range
    let (mut old, mut new) = (Vec::new(), Vec::new());
    for (i, (e, ins)) in edits.iter().zip(inserted).enumerate() {
        let rule = calls.get(i).copied().unwrap_or_default();
        if let Some((taken, added)) = crate::lint::rewritten(rule, src, e) {
            let shift = |by: usize| move |r: Range<usize>| r.start + by..r.end + by;
            old.extend(taken.into_iter().map(shift(e.range.start)));
            new.extend(added.into_iter().map(shift(ins.start)));
        } else if !spaces(e) {
            old.push(e.range.clone());
            new.push(ins.clone());
        }
    }
    // comments too must match exactly: no fix edits whitespace outside its ranges
    if tokens(src, &before, &old, false) != tokens(out, &after, &new, false) {
        return Err("tokens other than the edited ones would change");
    }
    let language: tree_sitter::Language = crate::GROOVY.into();
    let id = |kind| language.id_for_node_kind(kind, true);
    let others: Vec<_> = OTHER_KINDS
        .iter()
        .filter(|(rule, _, _)| calls.contains(rule))
        .map(|(_, from, to)| (id(from), id(to)))
        .collect();
    // `def a = 1` has a node for `a = 1` that `int a = 1` does not
    let declarator = calls
        .iter()
        .any(|r| TYPED.contains(r))
        .then(|| id("variable_declarator"));
    let same = |mut shape: Shape| {
        if let Some(out) = declarator {
            let mut open = Vec::new();
            shape.retain_mut(|(kind, _, depth)| {
                while open.pop_if(|d| *d >= *depth).is_some() {}
                let own = *depth;
                *depth -= open.len();
                if *kind == out {
                    open.push(own);
                }
                *kind != out
            });
        }
        for (kind, _, _) in &mut shape {
            // both to the same one of the two: another rule may change the other way round
            if let Some((a, b)) = others.iter().find(|(a, b)| a == kind || b == kind) {
                *kind = *a.min(b);
            }
        }
        shape
    };
    if same(shape(&before, &cut)) != same(shape(&after, &put)) {
        return Err("the parse tree would change shape");
    }
    // without the parentheses around it, a line that starts with an operator may be a statement of
    // its own, or not compile on Groovy 2.4. The trees above leave out what an edit changed
    let in_brackets = |e: &Edit| src[e.range.clone()].contains(['(', '[']);
    if edits.iter().any(in_brackets) {
        let was = crate::lint::loose_lines(src, b, &cut);
        // a line that starts with an operand began a statement, and with `(` it still does:
        // `a.plus(b).c()` as `(a + b).c()`
        let first = |t: &str, at: usize| {
            t[..at].trim_end_matches([' ', '\t']).ends_with('\n')
                && t[at..].starts_with(|c: char| c.is_alphanumeric() || "_$'\"".contains(c))
        };
        let began: Vec<_> = (edits.iter().zip(inserted))
            .filter(|(e, ins)| first(src, e.range.start) && out[ins.start..].starts_with('('))
            .map(|(_, ins)| ins.start)
            .collect();
        let mut put = put.clone();
        for r in &mut put {
            r.start += usize::from(began.binary_search(&r.start).is_ok());
        }
        let is = crate::lint::loose_lines(out, a, &put);
        if is.0 > was.0 || is.1 > was.1 {
            return Err("a line would no longer belong to the one before it");
        }
    }
    // the grammar reads `FOO` then `bar()` as two statements, as Groovy 2 does, but Groovy 3+
    // reads one method declaration (#211); the trees above can't see that
    if joined(src, b) < joined(out, a) {
        return Err("two statements would join into a method declaration on Groovy 3+");
    }
    // the other violations stay, except one inside an edited range (a `;` whose rule is off,
    // an unused import that is also unnecessary, a dynamic version in a rewritten
    // dependency), whose counterpart in the new text isn't compared either; new fixable ones
    // are left for the next round. One whose span holds a replacement is compared by rule
    // alone, as its message can quote the replaced code (`"a" == "b"` for a comparison whose
    // strings are single-quoted, or a dependency's suggested string with the new quotes).
    // What depends on the rest of the file isn't compared: removing the last import makes the file
    // shorter, and also removes a missing blank line after it.
    let key = |v: &Violation, replaced: &[Range<usize>]| {
        // an insertion where the span starts or ends isn't in it
        let from = replaced.partition_point(|r| r.start < v.span.start);
        let quotes = (replaced[from..].iter())
            .take_while(|r| r.end <= v.span.end)
            .any(|r| !r.is_empty() || v.span.start < r.start && r.end < v.span.end);
        (v.rule, (!quotes).then(|| v.message.clone()))
    };
    let replaced: Vec<Range<usize>> = edits
        .iter()
        .filter(|e| !e.with.is_empty())
        .map(|e| e.range.clone())
        .collect();
    let mut want: Vec<_> = keep
        .iter()
        .filter(|v| {
            !crate::lint::depends_on_the_rest(v.rule)
                && !within(&removed, &v.span)
                && !v.fix.as_ref().is_some_and(|e| within(&removed, &e.range))
        })
        .map(|v| key(v, &replaced))
        .collect();
    let new: Vec<Range<usize>> = inserted.iter().filter(|r| !r.is_empty()).cloned().collect();
    let vs = judged(path, out, compile, cx).map_err(|_| "the fixed file would not parse")?;
    let mut got: Vec<_> = vs
        .iter()
        .filter(|v| !crate::lint::depends_on_the_rest(v.rule) && !auto(v) && !within(&new, &v.span))
        .map(|v| key(v, &new))
        .collect();
    want.sort();
    got.sort();
    // One that has no fix now may have one afterwards, and then waits for the next round too: it
    // was in more code than a fix moves, say. Without this each of the fixes nested in one
    // another there would be tried, and refused, in each round.
    let mut left = got.into_iter().peekable();
    want.retain(|w| left.next_if(|g| g == w).is_none());
    if left.next().is_some() {
        return Err("other lint violations would change");
    }
    if !want.is_empty() {
        let mut fixable: Vec<_> = vs
            .iter()
            .filter(|v| !crate::lint::depends_on_the_rest(v.rule) && auto(v))
            .map(|v| key(v, &new))
            .collect();
        fixable.sort();
        let mut fixable = fixable.into_iter().peekable();
        // an import is no longer unused once `a.b.C` is written `C`, and `a.b.C` needs its package
        // once the import is gone
        let gone = ["UnusedImport", "UnnecessaryPackageReference"];
        // two `if`s are left of the three that could be a `switch`
        let fewer_ifs = calls.contains(&"IfStatementCouldBeTernary");
        let gone = |r: &str| gone.contains(&r) || (fewer_ifs && r == "CouldBeSwitchStatement");
        for w in want.into_iter().filter(|w| !gone(w.0)) {
            while fixable.next_if(|f| *f < w).is_some() {}
            if fixable.next_if(|f| *f == w).is_none() {
                return Err("other lint violations would change");
            }
        }
    }
    Ok(())
}

/// The names (alias, or the last part, and a static accessor's property names) of the
/// imports inside `range`, each with the package of a class imported under its own name.
fn import_symbols(src: &str, root: Node, range: &Range<usize>) -> Vec<(String, String)> {
    let mut v = Vec::new();
    crate::preorder(root, |n| {
        if n.end_byte() <= range.start || n.start_byte() >= range.end {
            return false;
        }
        if n.kind() != "import_declaration" {
            return true;
        }
        if range.start <= n.start_byte() && n.end_byte() <= range.end {
            let (name, symbol) = crate::lint::import_name(n, src);
            let plain = !crate::lint::import_has(n, "static");
            let package = name
                .strip_suffix(symbol)
                .and_then(|p| p.strip_suffix('.'))
                .filter(|_| plain && n.child_by_field_name("alias").is_none());
            v.push((symbol.to_string(), package.unwrap_or_default().to_string()));
            let properties = crate::lint::import_property_names(n, src).into_iter();
            v.extend(properties.map(|p| (p, String::new())));
        }
        false
    });
    v
}

/// The identifiers of `src` (`"$Name"` included), except imports' names and aliases, and where
/// each is; one of a string is at 0.
fn identifiers<'a>(src: &'a str, root: Node) -> Vec<(usize, &'a str)> {
    let mut v = Vec::new();
    crate::preorder(root, |n| {
        let field = |f| n.parent().and_then(|p| p.child_by_field_name(f)) == Some(n);
        if n.parent().is_some_and(|p| p.kind() == "import_declaration")
            && (field("name") || field("alias"))
        {
            return false;
        }
        match n.kind() {
            "identifier" | "type_identifier" => v.push((n.start_byte(), crate::text(n, src))),
            // `"$Café.v"`: the grammar's `$name` is ASCII only (#192)
            "string_literal" if !crate::text(n, src).starts_with('\'') => {
                let mut names = Vec::new();
                crate::lint::dollar_names(crate::text(n, src), &mut names);
                v.extend(names.into_iter().map(|name| (0, name)));
            }
            "gstring_dollar_interpolation" => {
                v.extend(
                    crate::text(n, src)
                        .trim_start_matches('$')
                        .split('.')
                        .next()
                        .map(|name| (0, name)),
                );
            }
            _ => {}
        }
        true
    });
    v
}

/// Adjacent top-level statements or class members with no `;` between that Groovy 3+ joins
/// into a method declaration (`crate::lint::joins_declaration`).
fn joined(src: &str, root: Node) -> usize {
    let mut count = 0;
    crate::preorder(root, |n| {
        if matches!(n.kind(), "source_file" | "class_body") {
            let mut c = n.walk();
            let stmts: Vec<Node> = n
                .children(&mut c)
                .filter(|n| !n.kind().contains("comment"))
                .collect();
            count += stmts
                .windows(2)
                .filter(|w| crate::lint::joins_declaration(src, w[0], w[1]))
                .count();
        }
        true
    });
    count
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lint::{lint, lint_file};

    fn fixed(src: &str) -> Fix {
        fix(
            Path::new("A.groovy"),
            src,
            None,
            &Context::new(|_| None),
            |v, _| !crate::lint::depends_on_the_rest(v.rule),
        )
    }

    fn text(src: &str) -> String {
        match fixed(src) {
            Fix::Fixed(t, _) => t,
            other => panic!("{src:?}: {other:?}"),
        }
    }

    /// What `--lint --fix` does: lint, fix, and lint the result.
    fn as_main_does(src: &str, cfg: &str) -> (Fix, usize, usize) {
        let cfg = crate::config::Config::parse(cfg).unwrap();
        let projects = crate::lint::Projects::new(None);
        let (path, done) = (Path::new("A.groovy"), crate::lint::work_done);
        let lint = |src: &str| {
            let before = done();
            crate::lint::run(path, path, src, &cfg, &projects).unwrap();
            done() - before
        };
        let (start, once) = (done(), lint(src));
        let cx = projects.gradle_context().for_config(&cfg);
        let fixed = fix(path, src, None, &cx, |v, _| cfg.rule_enabled(v.rule));
        if let Fix::Fixed(out, _) = &fixed {
            lint(out);
        }
        (fixed, once, done() - start)
    }

    #[test]
    fn fixing_does_not_pay_for_patterns_in_each_lint() {
        // a fix that is refused, one that exposes another, and one for each of many rounds
        let src = "FOO;\nbar()\na = 1;;\n".to_string() + &"a = 1\n".repeat(300);
        let long = "x".repeat(300);
        let filter = |what: &str| format!("{{ {what} = 'A,{long}' }}");
        for rules in [
            "IllegalRegex = { regex = '(?s)(a.*?){9}z|a' }".to_string(),
            "IllegalRegex = [{ regex = 'a[^b]*b|a' }, { regex = '[^b]a' }]".into(),
            "VariableName = { regex = '(?s)(?:.?){300}' }\nMethodName = { regex = 'x{200}|.*' }".into(),
            "EmptyCatchBlock = { ignoreRegex = 'x{900}' }\nUnusedVariable = { ignoreVariableNames = '*a*b' }".into(),
            format!("UnusedImport = {}", filter("applyToClassNames")),
            format!("DuplicateStringLiteral = {{ ignoreStrings = '{long}' }}"),
            format!("DuplicateNumberLiteral = {{ ignoreNumbers = '{long}' }}"),
            format!("NoDef = {{ excludeRegex = '{long}' }}\nVariableTypeRequired = {{ ignoreVariableNames = '*a*b' }}"),
            format!("ClosureAsLastMethodParameter = {{ ignoreCallsToMethodNames = '{long}' }}"),
        ] {
            let more = "try { f() } catch (e) { }\ndef xyz = 1\ng({ h })\n";
            for semicolon in [filter("applyToClassNames"), filter("doNotApplyToFileNames")] {
                let cfg = format!("[lint]\n{rules}\nUnnecessarySemicolon = {semicolon}\n");
                let (fixed, once, all) = as_main_does(&(src.clone() + more), &cfg);
                assert!(matches!(fixed, Fix::Fixed(..)), "{cfg}: {fixed:?}");
                // two lints, and the filters of the rules with a fix once more
                assert!(once > 300 && all <= once * 3 + 100, "{rules}: {once} {all}");
                if ["Illegal", "Duplicate", "NoDef"].iter().any(|r| rules.starts_with(r)) {
                    assert!(all <= once * 2 + once / 10, "{rules}: {once} {all}");
                }
            }
        }
    }

    #[test]
    fn a_filter_too_long_to_ask_leaves_the_code_alone() {
        let long = format!("{}A", "x*,".repeat(200_000_000 / 3 / 40));
        for option in ["applyToClassNames", "doNotApplyToClassNames"] {
            let cfg = format!("[lint]\nUnnecessarySemicolon = {{ {option} = '{long}' }}\n");
            let src = format!("class {} {{ int a; }}\n", "x".repeat(250));
            assert_eq!(as_main_does(&src, &cfg).0, Fix::Nothing);
        }
    }

    #[test]
    fn every_fixable_rule_fixes_its_own_example() {
        for r in crate::lint::RULES.iter().filter(|r| r.fixable) {
            let path = crate::lint::example_path(r.name, "MathSpec.groovy");
            let cx = Context::new(|_| None);
            let only = |v: &Violation, _: &str| v.rule == r.name;
            let fixed = match fix(Path::new(path), r.bad, None, &cx, only) {
                Fix::Fixed(t, _) => t,
                other => panic!("{}: {other:?}", r.name),
            };
            let left = lint_file(Path::new(path), &fixed).expect("parses");
            assert!(left.iter().all(|v| v.rule != r.name), "{}: {fixed}", r.name);
        }
    }

    /// The settings that turn a fixable rule around, or have it look at more.
    const TURNED: &[(&str, &str)] = &[
        ("BracesForClass", "sameLine = false"),
        ("BracesForForLoop", "sameLine = false"),
        ("BracesForIfElse", "sameLine = false"),
        ("BracesForIfElse", "validateElse = true"),
        ("BracesForIfElse", "sameLine = false, validateElse = true"),
        (
            "BracesForIfElse",
            "validateElse = true, elseOnSameLineAsClosingBrace = false",
        ),
        (
            "BracesForIfElse",
            "validateElse = true, elseOnSameLineAsOpeningBrace = false",
        ),
        ("BracesForMethod", "sameLine = false"),
        ("BracesForTryCatchFinally", "sameLine = false"),
        (
            "BracesForTryCatchFinally",
            "validateCatch = true, validateFinally = true",
        ),
        (
            "BracesForTryCatchFinally",
            "sameLine = false, validateCatch = true, validateFinally = true",
        ),
        (
            "BracesForTryCatchFinally",
            "validateCatch = true, validateFinally = true, catchOnSameLineAsClosingBrace = false, finallyOnSameLineAsClosingBrace = false",
        ),
        ("ClassEndsWithBlankLine", "blankLineRequired = false"),
        ("ClassEndsWithBlankLine", "ignoreSingleLineClasses = false"),
        ("ClassStartsWithBlankLine", "blankLineRequired = false"),
        (
            "ClassStartsWithBlankLine",
            "ignoreSingleLineClasses = false",
        ),
        ("MisorderedStaticImports", "comesBefore = false"),
        (
            "TrailingComma",
            "ignoreSingleElementList = false, ignoreSingleElementMap = false",
        ),
    ];

    /// Code in which the fixes of several rules meet, besides the rules' own examples.
    const MEETING: &[&str] = &[
        "package a\nimport b.C;\nimport static d.E.f\nimport b.C\n@F class A { public def g() { return f({ C }) } }\n",
        "class A {\n  int f() { a({ b }) }\n  int g() { return a({ b }) }\n  int h() { return a(1, { b }) }\n  def i = { return a({ b }) }\n  int j() { c.a({ b }) }\n}\n",
        "class A\n{\n  public def f()\n  {\n    if (a) return true\n    else return false\n  }\n  boolean g() {\n    if (a == b) return true\n    return false\n  }\n}\n",
        "class A {\n\n  def x = [1,\n    2]\n  def f() {\n\n    for (a in b) if (a) c({ d }) else { return [a: 1,\n      b: 2] };\n\n  }\n\n}\n",
        "class A { A() { }; int f() { try { a() } catch (E e) { throw e } finally { b({ c }) } } }\n",
        "import b.C\nclass A {\n  public def f(File x, List<String> xs) {\n    def String s = new String(\"a\".toString());\n    if (x != null && x.getName()) xs.each() { return new Integer('5') }\n    g(b.C.class, { (int) 1 })\n    return xs[xs.size() - 1]\n  }\n}\n",
        "def f(String a, StringBuilder b, c) {\n  if (!a) { b.append('a').append('b') } else { d() }\n  if (!(c in a)) { c = c ? c : 1 } else { d() }\n  if (!c) c = 2\n  if (null == c) { return 'a' + 'b' } else { return 'c' }\n}\n",
        "def f(File a) {\n  return a.getName() ? a.getName() : new String('b')\n}\n",
        "def f(a, b) {\n  def c = new ArrayList()\n  def Map d = new LinkedHashMap<String, String>()\n  if (!(a.plus(b))) { c.leftShift(new ArrayList<Integer>()) } else { d.putAt('x', a.getAt(0)) }\n  return a.and(b) ? a.and(b) : a.or((int) 1)\n}\n",
        "def f(x) {\n  while (a) xs.each { y -> y.b({ c })\n    if (y != null && y.z) d() else if (e) g() }\n  return x == null ? false : true\n}\n",
    ];

    #[test]
    fn no_two_fixes_undo_each_other() {
        use crate::config::Config;
        use std::collections::BTreeSet;
        let fixable = || crate::lint::RULES.iter().filter(|r| r.fixable);
        let sets: Vec<(&str, &str)> = fixable()
            .map(|r| (r.name, ""))
            .chain(TURNED.iter().copied())
            .collect();
        let config = |of: &[usize]| {
            let lines = of.iter().map(|&i| match sets[i] {
                (rule, "") => format!("{rule} = true\n"),
                (rule, options) => format!("{rule} = {{ {options} }}\n"),
            });
            let rules: String = lines.collect();
            Config::parse(&format!(
                "[lint]\nextends = []\ngradle_compile_replacement = \"implementation\"\n{rules}"
            ))
            .expect("a config")
        };
        // the sets in as few configs as hold each rule once
        let mut groups: Vec<Vec<usize>> = Vec::new();
        for i in 0..sets.len() {
            let free = |g: &&mut Vec<usize>| g.iter().all(|&j| sets[j].0 != sets[i].0);
            match groups.iter_mut().find(free) {
                Some(g) => g.push(i),
                None => groups.push(vec![i]),
            }
        }
        let groups: Vec<_> = groups.into_iter().map(|g| (config(&g), g)).collect();
        let none = || Context::new(|_| None);
        let reported = |path: &Path, text: &str| -> BTreeSet<usize> {
            let mut on = BTreeSet::new();
            for (cfg, g) in &groups {
                let compile = cfg.gradle_compile_replacement.as_deref();
                let vs = lint_opt_in(path, text, compile, &none().for_config(cfg));
                let vs = vs.expect("parses");
                on.extend(
                    g.iter()
                        .copied()
                        .filter(|&i| vs.iter().any(|v| v.rule == sets[i].0)),
                );
            }
            on
        };
        let run = |path: &Path, text: &str, cfg: &Config| {
            let compile = cfg.gradle_compile_replacement.as_deref();
            let wanted = |v: &Violation, _: &str| cfg.rule_enabled(v.rule);
            fix(path, text, compile, &none().for_config(cfg), wanted)
        };
        let examples = crate::lint::RULES.iter().map(|r| {
            let path = crate::lint::example_path(r.name, "MathSpec.groovy");
            (path, r.bad)
        });
        let meeting = MEETING.iter().map(|s| ("A.groovy", *s));
        let (mut wrong, mut pairs) = (Vec::new(), 0);
        for (path, src) in examples.chain(meeting) {
            let path = Path::new(path);
            if crate::parse(src).root_node().has_error() {
                continue;
            }
            // two rules can only meet where one reports the example, and the other that or
            // what the first one's fix makes of it
            let first = reported(path, src);
            let (mut meet, mut alone) = (BTreeSet::new(), BTreeSet::new());
            for &a in &first {
                let mut others = first.clone();
                if let Fix::Refused(why) = run(path, src, &config(&[a])) {
                    alone.insert((a, why));
                }
                if let Fix::Fixed(out, _) = run(path, src, &config(&[a])) {
                    others.extend(reported(path, &out));
                }
                let others = others.into_iter().filter(|&b| sets[a].0 != sets[b].0);
                meet.extend(others.map(|b| (a.min(b), a.max(b))));
            }
            for (a, b) in meet {
                pairs += 1;
                let cfg = config(&[a, b]);
                let why = match run(path, src, &cfg) {
                    Fix::Nothing => continue,
                    // one that is refused without the other rule too
                    Fix::Refused(why) if alone.contains(&(a, why)) || alone.contains(&(b, why)) => {
                        continue;
                    }
                    Fix::Refused(why) => why.to_string(),
                    Fix::Fixed(out, _) => match run(path, &out, &cfg) {
                        Fix::Nothing => continue,
                        Fix::Refused(why) => format!("second run: {why}: {out}"),
                        Fix::Fixed(again, _) => format!("changes again: {out}\n{again}"),
                    },
                };
                wrong.push(format!("{:?} and {:?}: {why}\n{src}", sets[a], sets[b]));
            }
        }
        assert!(pairs > 1_000, "{pairs}");
        assert!(
            wrong.is_empty(),
            "{} of {pairs}:\n{}",
            wrong.len(),
            wrong.join("\n")
        );
    }

    #[test]
    fn a_fix_that_takes_needed_parentheses_away_fails_the_check() {
        let checked = |src: &str, with: &str| {
            let at = src.find('(').unwrap()..src.rfind(')').unwrap() + 1;
            let edits = [Edit {
                range: at,
                with: with.into(),
            }];
            let (out, inserted) = apply(src, &edits);
            let cx = Context::new(|_| None);
            let path = Path::new("A.groovy");
            let auto = |_: &Violation| false;
            let rules = ["UnnecessaryTernaryExpression"];
            check(
                path,
                src,
                &out,
                &edits,
                &inserted,
                &rules,
                &[],
                None,
                &cx,
                &auto,
            )
        };
        let why = "a line would no longer belong to the one before it";
        for next in ["- b", "&& b", "[0]", "** b"] {
            let src = format!("def f(a, b) {{\n  def x = (a\n    {next})\n  g(x)\n}}\n");
            // from the `(` of the parameters on
            let bare = format!("(a, b) {{\n  def x = a\n    {next}\n  g(x)");
            let kept = format!("(a, b) {{\n  def x = (a\n    {next})\n  g(x)");
            assert_eq!(checked(&src, &bare), Err(why), "{next}");
            // a later check may still refuse it
            assert_ne!(checked(&src, &kept), Err(why), "{next}");
        }
    }

    #[test]
    fn fixes_of_two_rules_that_only_pass_apart_are_made_in_turn() {
        // without `return`, what a rewritten condition is in is all new
        let one = "  def f(x) { return x == null ? false : true }\n";
        let cfg = crate::config::Config::parse(
            "[lint]\nextends = []\nUnnecessaryReturnKeyword = true\nUnnecessaryTernaryExpression = true\nUnnecessarySemicolon = true\n",
        )
        .unwrap();
        let cx = Context::new(|_| None).for_config(&cfg);
        let wanted = |v: &Violation, _: &str| cfg.rule_enabled(v.rule);
        let src = format!("class A {{\n{}  int a = 1;\n}}\n", one.repeat(200));
        CHECKS.with(|c| c.set(0));
        let Fix::Fixed(out, done) = fix(Path::new("A.groovy"), &src, None, &cx, wanted) else {
            panic!("fixed");
        };
        let fixed = "  def f(x) { !(x == null) }\n".repeat(200);
        assert_eq!(out, format!("class A {{\n{fixed}  int a = 1\n}}\n"));
        assert_eq!(done.len(), 401);
        let checks = CHECKS.with(|c| c.get());
        assert!(checks < 50, "{checks}");
    }

    #[test]
    fn rules_whose_fixes_all_fail_together_take_few_checks() {
        // each key may get the name, but no two of them: then the `;` would be a new report
        let path = Path::new("A.groovy");
        let rules: Vec<&'static str> = (crate::lint::RULES.iter())
            .filter(|r| r.fixable)
            .filter(|r| !CALL_REWRITES.contains(&r.name) && r.name != ASSIGNMENT_REWRITE)
            // which look at what the edit is
            .filter(|r| {
                ![
                    "ClosureAsLastMethodParameter",
                    "ImplicitReturnStatement",
                    "UnusedVariable",
                ]
                .contains(&r.name)
            })
            .filter(|r| !crate::lint::is_layout(r.name))
            .map(|r| r.name)
            .collect();
        for each in [1, 20] {
            let keys = rules.len() * each;
            let src = format!(
                "x.y = [{}]\na.b = 1;\n",
                (0..keys)
                    .map(|i| format!("k{i:04}: 1"))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            let one = lint_file(path, "a;;\n").unwrap().remove(0);
            let todo = (0..keys).map(|i| {
                let at = 7 + i * 10;
                // those of one rule go together
                let with = if i < rules.len() {
                    "same".into()
                } else {
                    format!("j{i:04}")
                };
                Violation {
                    rule: rules[i % rules.len()],
                    fix: Some(Edit {
                        range: at..at + 5,
                        with,
                    }),
                    span: at..at + 5,
                    ..one.clone()
                }
            });
            let one_at_most = |_: &Violation, out: &str| out.matches("same").count() < 2;
            CHECKS.with(|c| c.set(0));
            let mut dropped = None;
            let cx = Context::new(|_| None);
            let made = round(
                path,
                &src,
                todo.collect(),
                &[],
                None,
                &cx,
                &one_at_most,
                &mut dropped,
            );
            let checks = CHECKS.with(|c| c.get());
            let Ok(Some((out, done))) = made else {
                panic!("{made:?}")
            };
            assert_eq!(
                (done.len(), out.matches("same").count(), dropped),
                (each, 1, None)
            );
            assert!(
                checks <= 2 * rules.len() + 2,
                "{checks} for {}",
                rules.len()
            );
        }
    }

    #[test]
    fn every_fix_together_takes_few_checks() {
        // the examples of all rules in one file, with fixes among them that only pass apart
        let rules = || {
            crate::lint::RULES
                .iter()
                .filter(|r| r.fixable && !r.name.starts_with("Gradle"))
        };
        let mut text = "[lint]\nextends = []\n".to_string();
        for r in rules().filter(|r| r.name != "ImplicitReturnStatement") {
            text += &format!("{} = true\n", r.name);
        }
        let cfg = crate::config::Config::parse(&text).unwrap();
        let cx = Context::new(|_| None).for_config(&cfg);
        let wanted = |v: &Violation, _: &str| cfg.rule_enabled(v.rule);
        // a file has one package
        let one: String = rules()
            .filter(|r| !r.bad.contains("package "))
            .map(|r| format!("{}\n", r.bad))
            .collect();
        let one = one + "def f(x) { return x == null ? false : true }\n";
        for times in [1, 8] {
            CHECKS.with(|c| c.set(0));
            let fixed = fix(Path::new("A.groovy"), &one.repeat(times), None, &cx, wanted);
            let checks = CHECKS.with(|c| c.get());
            assert!(
                matches!(&fixed, Fix::Fixed(_, done) if done.len() > 50 * times),
                "{fixed:?}"
            );
            assert!(checks < 100, "{checks}");
        }
    }

    #[test]
    fn rules_that_ask_for_the_opposite_leave_the_other_fixes() {
        let src = "class A {\n  public int f() { 1 }\n  public int g() { return 2 }\n  int h() { return a({ b }) }\n}\n";
        let run = |src: &str, rules: &str| {
            let text = format!(
                "[lint]\nextends = []\nUnnecessaryPublicModifier = true\nClosureAsLastMethodParameter = true\n{rules}"
            );
            let cfg = crate::config::Config::parse(&text).unwrap();
            let cx = Context::new(|_| None).for_config(&cfg);
            let wanted = |v: &Violation, _: &str| cfg.rule_enabled(v.rule);
            let out = match fix(Path::new("A.groovy"), src, None, &cx, wanted) {
                Fix::Fixed(out, _) => out,
                Fix::Nothing => src.to_string(),
                Fix::Refused(why) => panic!("{why}"),
            };
            let vs = lint_opt_in(Path::new("A.groovy"), &out, None, &cx).unwrap();
            let left: Vec<&str> = vs
                .iter()
                .filter(|v| cfg.rule_enabled(v.rule))
                .map(|v| v.rule)
                .collect();
            (out, left.join(" "))
        };
        let (implicit, unnecessary) = (
            "ImplicitReturnStatement = true\n",
            "UnnecessaryReturnKeyword = true\n",
        );
        let neither =
            "class A {\n  int f() { 1 }\n  int g() { return 2 }\n  int h() { return a { b } }\n}\n";
        let without = "class A {\n  int f() { 1 }\n  int g() { 2 }\n  int h() { a { b } }\n}\n";
        for more in ["", "UnusedSuppression = true\n"] {
            let (out, left) = run(src, &format!("{implicit}{unnecessary}{more}"));
            assert_eq!(out, neither);
            assert_eq!(
                left,
                "ImplicitReturnStatement UnnecessaryReturnKeyword UnnecessaryReturnKeyword"
            );
            assert_eq!(run(&out, &format!("{implicit}{unnecessary}{more}")).0, out);
            // each alone has its fix
            let out = run(src, &format!("{implicit}{more}")).0;
            assert_eq!(out, neither.replace("{ 1 }", "{ return 1 }"));
            let (out, left) = run(src, &format!("{unnecessary}{more}"));
            assert_eq!((&*out, &*left), (without, ""));
            assert_eq!(run(&out, unnecessary).0, out);
            // the grammar reads `a { b }` in another way as a statement, so that `return` stays
            let (out, left) = run(neither, &format!("{unnecessary}{more}"));
            assert_eq!(out, neither.replace("return 2", "2"));
            assert_eq!(left, "UnnecessaryReturnKeyword");
        }
    }

    #[test]
    fn removes_unused_and_duplicate_import_lines_and_semicolons() {
        let src = "import a.Used\nimport a.Unused\nimport a.Used\nimport b.X;\n\nUsed u = new Used();\nprintln u;\n";
        assert_eq!(
            text(src),
            "import a.Used\n\nUsed u = new Used()\nprintln u\n"
        );
        assert_eq!(fixed(&text(src)), Fix::Nothing, "idempotent");
    }

    #[test]
    fn imports_used_anywhere_lint_counts_a_use_stay() {
        for (import, usage) in [
            ("import a.Foo", "println \"$Foo\""),
            ("import a.Foo", "println \"${Foo.X}\""),
            ("import a.Foo", "/** see {@link Foo} */\nclass X {}"),
            ("import a.Foo", "@Foo\nclass X {}"),
            ("import static a.B.go", "go()"),
            ("import a.B as C", "C.go()"),
            ("import a.*", "x()"),
            ("import static a.B.*", "x()"),
        ] {
            let src = format!("{import}\n{usage}\n");
            assert_eq!(fixed(&src), Fix::Nothing, "{src:?}");
        }
        // unused static, aliased and duplicate star imports go
        assert_eq!(text("import static a.B.go\nx()\n"), "x()\n");
        assert_eq!(text("import a.B as C\nB.go()\n"), "B.go()\n");
        assert_eq!(text("import a.*\nimport a.*\nx()\n"), "import a.*\nx()\n");
        // a mention in a string is not a use
        assert_eq!(text("import a.Foo\nprintln 'a Foo'\n"), "println 'a Foo'\n");
        assert_eq!(text("import a.Foo\nprintln 'Foo'\n"), "println 'Foo'\n");
        // #171: used, however spaced around the dots; unused ones still go
        for import in [
            "import java.util.concurrent. TimeUnit",
            "import java.util.concurrent . TimeUnit",
            "import java.util.concurrent.\n    TimeUnit",
            "import java.util.concurrent.\tTimeUnit",
        ] {
            let src = format!("{import}\nTimeUnit t = TimeUnit.SECONDS\n");
            assert_eq!(fixed(&src), Fix::Nothing, "{src:?}");
        }
        let src = "import static java.util.concurrent.TimeUnit. SECONDS\nprintln SECONDS\n";
        assert_eq!(fixed(src), Fix::Nothing);
        assert_eq!(text("import a. Foo\nx()\n"), "x()\n");
        assert_eq!(
            text("import a. Foo\nimport a.Foo\nFoo f\n"),
            "import a. Foo\nFoo f\n"
        );
    }

    #[test]
    fn an_import_whose_name_is_still_used_is_never_removed() {
        // #165: the lint missed `@Gen` on a later import; whatever the lint thinks, removing
        // an import whose name is left as an identifier fails the checks
        let net = |src: &str, line: &str| {
            let at = src.find(line).unwrap();
            let e = Edit {
                range: at..at + line.len() + 1,
                with: String::new(),
            };
            let (out, ins) = apply(src, std::slice::from_ref(&e));
            check(
                Path::new("A.groovy"),
                src,
                &out,
                &[e],
                &ins,
                &["UnusedImport"],
                &[],
                None,
                &Context::new(|_| None),
                &|_| true,
            )
        };
        let gone = Err("a removed import's name is still used");
        for (src, line) in [
            ("import a.Gen\n@Gen\nimport b.T\nT.x()\n", "import a.Gen"),
            (
                "import a.Gen\n@Gen import static b.T.x\nx()\n",
                "import a.Gen",
            ),
            ("import a.B as C\nC.go()\n", "import a.B as C"),
            (
                "import static a.B.go\ndef f(go) {}\n",
                "import static a.B.go",
            ),
            ("import a.Foo\nprintln \"$Foo\"\n", "import a.Foo"),
            ("import a.Foo\ndef x = (Foo) y\n", "import a.Foo"),
            // #171: the name as Groovy reads it, without the spaces around its dots
            ("import a. Foo\nFoo f = null\n", "import a. Foo"),
            ("import a .Foo\nFoo f = null\n", "import a .Foo"),
            ("import a.\n  Foo\nFoo f = null\n", "import a.\n  Foo"),
            ("import a./*c*/Foo\nFoo f = null\n", "import a./*c*/Foo"),
            (
                "import static a.B. SECONDS\nprintln SECONDS\n",
                "import static a.B. SECONDS",
            ),
            // #181: a static accessor import's property, in each form Groovy reads
            (
                "import static a.B.getSCOPES\nprintln SCOPES\n",
                "import static a.B.getSCOPES",
            ),
            (
                "import static a.B.getUrl\nprintln url\n",
                "import static a.B.getUrl",
            ),
            (
                "import static a.B.getUrl\nprintln Url\n",
                "import static a.B.getUrl",
            ),
            (
                "import static a.B.isACTIVE\nprintln ACTIVE\n",
                "import static a.B.isACTIVE",
            ),
            (
                "import static a.B.setURLX\nURLX = 1\n",
                "import static a.B.setURLX",
            ),
            (
                "import static a.B.get_foo\nprintln _foo\n",
                "import static a.B.get_foo",
            ),
            (
                "import static a.B.getFoo as getBar\nprintln bar\n",
                "import static a.B.getFoo as getBar",
            ),
            // #192: the grammar's `$name` is ASCII only, the net reads the whole string
            ("import a.B as Ä\nprintln \"$Ä.X\"\n", "import a.B as Ä"),
            ("import a.Café\nprintln \"$Café.v\"\n", "import a.Café"),
            ("import a.Café\nprintln(/$Café/)\n", "import a.Café"),
            (
                "import static a.B.getRuntime as getRT\nprintln RT\n",
                "import static a.B.getRuntime as getRT",
            ),
        ] {
            assert_eq!(net(src, line), gone, "{src:?}");
        }
        // #192: a Hubitat library `#include`d at the end can use any import
        assert_eq!(
            net(
                "import javax.crypto.Cipher\nmetadata { }\n#include tuya.tuyaProtocols\n",
                "import javax.crypto.Cipher"
            ),
            Err("an #include'd library can use any import of the file")
        );
        // in a string, a comment or another import's name: not a use
        for src in [
            "import a.Foo\nprintln 'Foo' // Foo\n",
            "import a.Foo\nimport b.Foo\nx()\n",
            "import a.Foo\nimport b.Bar as Foo\nx()\n",
        ] {
            assert_eq!(net(src, "import a.Foo"), Ok(()), "{src:?}");
        }
        // a non-static import has no property names
        assert_eq!(net("import a.getFoo\nfoo()\n", "import a.getFoo"), Ok(()));
    }

    #[test]
    fn imports_whose_removal_changes_a_binding_stay() {
        // #192. Unicode names used only through `$name` in each GString kind
        for src in [
            "import a.B as Ä\nprintln \"$Ä.SECONDS\"\n",
            "import a.Café\nprintln \"$Café.v\"\n",
            "import a.Café\nprintln \"\"\"$Café.v\"\"\"\n",
            "import a.Café\nprintln(/$Café.v/)\n",
            "import a.Café\nprintln($/$Café.v/$)\n",
            "import static a.B.SECONDS as Séc\nprintln \"$Séc\"\n",
            "import a.B as 单位\nprintln \"$单位.X\"\n",
            // an aliased static accessor, used under the alias's property name
            "import static java.lang.Runtime.getRuntime as getRT\nprintln RT.availableProcessors()\n",
            "import static a.Holder.isFlag as isF\nprintln F\n",
            // Hubitat: the library appended in place of `#include` uses the imports
            "import javax.crypto.Cipher\nimport a.B\nimport a.B\nmetadata { }\n#include tuya.tuyaProtocols\n",
            "package p\nimport p.A\n#include a.b\n",
            // the last import of a name wins: these would switch A to q.A
            "package p\nimport q.A\nimport p.A\nprintln A.v\n",
            "package p\nimport q.A as A\nimport p.A\nprintln A.v\n",
            "import p.A\nimport q.A\nimport p.A\nprintln A.v\n",
            "import static p.A.v\nimport static q.A.v\nimport static p.A.v\nprintln v\n",
            "import p.A as X\nimport q.A as X\nimport p.A as X\nprintln X.v\n",
        ] {
            assert_eq!(fixed(src), Fix::Nothing, "{src:?}");
        }
        // still fixed: ASCII names unused in strings, a lone copy, `#include` in a string
        assert_eq!(
            text("import a.B as TU\nprintln \"$T.x\"\n"),
            "println \"$T.x\"\n"
        );
        assert_eq!(text("import p.A\nimport p.A\nA.v\n"), "import p.A\nA.v\n");
        assert_eq!(
            text("package p\nimport p.A\nimport q.B\nA.v\nB.v\n"),
            "package p\nimport q.B\nA.v\nB.v\n"
        );
        assert_eq!(
            text("import a.B\nprintln '#include x'\n"),
            "println '#include x'\n"
        );
    }

    #[test]
    fn removes_same_package_imports_but_not_default_ones() {
        // `import a.C` stays: the file declares a C of its own; `java.util.Date` stays: it
        // may be beating an `a.Date` that this file can't show
        let src = "package a\nimport a.B\nimport a.*\nimport a.C\nimport java.util.Date\nclass C { B b; Date d }\n";
        assert_eq!(
            text(src),
            "package a\nimport a.C\nimport java.util.Date\nclass C { B b; Date d }\n"
        );
        assert_eq!(fixed(&text(src)), Fix::Nothing, "idempotent");
    }

    #[test]
    fn suppressed_violations_are_not_fixed() {
        let src = "// groovylint-disable-next-line\nimport a.B\nx = 1; // groovylint-disable-line unnecessary.UnnecessarySemicolon\n";
        assert_eq!(fixed(src), Fix::Nothing);
        let src = "// groovyfmt-ignore UnusedImport\nimport a.B\nx = 1; // groovyfmt-ignore\n@SuppressWarnings('UnnecessarySemicolon')\ndef f() { g(); \n}\nimport c.D\n";
        assert_eq!(
            text(src),
            "// groovyfmt-ignore UnusedImport\nimport a.B\nx = 1; // groovyfmt-ignore\n@SuppressWarnings('UnnecessarySemicolon')\ndef f() { g(); \n}\n"
        );
    }

    #[test]
    fn a_line_removed_takes_its_other_reports_along() {
        // `java.util.List` is unused (fixable) and unnecessary (not fixable): removing the
        // line for the first removes the second too, which is not a change to refuse
        assert_eq!(
            text("import java.util.List\nimport a.B\nB.go();\n"),
            "import a.B\nB.go()\n"
        );
    }

    #[test]
    fn leaves_lines_holding_anything_else() {
        // two imports on a line, a comment after one: reported but not fixable
        let src = "import a.B; import c.D\nimport e.F // why\nx = 1\n";
        let vs = lint(src).unwrap();
        assert!(
            vs.iter()
                .all(|v| v.rule != "UnusedImport" || v.fix.is_none()),
            "{vs:?}"
        );
        // the `;` between the two imports is not at a line end
        assert_eq!(fixed(src), Fix::Nothing);
    }

    #[test]
    fn removes_groovy24_empty_elements() {
        let src = "foo(a,,b)\nl = ['off', , 'heat']\nm = [a: 1,, b: 2]\nfoo(a, /* x */ , b)\nfoo(a,\n  ,\n  b)\nfoo(a,,b,c) { it }\n";
        assert_eq!(
            text(src),
            "foo(a,b)\nl = ['off', 'heat']\nm = [a: 1, b: 2]\nfoo(a, /* x */  b)\nfoo(a,\n  b)\nfoo(a,b,c) { it }\n"
        );
        assert_eq!(fixed(&text(src)), Fix::Nothing, "idempotent");
        // Groovy 2.4 rejects a second empty element, or one with a trailing comma, so that
        // code compiled nowhere and is only reported; a trailing comma alone is fine
        for src in [
            "foo(a,,, b)\n",
            "foo(a,,b,,c)\n",
            "l = [1,,2,]\n",
            "foo(a,,b,)\n",
            "foo(a, b,)\n",
            "l = [a, b,]\n",
        ] {
            assert_eq!(fixed(src), Fix::Nothing, "{src:?}");
        }
        assert!(lint("foo(a,,b,)\n").unwrap()[0].rule == "Groovy24EmptyElement");
    }

    #[test]
    fn single_quotes_a_string_with_nothing_to_interpolate() {
        let src = r#"a = "x"
b = """line
"quoted""""
c = "tab\t\"q\""
d = ""
"#;
        assert_eq!(
            text(src),
            r#"a = 'x'
b = '''line
"quoted"'''
c = 'tab\t\"q\"'
d = ''
"#
        );
        assert_eq!(fixed(&text(src)), Fix::Nothing, "idempotent");
        // a report whose message quotes the strings (ComparisonOfTwoConstants) stays
        assert_eq!(text("x = \"a\" == \"b\"\n"), "x = 'a' == 'b'\n");
        // something to interpolate, a quote, or a `\u` escape (read before the quotes)
        for src in [
            r#"a = "$x""#,
            r#"a = "${x}""#,
            r#"a = "it's""#,
            r#"a = "\$x""#,
            r#"a = "'""#,
            "a = 'x'",
        ] {
            assert_eq!(fixed(src), Fix::Nothing, "{src:?}");
        }
    }

    #[test]
    fn line_endings_and_a_missing_final_newline() {
        assert_eq!(text("import a.B\r\nx = 1;\r\n"), "x = 1\r\n");
        assert_eq!(text("x = 1\nimport a.B"), "x = 1\n");
        assert_eq!(text("x = 1;"), "x = 1");
    }

    #[test]
    fn semicolons_that_are_needed_stay() {
        for src in [
            "a(); b()\n",
            "for (int i = 0; i < 3; i++) { f(i) }\n",
            "for (;;) { f() }\n",
            "while (it.next());\nf()\n",
            "for (;;);\nf()\n",
            // #408
            "for (x in xs);\nf()\n",
            "if (a) for (x in xs); else f()\n",
            "do ;\nwhile (c)\nf()\n",
            "f();\n{ -> g() }.call()\n",
            // Groovy 2.4 and 2.5 fail without it
            "x = y as Map<A, List<B>>;\nf()\n",
            "def x = y as Map<A, List<B>>[]; // why\n\nf()\n",
            "class A {\n  def x = y as Map<A, List<List<B>>>;\n  def z\n}\n",
        ] {
            assert_eq!(fixed(src), Fix::Nothing, "{src:?}");
        }
        // a `(` or `[` line after it starts a statement of its own
        assert_eq!(
            text("b();\n(c).d()\ne();\n[1].f()\n"),
            "b()\n(c).d()\ne()\n[1].f()\n"
        );
        // the last of a block or file, and a single `>`
        assert_eq!(
            text("def f() {\n  y as A<B<C>>;\n}\nx as A<B>;\nz as A<B<C>>;\n"),
            "def f() {\n  y as A<B<C>>\n}\nx as A<B>\nz as A<B<C>>\n"
        );
        // removing one exposes the next
        assert_eq!(text("a();;\n"), "a()\n");
        // #211: Groovy 3+ would read `FOO bar()`, a method declaration
        assert_eq!(fixed("FOO;\nbar()\n"), Fix::Nothing);
        assert_eq!(fixed("FOO;;\nbar()\n"), Fix::Nothing);
        // #308: in a class too, where the constructor would be lost
        assert_eq!(
            fixed("class S {\n  static FOO;\n  S() { a() }\n}\n"),
            Fix::Nothing
        );
        // nor may removing an import line join them
        assert_eq!(
            fixed("FOO\nimport a.B\nbar()\n"),
            Fix::Refused("two statements would join into a method declaration on Groovy 3+")
        );
        assert_eq!(
            text("FOO;\nbar();\nfoo;\nbaz()\n"),
            "FOO;\nbar()\nfoo\nbaz()\n"
        );
    }

    #[test]
    fn unparseable_files_are_never_fixed() {
        assert_eq!(
            fixed("import a.B;\ndef x = {\n"),
            Fix::Refused("parse error")
        );
        // nor does the grammar parse an empty `if` or `else` body
        for src in ["if (c);\nf()\n", "if (c) f(); else;\nf()\n"] {
            assert_eq!(fixed(src), Fix::Refused("parse error"), "{src:?}");
        }
    }

    #[test]
    fn a_run_of_semicolons_goes_in_one_round() {
        let checks = |src: &str| {
            CHECKS.with(|c| c.set(0));
            let Fix::Fixed(t, f) = fixed(src) else {
                panic!("{src:?}")
            };
            (t, f.len(), CHECKS.with(|c| c.get()))
        };
        // each round checks once when nothing fails
        let line = |n| format!("a(){}\nb()\n", ";".repeat(n));
        assert_eq!(checks(&line(200)), (line(0), 200, 1));
        assert_eq!(
            checks("a() ; /* c */ ;;\nb();\n"),
            ("a()  /* c */ \nb()\n".into(), 4, 1)
        );
        // the body of the loop stays
        assert_eq!(
            checks("while (x());;;\nf()\n"),
            ("while (x());\nf()\n".into(), 2, 1)
        );
        assert_eq!(
            checks("for (x in y);;;\nf()\n"),
            ("for (x in y);\nf()\n".into(), 2, 1)
        );
        // our parser reads `return` and the next line as one statement: one of the run has to
        // stay, which takes a round for each halving of it, not for each `;`
        let ret = |n| format!("def f(x) {{\nif (x) return{}\n3\n}}\n", ";".repeat(n));
        let (t, f, n) = checks(&ret(64));
        assert_eq!((t, f), (ret(1), 63));
        assert!(n <= 40, "{n} checks");
        for src in [
            "FOO;;;\nbar()\n",
            "for (;;) { }\n",
            "a();;;\n{ -> x }.call()\n",
        ] {
            assert_eq!(fixed(src), Fix::Nothing, "{src:?}");
        }
        // a report is still for the last of a run only
        let lines = lint("a();;;\n").unwrap();
        assert_eq!(lines.iter().map(|v| v.col).collect::<Vec<_>>(), [6]);
    }

    /// Groovy 3+ takes no label right before the `}` of a `switch`
    #[test]
    fn the_only_semicolon_of_a_last_label_stays() {
        let switch = |last: &str| format!("switch (x) {{\ncase 1:\n    a()\n{last}\n}}\n");
        for last in [
            "default:;",
            "default: ;",
            "case 2: ; // nothing",
            "default:\n    ;",
            "default:\n    // b\n    ;",
            "default: /* c */ ;",
            // the outer one too
            "case 2:\n    switch (y) {\n    default: ;\n    }",
        ] {
            assert_eq!(fixed(&switch(last)), Fix::Nothing, "{last}");
            assert_eq!(lint(&switch(last)).unwrap(), [], "{last}");
        }
        for (last, want) in [
            ("default: ;;", "default: ;"),
            ("default: b();", "default: b()"),
            ("case 2: ;\ndefault: b()", "case 2: \ndefault: b()"),
            ("default: ; b();", "default: ; b()"),
            ("case 2 -> b();", "case 2 -> b()"),
        ] {
            let Fix::Fixed(t, _) = fixed(&switch(last)) else {
                panic!("{last}")
            };
            assert_eq!(t, switch(want), "{last}");
        }
    }

    #[test]
    fn the_rounds_limit_keeps_the_fixes_made() {
        // nested statements take a round for each level
        let src = format!("{}f()\n", "if (x)\n".repeat(MAX_ROUNDS + 6));
        let braces = |src: &str| {
            fix(
                Path::new("A.groovy"),
                src,
                None,
                &Context::new(|_| None),
                |v, _| v.rule == "IfStatementBraces",
            )
        };
        let Fix::Fixed(t, f) = braces(&src) else {
            panic!()
        };
        assert_eq!((t.matches('{').count(), f.len()), (MAX_ROUNDS, MAX_ROUNDS));
        let Fix::Fixed(t, f) = braces(&t) else {
            panic!()
        };
        assert_eq!((t.matches('{').count(), f.len()), (MAX_ROUNDS + 6, 6));
        assert_eq!(braces(&t), Fix::Nothing);
    }

    #[test]
    fn fixes_nested_in_one_another_take_few_checks() {
        // each edit is of code that has all the others in it
        let shapes = [
            ("InvertedIfElse", "if (!x) { a() } else {\n", "b()", "}\n"),
            ("InvertedIfElse", "if (!x) {\n", "b()", "} else { a() }\n"),
            ("ConfusingTernary", "y = !x ? 1 : f(", "2", ")"),
            ("TernaryCouldBeElvis", "x ? x : f(", "2", ")"),
            ("CouldBeElvis", "if (!x) { x = f {\n", "2", "} }\n"),
            (
                "IfStatementCouldBeTernary",
                "f { if (x) { return 'a' } else { return 'b' }\n",
                "2",
                "}\n",
            ),
            (
                "IfStatementCouldBeTernary",
                "if (x) { return [f {\n",
                "2",
                "}] } else { return [] }\n",
            ),
            ("UnnecessaryCast", "f([1, ", "2", "] as List)"),
            ("ExplicitCallToPlusMethod", "x.plus(f(", "2", "))"),
        ];
        for (rule, open, inside, close) in shapes {
            let run = |levels: usize| {
                let (open, close) = (open.repeat(levels), close.repeat(levels));
                let src = format!("def f(x) {{\n{open}{inside}{close}\n}}\n");
                let cx = Context::new(|_| None);
                CHECKS.with(|c| c.set(0));
                let fixed = fix(Path::new("A.groovy"), &src, None, &cx, |v, _| {
                    v.rule == rule
                });
                (fixed, CHECKS.with(|c| c.get()))
            };
            // so deep that the outer ones are longer than what a fix moves
            let (fixed, checks) = run(300);
            assert!(checks <= MAX_ROUNDS, "{open}: {checks}");
            assert!(!matches!(fixed, Fix::Refused(_)), "{open}: {fixed:?}");
            let time = |levels: usize| {
                std::hint::black_box(run(levels));
            };
            crate::scaling::assert_scales_up_to(open, time, 25, 400, 4, 8);
        }
    }

    #[test]
    fn only_wanted_rules_are_fixed() {
        let src = "import a.B;\nx = 1;\n";
        let semis = |v: &Violation, _: &str| v.rule == "UnnecessarySemicolon";
        let Fix::Fixed(t, f) = fix(
            Path::new("A.groovy"),
            src,
            None,
            &Context::new(|_| None),
            semis,
        ) else {
            panic!()
        };
        assert_eq!((t.as_str(), f.len()), ("import a.B\nx = 1\n", 2));
        // the import line goes with its `;` even when UnnecessarySemicolon is off
        let imports = |v: &Violation, _: &str| v.rule == "UnusedImport";
        let Fix::Fixed(t, f) = fix(
            Path::new("A.groovy"),
            src,
            None,
            &Context::new(|_| None),
            imports,
        ) else {
            panic!()
        };
        assert_eq!(t, "x = 1;\n");
        assert_eq!(f.len(), 1);
    }

    #[test]
    #[allow(clippy::single_range_in_vec_init)] // one range deleted is the common case
    fn the_checks_reject_a_change_of_shape() {
        let del = |range| Edit {
            range,
            with: String::new(),
        };
        // without the empty-body `;` (which lint never flags), `a()` would become the body:
        // same tokens, different tree
        assert_eq!(
            check(
                Path::new("A.groovy"),
                "while (x);\na()\n",
                "while (x)\na()\n",
                &[del(9..10)],
                &[9..9],
                &[],
                &[],
                None,
                &Context::new(|_| None),
                &|_| true
            ),
            Err("the parse tree would change shape")
        );
        // a change of tokens
        assert!(
            check(
                Path::new("A.groovy"),
                "x = 1;\n",
                "x = 2\n",
                &[del(5..6)],
                &[5..5],
                &[],
                &[],
                None,
                &Context::new(|_| None),
                &|_| true
            )
            .is_err()
        );
        assert!(
            check(
                Path::new("A.groovy"),
                "x = 1;\n",
                "x = 1\n",
                &[del(5..6)],
                &[5..5],
                &[],
                &[],
                None,
                &Context::new(|_| None),
                &|_| true
            )
            .is_ok()
        );
        assert_eq!(
            check(
                Path::new("A.groovy"),
                "x = 1;\ny = 2\n",
                "x = 1\ny = 2 +\n",
                &[del(5..6)],
                &[5..5],
                &[],
                &[],
                None,
                &Context::new(|_| None),
                &|_| true
            ),
            Err("the fixed file would not parse")
        );
        // #211: same tokens and tree, but Groovy 3+ reads one method declaration
        assert_eq!(
            check(
                Path::new("A.groovy"),
                "FOO;\nbar()\n",
                "FOO\nbar()\n",
                &[del(3..4)],
                &[3..3],
                &[],
                &[],
                None,
                &Context::new(|_| None),
                &|_| true
            ),
            Err("two statements would join into a method declaration on Groovy 3+")
        );
        assert_eq!(
            check(
                Path::new("A.groovy"),
                "class S {\n  static FOO;\n  S() { }\n}\n",
                "class S {\n  static FOO\n  S() { }\n}\n",
                &[del(22..23)],
                &[22..22],
                &[],
                &[],
                None,
                &Context::new(|_| None),
                &|_| true
            ),
            Err("two statements would join into a method declaration on Groovy 3+")
        );
        // a join already in the input is not the fix's doing
        assert!(
            check(
                Path::new("A.groovy"),
                "FOO\nbar()\nx = 1;\n",
                "FOO\nbar()\nx = 1\n",
                &[del(15..16)],
                &[15..15],
                &[],
                &[],
                None,
                &Context::new(|_| None),
                &|_| true
            )
            .is_ok()
        );
    }

    #[test]
    fn the_checks_reject_a_dependency_that_parses_as_another_call() {
        // what dropping the parentheses would do to these: index a property, call a method on
        // the result, read a property of a list
        for (arg, plain) in [
            ("[0, 1].first()", " [0, 1].first()"),
            ("('x').toUpperCase()", " ('x').toUpperCase()"),
            ("['a:b:1'].size", " ['a:b:1'].size"),
        ] {
            let src = format!("dependencies {{\n    implementation({arg})\n}}\n");
            let out = format!("dependencies {{\n    implementation{plain}\n}}\n");
            let range = 19..src.len() - 3;
            let edit = Edit {
                range: range.clone(),
                with: out[19..out.len() - 3].to_string(),
            };
            let ins = 19..out.len() - 3;
            let run = |calls: &[&str]| {
                check(
                    Path::new("build.gradle"),
                    &src,
                    &out,
                    std::slice::from_ref(&edit),
                    std::slice::from_ref(&ins),
                    calls,
                    &[],
                    None,
                    &Context::new(|_| None),
                    &|_| true,
                )
            };
            assert_eq!(
                run(&["GradleDependencyParentheses"]),
                Err("a rewritten dependency would parse as a different call"),
                "{arg}"
            );
        }
        // the same call, and map notation become a string, pass
        for (src, out) in [
            (
                "dependencies {\n    api(project(':x'))\n}\n",
                "dependencies {\n    api project(':x')\n}\n",
            ),
            (
                "dependencies {\n    api group: 'a', name: 'b'\n}\n",
                "dependencies {\n    api 'a:b'\n}\n",
            ),
        ] {
            let edit = Edit {
                range: 19..src.len() - 3,
                with: out[19..out.len() - 3].to_string(),
            };
            let ins = 19..out.len() - 3;
            assert_eq!(
                check(
                    Path::new("build.gradle"),
                    src,
                    out,
                    &[edit],
                    &[ins],
                    &["GradleDependencyTuple"],
                    &[],
                    None,
                    &Context::new(|_| None),
                    &|_| true
                ),
                Ok(()),
                "{src}"
            );
        }
    }

    #[test]
    fn the_checks_reject_a_space_assignment_that_is_not_the_same_assignment() {
        // `with` for the first line of `src`, from `from` on
        let run = |src: &str, from: &str, with: &str| {
            let range = src.find(from).unwrap()..src.find('\n').unwrap();
            let out = format!("{}{with}{}", &src[..range.start], &src[range.end..]);
            let ins = range.start..range.start + with.len();
            let edit = Edit {
                range,
                with: with.to_string(),
            };
            check(
                Path::new("build.gradle"),
                src,
                &out,
                &[edit],
                &[ins],
                &["GradleSpaceAssignment"],
                &[],
                None,
                &Context::new(|_| None),
                &|_| true,
            )
        };
        let bad = Err("a space assignment would not become the same assignment");
        // another property, another value, still a call, chained to the next part
        assert_eq!(run("version 'a'\n", "v", "group = 'a'"), bad);
        assert_eq!(run("version 'a'\n", "v", "version = 'b'"), bad);
        assert_eq!(run("version 'a'\n", "v", "version('a')"), bad);
        assert_eq!(
            run("group 'a' version 'b'\n", "g", "group = 'a' version = 'b'"),
            bad
        );
        assert_eq!(run("group 'a' version 'b'\n", "v", "version = 'b'"), bad);
        assert_eq!(run("version 'a'\n", "v", "version = 'a'"), Ok(()));
    }

    #[test]
    fn a_fix_failing_the_checks_is_dropped_and_the_others_made() {
        let path = Path::new("build.gradle");
        let src = "apply plugin: 'java'\ndependencies {\n    implementation([0, 1].first())\n    testCompile 'a:b:1'\n}\n";
        let mut todo: Vec<Violation> = lint_file(path, src)
            .unwrap()
            .into_iter()
            .filter(|v| v.fix.is_some())
            .collect();
        assert_eq!(todo.len(), 1, "{todo:?}");
        // a parentheses fix the rule no longer offers for this argument
        let at = src.find("implementation(").unwrap();
        let end = src.find(")\n").unwrap() + 1;
        todo.push(Violation {
            rule: "GradleDependencyParentheses",
            fix: Some(Edit {
                range: at..end,
                with: "implementation [0, 1].first()".into(),
            }),
            span: at..end,
            ..lint_file(path, src).unwrap().remove(0)
        });
        let mut dropped = None;
        let all = |_: &Violation, _: &str| true;
        let Ok(Some((out, done))) = round(
            path,
            src,
            todo,
            &[],
            None,
            &Context::new(|_| None),
            &all,
            &mut dropped,
        ) else {
            panic!()
        };
        assert_eq!(out, src.replace("testCompile", "testImplementation"));
        assert_eq!(done.len(), 1);
        assert_eq!(
            dropped,
            Some("a rewritten dependency would parse as a different call")
        );
    }

    #[test]
    fn failing_fixes_among_many_are_found_in_few_checks() {
        // 400 `;`s to remove, and two edits that break the parse, which fail alone: checking
        // each edit alone took 402 checks of the whole file (#160)
        let path = Path::new("A.groovy");
        let src: String = (0..400).map(|i| format!("x{i}.y = {i};\n")).collect();
        let mut todo: Vec<Violation> = lint_file(path, &src)
            .unwrap()
            .into_iter()
            .filter(|v| v.fix.is_some())
            .collect();
        assert_eq!(todo.len(), 400);
        for line in [123, 321] {
            let at = src.find(&format!("x{line}.y = ")).unwrap() + format!("x{line}.y = ").len();
            let range = at..at + 3;
            todo.push(Violation {
                fix: Some(Edit {
                    range: range.clone(),
                    with: "(".into(),
                }),
                span: range,
                ..lint_file(path, &src).unwrap().remove(0)
            });
        }
        let mut dropped = None;
        let all = |_: &Violation, _: &str| true;
        CHECKS.with(|c| c.set(0));
        let Ok(Some((out, done))) = round(
            path,
            &src,
            todo,
            &[],
            None,
            &Context::new(|_| None),
            &all,
            &mut dropped,
        ) else {
            panic!()
        };
        let checks = CHECKS.with(|c| c.get());
        assert_eq!(out, src.replace(';', ""));
        assert_eq!(done.len(), 400);
        assert_eq!(dropped, Some("the fixed file would not parse"));
        // the whole set, two halves per level down to each bad edit, then the rest: 36
        assert!(checks <= 50, "{checks} checks");
    }

    #[test]
    fn the_last_if_of_a_possible_switch() {
        let src = "def f(k) {\n  if (k == 1) { return 2 }\n  if (k == 3) { return 4 }\n  if (k == 5) { return 6 }\n  return 7\n}\n";
        let cfg = "[lint]\nextends = []\nIfStatementCouldBeTernary = true\nCouldBeSwitchStatement = true\n";
        let cfg = crate::config::Config::parse(cfg).unwrap();
        let cx = Context::new(|_| None).for_config(&cfg);
        let wanted = |v: &Violation, _: &str| v.rule == "IfStatementCouldBeTernary";
        let Fix::Fixed(out, _) = fix(Path::new("A.groovy"), src, None, &cx, wanted) else {
            panic!("not fixed")
        };
        assert!(out.ends_with("  return k == 5 ? 6 : 7\n}\n"), "{out}");
    }

    #[test]
    fn an_import_beside_the_full_name() {
        let src = "import a.b.C\nclass D extends a.b.C { a.b.C e = new a.b.C() }\n";
        let cfg = "[lint]\nextends = []\nUnnecessaryPackageReference = true\nUnusedImport = true\n";
        let cfg = crate::config::Config::parse(cfg).unwrap();
        let cx = Context::new(|_| None).for_config(&cfg);
        let run = |rules: &[&str]| {
            let wanted = |v: &Violation, _: &str| rules.contains(&v.rule);
            match fix(Path::new("A.groovy"), src, None, &cx, wanted) {
                Fix::Fixed(t, _) => t,
                Fix::Nothing => panic!("nothing: {rules:?}"),
                Fix::Refused(why) => panic!("{why}: {rules:?}"),
            }
        };
        let without = "class D extends a.b.C { a.b.C e = new a.b.C() }\n";
        let short = "import a.b.C\nclass D extends C { C e = new C() }\n";
        assert_eq!(run(&["UnusedImport"]), without);
        assert_eq!(run(&["UnnecessaryPackageReference"]), short);
        // never the short name without the import
        let both = run(&["UnusedImport", "UnnecessaryPackageReference"]);
        assert!(both == without || both == short, "{both}");
    }

    #[test]
    fn fixes_failing_only_together_refuse_the_file() {
        // a double-quoted mention counts as a use of the import, a single-quoted one doesn't
        let gstrings = |v: &Violation, _: &str| v.rule == "UnnecessaryGString";
        let run = |src: &str| {
            fix(
                Path::new("A.groovy"),
                src,
                None,
                &Context::new(|_| None),
                gstrings,
            )
        };
        // alone, the last mention's fix fails and is dropped, and the other is made
        let Fix::Fixed(t, f) = run("import a.Foo\nx = \"Foo\"\ny = \"z\"\n") else {
            panic!()
        };
        assert_eq!(
            (t.as_str(), f.len()),
            ("import a.Foo\nx = \"Foo\"\ny = 'z'\n", 1)
        );
        // with two, each passes alone but not both: nothing is written
        assert_eq!(
            run("import a.Foo\nx = \"Foo\"\nw = \"Foo\"\ny = \"z\"\n"),
            Fix::Refused("other lint violations would change")
        );
    }
}
