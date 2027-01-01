//! The rules on plain Groovy that need no module of their own: imports, empty blocks,
//! conditions, duplicate keys and cases, GStrings and semicolons, and the helpers on
//! imports and GStrings other modules and `--fix` share.

use super::ast::{Lazy, only_named};
use super::options::{Opt, Options, Preset, RuleOptions};
use super::{COMMENT, Edit, Kind, Rule, Violation, at, own_lines, quoted, unused};
use crate::text;
use std::collections::{HashMap, HashSet};
use tree_sitter::Node;

pub(super) const RULES: &[Rule] = &[
    Rule {
        name: "UnusedImport",
        default: true,
        description: "import whose name (or alias) never appears in code or as a word in a comment",
        why: "An import nothing uses is noise: it suggests a dependency the file doesn't have, and it can hide a rename or a deleted class that would otherwise show up.",
        bad: "import java.util.concurrent.TimeUnit\nimport groovy.json.JsonSlurper\n\ndef data = new JsonSlurper().parseText(text)",
        good: "import groovy.json.JsonSlurper\n\ndef data = new JsonSlurper().parseText(text)",
        fixable: true,
    },
    Rule {
        name: "DuplicateImport",
        default: true,
        description: "the same import twice",
        why: "The second copy does nothing and usually comes from a merge; it makes the import list harder to read.",
        bad: "import groovy.json.JsonSlurper\nimport groovy.json.JsonSlurper",
        good: "import groovy.json.JsonSlurper",
        fixable: true,
    },
    Rule {
        name: "UnnecessarySemicolon",
        default: true,
        description: "`;` at the end of a line",
        why: "Groovy ends a statement at the line break, so a `;` there is Java habit and clutter.",
        bad: "def name = 'x';\nprintln name;",
        good: "def name = 'x'\nprintln name",
        fixable: true,
    },
    Rule {
        name: "EmptyCatchBlock",
        default: true,
        description: "empty catch, unless the parameter is named `_`, `expected` or `ignore...`, as in `ignored2`",
        why: "Swallowing an exception hides failures. Handle or log it, or name the parameter `ignored` to say the silence is deliberate.",
        bad: "try {\n    sh 'make'\n} catch (Exception e) {\n}",
        good: "try {\n    sh 'make'\n} catch (Exception ignored) {\n    // the build step is optional\n}",
        fixable: false,
    },
    Rule {
        name: "EmptyIfStatement",
        default: true,
        description: "if statement with an empty block",
        why: "An `if` that does nothing is dead code or an unfinished edit.",
        bad: "if (isRelease) {\n}",
        good: "if (isRelease) {\n    publish()\n}",
        fixable: false,
    },
    Rule {
        name: "EmptyElseBlock",
        default: true,
        description: "else with an empty block",
        why: "An empty `else` adds nothing and usually marks an unfinished edit.",
        bad: "if (ok) {\n    deploy()\n} else {\n}",
        good: "if (ok) {\n    deploy()\n}",
        fixable: false,
    },
    Rule {
        name: "EmptyTryBlock",
        default: true,
        description: "try with an empty block",
        why: "A `try` with nothing in it guards nothing; its `catch` and `finally` are dead or misplaced.",
        bad: "try {\n} finally {\n    cleanup()\n}",
        good: "cleanup()",
        fixable: false,
    },
    Rule {
        name: "EmptyFinallyBlock",
        default: true,
        description: "finally with an empty block",
        why: "An empty `finally` does nothing and usually marks forgotten cleanup.",
        bad: "try {\n    run()\n} finally {\n}",
        good: "try {\n    run()\n} finally {\n    cleanup()\n}",
        fixable: false,
    },
    Rule {
        name: "EmptyWhileStatement",
        default: true,
        description: "while loop with an empty block",
        why: "A `while` loop with an empty block spins doing nothing, or is an unfinished edit.",
        bad: "while (running) {\n}",
        good: "while (running) {\n    poll()\n}",
        fixable: false,
    },
    Rule {
        name: "EmptyForStatement",
        default: true,
        description: "for loop with an empty block",
        why: "A `for` loop with an empty block does nothing. Not flagged: a for-in loop over \
              anything but a literal, which may be draining an iterator, and a `for (;;)` loop \
              whose condition calls or assigns, or whose update calls or reads a field \
              (`n = n.next`), as for `while`.",
        bad: "for (i in 0..<n) {\n}",
        good: "for (f in files) {\n    check(f)\n}",
        fixable: false,
    },
    Rule {
        name: "DuplicateMapKey",
        default: true,
        description: "a map literal with the same constant key twice; the later entry wins",
        why: "A map literal keeps only the last value for a key, so the earlier entry is silently lost. `a:`, `'a':` and `\"a\":` are the same key.",
        bad: "def env = [STAGE: 'dev', REGION: 'eu', STAGE: 'prod']",
        good: "def env = [STAGE: 'prod', REGION: 'eu']",
        fixable: false,
    },
    Rule {
        name: "DuplicateCaseStatement",
        default: true,
        description: "a switch with two case labels for the same constant",
        why: "The second `case` for the same value can never run.",
        bad: "switch (env) {\n    case 'prod': deploy(); break\n    case 'prod': notify(); break\n}",
        good: "switch (env) {\n    case 'prod': deploy(); notify(); break\n}",
        fixable: false,
    },
    Rule {
        name: "AssignmentInConditional",
        default: true,
        description: "`=` where `==` was probably meant, in an if condition (`while (x = next())` is a common idiom, so loops are exempt, and so are an assignment in extra parentheses and one of a match, `if (m = s =~ re)`)",
        why: "`if (x = 1)` assigns, and the condition is the assigned value; `==` was almost always meant. Wrap it in extra parentheses if the assignment is deliberate.",
        bad: "if (status = 'FAILED') {\n    alert()\n}",
        good: "if (status == 'FAILED') {\n    alert()\n}",
        fixable: false,
    },
    Rule {
        name: "ComparisonWithSelf",
        default: false,
        description: "a variable compared with itself (off by default: Spock equality checks do this on purpose; GORM `where { title == title }` is exempt)",
        why: "Comparing a variable with itself always gives the same answer, so the check is a typo for another variable.",
        bad: "if (expected == expected) {\n    pass()\n}",
        good: "if (actual == expected) {\n    pass()\n}",
        fixable: false,
    },
    Rule {
        name: "ConstantIfExpression",
        default: true,
        description: "an if condition that is a literal, so one branch never runs",
        why: "A literal condition means one branch never runs: a debugging leftover or dead code.",
        bad: "if (true) {\n    deploy()\n}",
        good: "deploy()",
        fixable: false,
    },
    Rule {
        name: "UnnecessaryGString",
        default: false,
        description: "double-quoted string with nothing to interpolate (off by default: noisy where double quotes are the house style)",
        why: "A double-quoted string without `$` reads as if something were interpolated; a single-quoted String says it isn't.",
        bad: "def stage = \"build\"",
        good: "def stage = 'build'",
        fixable: true,
    },
];

pub(super) const OPTIONS: &[RuleOptions] = &[RuleOptions {
    rule: "EmptyCatchBlock",
    options: &[Opt {
        name: "ignoreRegex",
        default: Preset::Regex("_|expected|ignored?\\w*"),
        about: "leave out a catch whose parameter's whole name matches",
    }],
}];

/// The kinds `node` has something to do for, the ones `kept_semicolons` reads included, and
/// `class_declaration`, for the Spock rules.
pub(super) fn looks_at(kind: &str) -> bool {
    matches!(
        kind,
        ";" | "binary_expression"
            | "catch_clause"
            | "class_body"
            | "class_declaration"
            | "do_while_statement"
            | "finally_clause"
            | "for_in_statement"
            | "for_statement"
            | "if_statement"
            | "map_literal"
            | "source_file"
            | "string_literal"
            | "switch_block"
            | "try_statement"
            | "while_statement"
    ) || kind.contains("enum")
}

/// This module's rules on node `n`, whose kind is `kind`, in `lint_with`'s preorder walk:
/// `rest` is the nodes after it.
/// `kept` is the `;`s found so far that must stay (`kept_semicolons`).
#[allow(clippy::too_many_arguments)] // the walk's state
pub(super) fn node(
    src: &str,
    tree: &Lazy,
    kind: &str,
    n: Node,
    rest: &[Node],
    kept: &mut HashSet<usize>,
    options: &Options,
    v: &mut Vec<Violation>,
) {
    kept_semicolons(src, kind, n, kept);
    match kind {
        "string_literal" => unnecessary_gstring(src, n, v),
        ";" if !kept.contains(&n.start_byte()) => unnecessary_semicolon(src, n, rest, kept, v),
        "catch_clause" => empty_catch(src, n, options, v),
        "if_statement" => if_statement(n, v),
        "while_statement" if !condition_works(n) => {
            empty_body(
                n,
                "body",
                "EmptyWhileStatement",
                "The while statement is empty",
                v,
            );
        }
        // a classic `for` whose condition does work, or whose update walks something
        // (`for (; it.hasNext(); it.next())`, `n = n.next`), as for `while`; a for-in loop over anything
        // but a literal may be draining an iterator (`for (d in data) {}`)
        "for_statement" if !condition_works(n) && !update_works(n) => empty_body(
            n,
            "body",
            "EmptyForStatement",
            "The for statement is empty",
            v,
        ),
        "for_in_statement" if iterates_literal(n) => empty_body(
            n,
            "body",
            "EmptyForStatement",
            "The for statement is empty",
            v,
        ),
        "try_statement" => empty_body(n, "body", "EmptyTryBlock", "The try block is empty", v),
        "finally_clause" => empty_body(
            n,
            "body",
            "EmptyFinallyBlock",
            "The finally block is empty",
            v,
        ),
        "map_literal" => duplicate_map_key(src, n, v),
        "switch_block" => duplicate_case(src, n, v),
        "binary_expression" => comparison_with_self(src, tree, n, v),
        _ => {}
    }
}

/// A `qualified_name` as Groovy reads it, from its identifiers: without the spaces, line
/// breaks and comments the source may have around its dots (`a.b. C` is `a.b.C`, #171).
pub(crate) fn dotted(n: Node, src: &str) -> String {
    let mut c = n.walk();
    let parts: Vec<&str> = n
        .named_children(&mut c)
        .filter(|p| p.kind() == "identifier")
        .map(|p| text(p, src))
        .collect();
    parts.join(".")
}

/// An import's name as Groovy reads it (see `dotted`), its alias, or else its last part: the
/// simple name it brings into the file.
pub(crate) fn import_name<'a>(d: Node, src: &'a str) -> (String, &'a str) {
    let name = d.child_by_field_name("name");
    let symbol = d.child_by_field_name("alias").map_or_else(
        || {
            name.and_then(|n| {
                let mut c = n.walk();
                n.named_children(&mut c)
                    .filter(|p| p.kind() == "identifier")
                    .last()
            })
            .map_or("", |p| text(p, src))
        },
        |a| text(a, src),
    );
    (name.map_or_else(String::new, |n| dotted(n, src)), symbol)
}

/// Whether the word at `at` ends a full name that starts with `package`, as `C` does in `a.b.C`.
pub(crate) fn ends_full_name(src: &str, at: usize, package: &str) -> bool {
    let before = src[..at].strip_suffix('.');
    before
        .and_then(|b| b.strip_suffix(package))
        .is_some_and(|b| !b.ends_with(|c| java_part(c) || matches!(c, '.' | '$' | '@')))
}

/// The property names a static import of an accessor (`getFoo`, by its alias if it has
/// one) is also used under: `foo` and `Foo` (#181).
pub(crate) fn import_property_names(d: Node, src: &str) -> Vec<String> {
    if import_has(d, "static") {
        unused::property_names(import_name(d, src).1)
    } else {
        Vec::new()
    }
}

/// Whether import `d` has the keyword or token `t` (`static`, `.*`).
pub(crate) fn import_has(d: Node, t: &str) -> bool {
    let mut c = d.walk();
    d.children(&mut c).any(|k| !k.is_named() && k.kind() == t)
}

/// Which of some names a file uses. Every word of the file is asked about, so most are turned
/// away by their first byte and length before the map hashes them.
struct Used {
    names: HashMap<String, bool>,
    /// The package of each class that one import brings in under its own name
    packages: HashMap<String, String>,
    /// By first byte, a bit for each length a name has
    lengths: [u64; 256],
}

impl Used {
    fn of(names: impl Iterator<Item = String>) -> Used {
        let mut used = Used {
            names: HashMap::new(),
            packages: HashMap::new(),
            lengths: [0; 256],
        };
        for name in names {
            if let Some(&b) = name.as_bytes().first() {
                used.lengths[usize::from(b)] |= 1 << (name.len() % 64);
                used.names.insert(name, false);
            }
        }
        used
    }

    /// Whether `word` can be one of the names.
    fn may_be(&self, word: &str) -> bool {
        let first = word.as_bytes().first();
        first.is_some_and(|b| self.lengths[usize::from(*b)] & (1 << (word.len() % 64)) != 0)
    }

    fn see(&mut self, word: &str) {
        if self.may_be(word)
            && let Some(seen) = self.names.get_mut(word)
        {
            *seen = true;
        }
    }

    /// The word at `n`, unless it ends the full name of the class imported under it: `a.b.C`
    /// means that class with or without `import a.b.C`.
    fn see_leaf(&mut self, src: &str, n: Node) {
        let word = text(n, src);
        if !self.may_be(word) {
            return;
        }
        if let Some(seen) = self.names.get_mut(word).filter(|seen| !**seen) {
            let package = self.packages.get(word);
            *seen = !package.is_some_and(|p| ends_full_name(src, n.start_byte(), p));
        }
    }

    fn contains(&self, name: &str) -> bool {
        self.names.get(name) == Some(&true)
    }
}

impl<'a> Extend<&'a str> for Used {
    fn extend<I: IntoIterator<Item = &'a str>>(&mut self, words: I) {
        words.into_iter().for_each(|w| self.see(w));
    }
}

/// Where a `$` of `t`, a piece of a double-quoted string, starts nothing: Groovy wants a name or
/// `{` after it.
fn lone_dollar(t: &str) -> Option<usize> {
    let b = t.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 1,
            // a letter of any alphabet starts a name, and Groovy 2.4 reads `\u0061` as one
            b'$' if !matches!(
                b.get(i + 1),
                Some(b'a'..=b'z' | b'A'..=b'Z' | b'_' | b'{' | 128..)
            ) && !t[i + 1..].starts_with("\\u") =>
            {
                return Some(i);
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// UnescapedDollar, once for each string. `nodes` and `about` as for `imports`.
pub(super) fn unescaped_dollars(src: &str, nodes: &[Node], about: &[Kind], v: &mut Vec<Violation>) {
    let one = |after: &str| match after.as_bytes().first() {
        Some(b'a'..=b'z' | b'A'..=b'Z' | b'_' | b'{' | 128..) => false,
        Some(b'\\') => !after.starts_with("\\u"),
        _ => true,
    };
    if !src.split('$').skip(1).any(one) {
        return;
    }
    let strings = nodes
        .iter()
        .zip(about)
        .filter(|(_, k)| k.0 == "string_literal");
    for (&n, _) in strings {
        let t = text(n, src);
        if !t.starts_with('"') || !t.contains('$') {
            continue;
        }
        let quotes = if t.len() >= 6 && t.starts_with("\"\"\"") {
            3
        } else {
            1
        };
        let mut from = n.start_byte() + quotes;
        let mut c = n.walk();
        // the pieces between the interpolations
        let mut pieces = Vec::new();
        for part in n.named_children(&mut c) {
            if part.kind().ends_with("_interpolation") {
                pieces.push(from..part.start_byte());
                from = part.end_byte();
            }
        }
        pieces.push(from..(n.end_byte() - quotes).max(from));
        // the grammar leaves some interpolations as text (`"""` holding `"${'$'}"`), and what
        // comes after can be code
        if pieces.iter().any(|p| src[p.clone()].contains("${")) {
            continue;
        }
        let mut found = pieces.into_iter();
        let found = found.find_map(|p| Some(p.start + lone_dollar(&src[p])?));
        let Some(start) = found else { continue };
        let before = &src[n.start_byte()..start];
        let line = n.start_position().row + 1 + before.matches('\n').count();
        let col = match before.rfind('\n') {
            Some(i) => before.len() - i,
            None => n.start_position().column + before.len() + 1,
        };
        v.push(Violation {
            line,
            col,
            end_line: line,
            end_col: col + 1,
            span: start..start + 1,
            ..at(
                n,
                "UnescapedDollar",
                "Groovy wants a name or { after $ in a double-quoted string; write \\$ for the character".into(),
            )
        });
    }
}

/// UnusedImport + DuplicateImport. `nodes`: the file's in preorder, and `about` each one's kind.
pub(super) fn imports(src: &str, nodes: &[Node], about: &[Kind], v: &mut Vec<Violation>) {
    let each = || nodes.iter().copied().zip(about.iter().copied());
    let decls: Vec<Node> = each()
        .filter(|(_, (kind, _))| *kind == "import_declaration")
        .map(|(n, _)| n)
        .collect();
    let Some(root) = nodes.first().copied().filter(|_| !decls.is_empty()) else {
        return;
    };
    let mut used = Used::of(decls.iter().flat_map(|d| {
        let mut names = import_property_names(*d, src);
        names.push(import_name(*d, src).1.to_string());
        names
    }));
    let several = rebound(src, &decls);
    for d in &decls {
        let (name, symbol) = import_name(*d, src);
        let plain = !import_has(*d, "static") && !import_has(*d, ".*");
        if let Some((package, class)) = name.rsplit_once('.')
            && plain
            && class == symbol
            && !several.contains(symbol)
        {
            used.packages.insert(class.into(), package.into());
        }
    }
    // where the last node ends whose children aren't looked at
    let mut past = 0;
    for (n, (kind, bits)) in each() {
        if n.start_byte() < past {
            continue;
        }
        // An import's own name and alias aren't uses, but its annotations are:
        // `@Library('x') import y` uses the `Library` import (#165)
        if kind == "import_declaration" {
            past = n.end_byte();
            let mut c = n.walk();
            for a in n.named_children(&mut c) {
                if a.kind().contains("annotation") {
                    crate::preorder(a, |m| {
                        if m.kind().contains("comment") {
                            used.extend(words(text(m, src)));
                            false
                        } else {
                            if m.child_count() == 0 {
                                used.see(text(m, src));
                            }
                            true
                        }
                    });
                }
            }
        } else if bits & COMMENT != 0 {
            // a whole word in a comment ({@link Foo}) counts as a use, as in CodeNarc
            past = n.end_byte();
            used.extend(words(text(n, src)));
        } else if kind == "gstring_dollar_interpolation" {
            // `"$Name.CONST"` is one leaf whose text keeps the `$` and the dots
            past = n.end_byte();
            used.extend(text(n, src).trim_start_matches('$').split('.'));
        } else {
            // The grammar leaves some interpolations as plain text: `"""` holding
            // `"${Name.x}"`, and `$Café.v` or `$Ä`, as its `$name` is ASCII only (#192). Count
            // the names after each unescaped `$` of the whole string.
            if kind == "string_literal" && !text(n, src).starts_with('\'') {
                dollar_names(text(n, src), &mut used);
            }
            if n.child_count() == 0 {
                used.see_leaf(src, n);
            }
        }
    }
    // Hubitat appends an `#include`d library to the file, and the library uses the file's
    // imports, so in such a file none can be removed (#192)
    let include = hubitat_include(src, root);
    let rebound = several;
    let mut seen = HashSet::new();
    for d in decls.iter().copied() {
        let (name, symbol) = import_name(d, src);
        let alias = d.child_by_field_name("alias").map(|a| text(a, src));
        let star = import_has(d, ".*");
        // as Groovy reads it, so `import a.b. C` and `import a.b.C` are the same (#171); the
        // annotations as written
        let kw = d.children(&mut d.walk()).find(|k| k.kind() == "import");
        let annotations = kw.map_or("", |k| &src[d.start_byte()..k.start_byte()]);
        let plain = format!(
            "import {}{name}{}{}",
            if import_has(d, "static") {
                "static "
            } else {
                ""
            },
            if star { ".*" } else { "" },
            alias.map_or_else(String::new, |a| format!(" as {a}")),
        );
        let full = annotations
            .split_whitespace()
            .map(|w| format!("{w} "))
            .collect::<String>()
            + &plain;
        // `@Library('lib') import x` and `@Grab(...) import y` are there for the annotation:
        // never unused, and never removed
        let annotated = text(d, src).starts_with('@');
        let fix = own_lines(src, d).filter(|_| !annotated && !include);
        // an import with an annotation makes a later one without it a duplicate, but not the
        // other way round, nor one with another annotation
        let again = !seen.insert(full.clone());
        seen.insert(plain);
        if again {
            // The last import of a simple name wins, so with another import of the name
            // between the copies, `import p.A` / `import q.A` / `import p.A`, removing the
            // later copy switches the class (#192): leave them all
            let rebinds = !star && rebound.contains(symbol);
            v.push(Violation {
                fix: fix.filter(|_| !rebinds),
                ..at(
                    d,
                    "DuplicateImport",
                    format!("Duplicate import: {full}", full = quoted(&full)),
                )
            });
            continue;
        }
        if star || annotated {
            continue;
        }
        // `import static a.B.getFoo` also serves the property `foo` (Groovy's
        // StaticImportVisitor looks up getFoo / setFoo for it)
        let property_used = import_property_names(d, src)
            .iter()
            .any(|p| used.contains(p));
        if !symbol.is_empty() && !used.contains(symbol) && !property_used {
            v.push(Violation {
                fix,
                ..at(
                    d,
                    "UnusedImport",
                    match alias {
                        Some(a) => {
                            format!(
                                "The alias [{a}] of the [{name}] import is never referenced",
                                a = quoted(a),
                                name = quoted(&name)
                            )
                        }
                        None => format!(
                            "The [{name}] import is never referenced",
                            name = quoted(&name)
                        ),
                    },
                )
            });
        }
    }
}

/// The simple names (or aliases) that imports other than copies of one another, `.*` ones
/// aside, bring in: which class such a name means hangs on their order.
pub(super) fn rebound<'a>(src: &'a str, decls: &[Node<'a>]) -> HashSet<&'a str> {
    let mut first = HashMap::new();
    let mut out = HashSet::new();
    for &d in decls.iter().filter(|d| !import_has(**d, ".*")) {
        let (name, symbol) = import_name(d, src);
        let import = (name, import_has(d, "static"));
        if first.entry(symbol).or_insert_with(|| import.clone()) != &import {
            out.insert(symbol);
        }
    }
    out
}

/// Whether the file has a Hubitat `#include ns.Library` line (the grammar reads it as a
/// comment).
pub(crate) fn hubitat_include(src: &str, root: Node) -> bool {
    let mut found = false;
    if src.contains("#include") {
        crate::preorder(root, |n| {
            found |= n.kind().contains("comment") && text(n, src).starts_with("#include");
            !found
        });
    }
    found
}

/// The identifier-like words in `s`.
pub(super) fn words(s: &str) -> impl Iterator<Item = &str> {
    s.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|w| !w.is_empty())
}

/// A character Java may allow in a name (`isJavaIdentifierPart`): wider than `words`, with
/// combining marks and currency signs, so both splits are counted.
fn java_part(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || (!c.is_ascii() && !c.is_whitespace() && !c.is_control())
}

/// The names after each unescaped `$` in GString text: `$a.b`, and every word in `${...}`,
/// Unicode ones included (`$Café.v`, #192).
pub(crate) fn dollar_names<'a>(t: &'a str, used: &mut impl Extend<&'a str>) {
    let b = t.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 2,
            b'$' => {
                let start = i + 1;
                let end = if b.get(start) == Some(&b'{') {
                    // to the matching `}`, or the end of the text
                    let mut depth = 0;
                    (start..b.len())
                        .find(|&j| {
                            depth += i32::from(b[j] == b'{') - i32::from(b[j] == b'}');
                            depth == 0
                        })
                        .unwrap_or(b.len())
                } else {
                    t[start..]
                        .find(|c: char| !(java_part(c) || c == '.'))
                        .map_or(b.len(), |k| start + k)
                };
                used.extend(words(&t[start..end]));
                used.extend(
                    t[start..end]
                        .split(|c| !java_part(c))
                        .filter(|w| !w.is_empty()),
                );
                i = end;
            }
            _ => i += 1,
        }
    }
}

/// UnnecessaryGString: double-quoted string with nothing to interpolate. Groovy compiles one
/// to the same String constant as its single-quoted form, which the fix writes: the same
/// escapes mean the same in both. Not fixed with a `\u` escape, which Groovy reads before
/// the quotes (`"\u0027"` would end a single-quoted string).
fn unnecessary_gstring(src: &str, n: Node, v: &mut Vec<Violation>) {
    let t = text(n, src);
    if t.starts_with('"') && !has_interpolation(n) && !t.contains('\'') && !t.contains('$') {
        let q = if t.starts_with("\"\"\"") { 3 } else { 1 };
        let fix = (!t.contains("\\u") && t.len() >= 2 * q).then(|| Edit {
            range: n.byte_range(),
            with: format!("{0}{1}{0}", "'".repeat(q), &t[q..t.len() - q]),
        });
        v.push(Violation {
            fix,
            ..at(
                n,
                "UnnecessaryGString",
                format!("The String {t} can be wrapped in single quotes instead of double quotes"),
            )
        });
    }
}

/// Adds to `kept` the start of each `;` right in `n` that UnnecessarySemicolon leaves alone:
/// a loop's empty body (`while (it.next());`) or a `for` header's, an enum's, the first of a
/// switch's last label when it has no statement (`default: ;`: Groovy 3+ takes no label right
/// before the `}`), and one between top-level statements or class members that Groovy 3+ would
/// join into a method declaration (`joins_declaration`). Found from the parent, in one pass over
/// its children: from each `;`, `parent()` and the sibling calls start over, which was quadratic
/// on a run of them (#311).
fn kept_semicolons(src: &str, kind: &str, n: Node, kept: &mut HashSet<usize>) {
    let all = kind.contains("enum") || kind == "for_statement";
    if matches!(
        kind,
        "while_statement" | "do_while_statement" | "for_in_statement"
    ) {
        kept.extend(
            n.child_by_field_name("body")
                .filter(|b| b.kind() == ";")
                .map(|b| b.start_byte()),
        );
    }
    if kind == "switch_block" {
        kept.extend(sole_semicolon(n));
    }
    if !all && !matches!(kind, "source_file" | "class_body") {
        return;
    }
    // the statement before, and the `;`s since
    let (mut last, mut since) = (None, Vec::new());
    for c in n.children(&mut n.walk()) {
        if c.kind() == ";" {
            if all {
                kept.insert(c.start_byte());
            } else {
                since.push(c.start_byte());
            }
        } else if !c.kind().contains("comment") {
            if !since.is_empty() && last.is_some_and(|l| joins_declaration(src, l, c)) {
                kept.extend(&since);
            }
            since.clear();
            last = Some(c);
        }
    }
}

/// The first `;` after the last label of the switch block `n`, when no statement follows that
/// label.
fn sole_semicolon(n: Node) -> Option<usize> {
    let last = n
        .named_children(&mut n.walk())
        .filter(|c| !c.kind().contains("comment"))
        .last()?;
    let mut semicolon = None;
    for c in last
        .children(&mut last.walk())
        .skip_while(|c| c.kind() != ":")
    {
        if c.is_named() && !c.kind().contains("comment") {
            return None;
        }
        if c.kind() == ";" && semicolon.is_none() {
            semicolon = Some(c.start_byte());
        }
    }
    semicolon
}

/// UnnecessarySemicolon: a `;` that ends a line (or the file). Not one in `kept_semicolons`,
/// nor one before a line starting with `{` (`foo();` then `{ -> x }.call()`) or `++` / `--`
/// (`a[0];` then `++n`): either way removing it would change the program, here by making the
/// closure an argument of the statement before, or the `++` a postfix increment of it. Nor one
/// after nested type arguments, but for the last of a block: Groovy 2.4 and 2.5 read no line
/// break after the `>>` of `x as Map<A, List<B>>`, and fail at the next statement.
///
/// Of a run of them (`a();;;`) that is the last. While fixing, the ones before it are reported
/// too, so that one round takes the whole run; without them each round would expose the next.
/// The first of a run then answers for all of it, and adds the others to `kept`: looking for
/// the end of the run from each would be quadratic.
fn unnecessary_semicolon(
    src: &str,
    n: Node,
    rest: &[Node],
    kept: &mut HashSet<usize>,
    v: &mut Vec<Violation>,
) {
    // the run so far, but for what is before one that stays, and the row of its last
    let (mut run, mut row) = (vec![n], n.start_position().row);
    let mut ends = true;
    // the leaves after it in document order, ignoring comments
    for x in rest
        .iter()
        .filter(|x| x.child_count() == 0 && !x.kind().contains("comment"))
    {
        if x.start_position().row > row {
            ends = match x.kind() {
                "{" | "++" | "--" => false,
                "}" => true,
                _ => {
                    let mut before = src[..n.start_byte()].trim_end();
                    while let Some(b) = before.strip_suffix("[]") {
                        before = b;
                    }
                    !before.ends_with(">>")
                }
            };
            break;
        }
        if x.kind() != ";" || !super::pattern::is_fixing() {
            ends = false;
            break;
        }
        if kept.insert(x.start_byte()) {
            run.push(*x);
        } else {
            run.clear();
        }
        row = x.start_position().row;
    }
    if !ends {
        return;
    }
    for n in run {
        v.push(Violation {
            fix: Some(Edit {
                range: n.byte_range(),
                with: String::new(),
            }),
            ..at(
                n,
                "UnnecessarySemicolon",
                "Semicolons as line endings can be removed safely".into(),
            )
        });
    }
}

/// Whether Groovy 3 and 4 read the top-level statements or class members `a` and `b`, on
/// separate lines with no `;` between them, as one method declaration (#211): `a` a type (a name whose last part
/// is capitalized: `FOO`, `a.B`, `List<String>`, `String[]`) and `b` a call
/// (`bar()`, `'bar'(x)`), so `FOO` then `bar()` declares `FOO bar()`, an error without a
/// body, and `FOO` then `bar(x) { x }` silently declares a method. Groovy 2 reads two
/// statements. Any call is taken, though only one whose arguments read as parameters
/// (`bar(x)`, `bar(Foo)`, not `bar(1)`) joins. `a` can also be a variable or field with a
/// modifier or annotation and no type or value (`static FOO`, `def FOO`), whose name is then
/// the type, and `b` a method or constructor with no modifier: `static FOO` then `S() { }`
/// declares `static FOO S() { }`, and the class loses its constructor (#308).
pub(crate) fn joins_declaration(src: &str, a: Node, b: Node) -> bool {
    let ty = match a.kind() {
        "expression_statement" => a,
        "local_variable_declaration" | "field_declaration" => {
            let mut c = a.walk();
            let mut parts = a
                .named_children(&mut c)
                .filter(|n| !n.kind().contains("comment") && n.kind() != "annotation")
                // a field's `var` is a type to the grammar
                .filter(|n| text(*n, src) != "var");
            match (parts.next(), parts.next()) {
                (Some(d), None)
                    if d.kind() == "variable_declarator"
                        && d.child_by_field_name("value").is_none() =>
                {
                    d
                }
                _ => return false,
            }
        }
        _ => return false,
    };
    if !matches!(
        b.kind(),
        "expression_statement" | "method_declaration" | "constructor_declaration"
    ) {
        return false;
    }
    let mut t = text(ty, src).trim_end();
    while let Some(r) = t.strip_suffix("[]") {
        t = r.trim_end();
    }
    if t.ends_with('>') {
        t = t.split('<').next().unwrap_or(t);
    }
    let ident = |c: char| java_part(c) || c == '$';
    let typed = !matches!(t.split('.').next().map(str::trim), Some("this" | "super"))
        && t.split('.')
            .map(str::trim)
            .all(|p| !p.is_empty() && p.chars().all(ident))
        && t.rsplit('.')
            .next()
            .is_some_and(|p| p.trim().starts_with(char::is_uppercase));
    typed && calls_by_name(src, b)
}

/// Whether `b` starts with a name, plain or any kind of string, and then a `(`, with only
/// blanks and comments between: `bar()`, `'bar' (x)`, `bar /* c */ ()`; not `a.b()`,
/// `int f()`, `static f()` or `(a)()`.
fn calls_by_name(src: &str, b: Node) -> bool {
    let mut name = b;
    while !name.kind().contains("string")
        && name.kind() != "quoted_identifier"
        && let Some(c) = name.child(0)
    {
        name = c;
    }
    if !text(name, src).starts_with(|c| java_part(c) || matches!(c, '$' | '\'' | '"' | '/')) {
        return false;
    }
    let mut rest = src[name.end_byte()..].trim_start_matches([' ', '\t']);
    while let Some((_, after)) = rest.strip_prefix("/*").and_then(|r| r.split_once("*/")) {
        rest = after.trim_start_matches([' ', '\t']);
    }
    rest.starts_with('(')
}

/// EmptyCatchBlock, but not of a parameter whose name says the silence is meant: CodeNarc's `ignore` and
/// `ignored`, and `_`, `expected` and `ignored2`, the name a catch inside another needs.
fn empty_catch(src: &str, n: Node, options: &Options, v: &mut Vec<Violation>) {
    let Some(body) = n.child_by_field_name("body") else {
        return;
    };
    if body.named_child_count() > 0 {
        return;
    }
    let param = n
        .child_by_field_name("parameter")
        .and_then(|p| text(p, src).split_whitespace().last());
    let ignored = options.regex("EmptyCatchBlock", "ignoreRegex");
    if !param.is_some_and(|p| ignored.is_some_and(|re| re.matches(p))) {
        v.push(at(n, "EmptyCatchBlock", "The catch block is empty".into()));
    }
}

pub(super) fn is_empty_block(n: Option<Node>) -> bool {
    // a comment inside counts as content, as an explanation of the emptiness
    n.is_some_and(|b| b.kind() == "block" && b.named_child_count() == 0)
}

fn empty_body(n: Node, field: &str, rule: &'static str, msg: &str, v: &mut Vec<Violation>) {
    if is_empty_block(n.child_by_field_name(field)) {
        v.push(at(n, rule, msg.into()));
    }
}

/// Whether a loop's condition does the work, so an empty body is fine:
/// `while (reader.read() != -1) {}`, `while ((line = next()) != null) {}`, `while (i++ < n) {}`.
fn condition_works(n: Node) -> bool {
    works(n.child_by_field_name("condition"))
}

/// Whether `c` calls, assigns or increments: work a loop may do with an empty body.
fn works(c: Option<Node>) -> bool {
    let mut works = false;
    if let Some(c) = c {
        crate::preorder(c, |x| {
            works |= matches!(
                x.kind(),
                "method_invocation"
                    | "assignment_expression"
                    | "update_expression"
                    | "unary_update_expression"
            );
            !works
        });
    }
    works
}

/// Whether a classic `for`'s update walks something, so an empty body is fine: it calls
/// (`it.next()`), or assigns a value read from somewhere other than locals and literals
/// (`n = n.next`, `n = n[0]`). Counting on locals (`i++`, `i += 1`, `i = i + 1`) is not work:
/// `for (int i = 0; i < n; i += 1) {}` is still empty.
fn update_works(n: Node) -> bool {
    let mut works = false;
    // Groovy 3 takes several updates: `i++, it.next()`.
    for u in n.children_by_field_name("update", &mut n.walk()) {
        crate::preorder(u, |x| {
            works |= x.kind() == "method_invocation"
                || (x.kind() == "assignment_expression"
                    && x.child_by_field_name("right").is_some_and(reads_more));
            !works
        });
    }
    works
}

/// Whether `e` reads anything but locals and literals through arithmetic.
fn reads_more(e: Node) -> bool {
    let mut more = false;
    crate::preorder(e, |x| {
        more |= x.is_named()
            && !matches!(
                x.kind(),
                "identifier"
                    | "number_literal"
                    | "boolean_literal"
                    | "null_literal"
                    | "binary_expression"
                    | "unary_expression"
                    | "parenthesized_expression"
            );
        !more
    });
    more
}

/// Whether a for-in loop iterates a literal (`[1, 2]`, `0..<n`, a map or string literal) that
/// does nothing when iterated. Any other value may be an iterator or a lazy iterable whose
/// iteration is the work (`for (d in data) {}`), so an empty loop over it isn't flagged. A
/// call in a list or map literal does work; one in a range's bounds only sizes the range
/// (`0..<list.size()`).
fn iterates_literal(n: Node) -> bool {
    let Some(mut v) = n.child_by_field_name("value") else {
        return false;
    };
    v = super::ast::unparen(v);
    match v.kind() {
        "range_expression" => true,
        "list_literal" | "map_literal" | "string_literal" => !works(Some(v)),
        _ => false,
    }
}

/// Condition with any wrapping parentheses removed.
fn condition(n: Node) -> Option<Node> {
    n.child_by_field_name("condition").map(super::ast::unparen)
}

pub(super) fn is_literal(n: Node) -> bool {
    matches!(
        n.kind(),
        "boolean_literal" | "null_literal" | "number_literal" | "string_literal"
    ) && !has_interpolation(n)
}

pub(super) fn has_interpolation(n: Node) -> bool {
    let mut c = n.walk();
    n.named_children(&mut c)
        .any(|k| k.kind().starts_with("gstring_"))
}

/// AssignmentInConditional. Extra parentheses, `if ((m = re.matcher(s)))`, mark the
/// assignment as meant, as with GCC's -Wparentheses and ESLint's no-cond-assign. So does a
/// match, `if (m = s =~ re)`: the code goes on to read its groups.
fn assignment_in_condition(n: Node, v: &mut Vec<Violation>) {
    if let Some(c) = n.child_by_field_name("condition")
        && c.kind() == "assignment_expression"
        && c.child_by_field_name("operator")
            .is_some_and(|o| o.kind() == "=")
        && !c.child_by_field_name("right").is_some_and(is_match)
    {
        v.push(at(
            c,
            "AssignmentInConditional",
            "Assignment used as the if condition; did you mean ==?".into(),
        ));
    }
}

/// `s =~ re`, in parentheses or not.
fn is_match(mut n: Node) -> bool {
    while n.kind() == "parenthesized_expression"
        && let Some(inner) = n.named_child(0)
    {
        n = inner;
    }
    n.kind() == "regex_find_expression"
}

/// EmptyIfStatement, EmptyElseBlock, ConstantIfExpression, AssignmentInConditional.
fn if_statement(n: Node, v: &mut Vec<Violation>) {
    empty_body(
        n,
        "consequence",
        "EmptyIfStatement",
        "The if statement is empty",
        v,
    );
    if let Some(alt) = n.child_by_field_name("alternative")
        && is_empty_block(Some(alt))
    {
        v.push(at(alt, "EmptyElseBlock", "The else block is empty".into()));
    }
    if let Some(c) = condition(n)
        && is_literal(c)
    {
        v.push(at(
            c,
            "ConstantIfExpression",
            "The if condition is a constant, so one branch never runs".into(),
        ));
    }
    assignment_in_condition(n, v);
}

/// The value a constant map key or case label stands for: `a`, `'a'` and `"a"` are the same
/// map key in Groovy. `None` for anything that isn't a constant.
pub(super) fn constant_value(n: Node, src: &str) -> Option<String> {
    match n.kind() {
        "identifier" | "number_literal" | "boolean_literal" | "null_literal" => {
            Some(text(n, src).to_string())
        }
        "string_literal" if !has_interpolation(n) => {
            let t = text(n, src);
            let q = ["'''", "\"\"\"", "'", "\""]
                .iter()
                .find(|q| t.starts_with(**q) && t.ends_with(**q) && t.len() >= 2 * q.len())?;
            Some(t[q.len()..t.len() - q.len()].to_string())
        }
        _ => None,
    }
}

fn duplicate_map_key(src: &str, n: Node, v: &mut Vec<Violation>) {
    let mut seen = HashSet::new();
    let mut c = n.walk();
    for e in n.named_children(&mut c).filter(|e| e.kind() == "map_entry") {
        let Some(key) = e.child_by_field_name("key") else {
            continue;
        };
        // only identifier and string keys share a meaning; numbers stay distinct from strings
        let k = constant_value(key, src).map(|val| (key.kind() == "number_literal", val));
        if let Some(k) = k
            && !seen.insert(k.clone())
        {
            v.push(at(
                key,
                "DuplicateMapKey",
                format!("Key `{}` appears more than once in this map", quoted(&k.1)),
            ));
        }
    }
}

fn duplicate_case(src: &str, n: Node, v: &mut Vec<Violation>) {
    let mut seen = HashSet::new();
    let mut c = n.walk();
    for case in n
        .named_children(&mut c)
        .filter(|k| k.kind() == "switch_case")
    {
        let Some(val) = case.child_by_field_name("value") else {
            continue;
        };
        if !is_literal(val) {
            continue;
        }
        // `'a'` and `"a"` are the same label; `1` and `'1'` are not
        let k = constant_value(val, src).map(|s| (val.kind() == "string_literal", s));
        if let Some(k) = k
            && !seen.insert(k)
        {
            v.push(at(
                val,
                "DuplicateCaseStatement",
                format!("Duplicate case label {}", quoted(text(val, src))),
            ));
        }
    }
}

fn comparison_with_self(src: &str, tree: &Lazy, n: Node, v: &mut Vec<Violation>) {
    let op = n.child_by_field_name("operator").map_or("", |o| o.kind());
    if !matches!(
        op,
        "==" | "!=" | "<" | "<=" | ">" | ">=" | "<=>" | "===" | "!=="
    ) {
        return;
    }
    let (Some(l), Some(r)) = (
        n.child_by_field_name("left"),
        n.child_by_field_name("right"),
    ) else {
        return;
    };
    compared(src, tree, n, l, r, v);
}

/// ComparisonWithSelf for `n`, an `x.equals(...)` or `x.compareTo(...)`.
pub(super) fn equals_self(src: &str, tree: &Lazy, n: Node, v: &mut Vec<Violation>) {
    if let Some(f) = n.child_by_field_name("function")
        && let Some(args) = n.child_by_field_name("arguments")
        && n.child_by_field_name("closure").is_none()
        && let (Some(l), Some(r)) = (f.child_by_field_name("object"), only_named(args))
    {
        compared(src, tree, n, l, r, v);
    }
}

fn compared(src: &str, tree: &Lazy, n: Node, l: Node, r: Node, v: &mut Vec<Violation>) {
    // plain variables only: `f() == f()` can legitimately differ
    if l.kind() == "identifier"
        && r.kind() == "identifier"
        && text(l, src) == text(r, src)
        && !in_where_query(tree, n, src)
    {
        v.push(at(
            n,
            "ComparisonWithSelf",
            format!("Comparing `{}` with itself", quoted(text(l, src))),
        ));
    }
}

/// Inside a closure given to a GORM where query (`Book.where { title == title }`,
/// `@Where({ ... })`), where the left side names the domain property and the right a
/// variable of the same name.
fn in_where_query(tree: &Lazy, n: Node, src: &str) -> bool {
    // no real query is further out, and each `a == a` in deep code would go through all around it
    const MOST: usize = 200;
    let mut in_closure = false;
    for a in tree.above(n).take(MOST) {
        match a.kind() {
            "closure" => in_closure = true,
            "method_invocation" | "command_chain" | "annotation" if in_closure => {
                let head = text(a, src).split(['(', '{']).next().unwrap_or("");
                let name = head.trim().rsplit(['.', '@']).next().unwrap_or("");
                if matches!(name, "where" | "whereAny" | "whereLazy" | "Where") {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The quick check turns away only words that aren't one of the names.
    #[test]
    fn used_marks_the_names_seen() {
        let long = "x".repeat(64);
        let names = ["Foo", "Bar", "Été", &long, ""];
        let mut used = Used::of(names.iter().map(|n| n.to_string()));
        // the length and first letter of a name, a length 64 off, a first byte shared
        used.extend(["Fob", "Fo", "", "xx", "Ève", "bar"]);
        assert!(names.iter().all(|n| !used.contains(n)));
        used.extend(["Foo", "Été", long.as_str()]);
        assert!(["Foo", "Été", &long].iter().all(|n| used.contains(n)));
        assert!(!used.contains("Bar") && !used.contains("Fob"));
    }
}
