//! `normalize_spacing`: the spaces between tokens on a line, decided from the parse tree.
//! Runs after re-indenting, on its output lines, and only ever changes a run of spaces
//! between two tokens on the same line (never a newline, never inside a string or comment).
//!
//! A tab between two tokens counts as a space (so `a,\tb` gets its one space and a run of
//! tabs collapses like a run of spaces), except where the gap is left as written anyway.
//! A run of two or more spaces may be alignment, so it changes only when the token
//! after it lines up with nothing on a nearby line (see `neighbors` and `token_at`). Gaps next
//! to a comment and everything from a Spock `where:` label to the end of its block are left
//! alone. When a change earlier on a line moves the tokens after it, the next run that is kept
//! absorbs the shift, and a line whose changes would still move an aligned `=`, `:` or comment
//! out of line keeps its spacing up to it (see `respace`).
//!
//! `format` re-parses the result and requires the same tokens and the same tree shape, so a
//! rule that changed how the code parses would be rejected and the file formatted without
//! spacing changes; the rules below leave the ambiguous shapes (`a -b`, `foo (x).y`) alone so
//! the check doesn't have to.

use crate::kind;
use std::cell::Cell;
use tree_sitter::{Node, Tree};

#[derive(Debug, Clone, Copy, PartialEq)]
enum Want {
    /// leave the gap as it is
    Keep,
    /// no space
    Zero,
    /// one space
    One,
    /// a run of spaces becomes one; a single space or none stays
    Collapse,
}

/// The whitespace between two tokens on one line, and what it should be.
#[derive(Debug)]
struct Gap {
    start: usize,
    end: usize,
    want: Want,
    rule: &'static str,
    /// for the gap before a map key's or named argument's `:`, its map or argument list
    /// (start byte, start row) and the row its entry starts on
    group: Option<(usize, usize, usize)>,
}

/// A leaf token: a node without children, or a whole string or comment.
struct Tok<'t> {
    node: Node<'t>,
    parent: &'t str,
    field: Option<&'t str>,
    /// in a `where:` block
    table: bool,
    /// a brace of a closure that stands alone as a statement or follows `$`
    odd: bool,
}

pub(crate) fn is_atom(n: Node) -> bool {
    n.child_count() == 0
        || kind::is(n, kind::STRING | kind::COMMENT)
        || n.kind() == "quoted_identifier"
}

/// Whether the `+` or `-` at `sign` follows a name in parentheses, `(width) - 1`: the grammar
/// reads a cast of `-1` to a type `width`, but it is as likely a subtraction, so its spaces
/// are the author's (#321). After a primitive type, `(int) -x`, it is a cast.
fn after_name_cast(sign: Node, src: &str) -> bool {
    const PRIMITIVES: [&str; 7] = ["byte", "char", "double", "float", "int", "long", "short"];
    sign.parent()
        .and_then(|unary| unary.parent())
        .filter(|cast| cast.kind() == "parenthesized_type_cast")
        .and_then(|cast| cast.child_by_field_name("type"))
        .is_some_and(|t| {
            matches!(t.kind(), "type_identifier" | "qualified_type")
                && !PRIMITIVES.contains(&crate::text(t, src))
        })
}

/// A statement at or after the `where:` label of its block, where Spock's data tables
/// (`a | b || c`) and data pipes live.
fn is_table(n: Node, src: &str, after_where: &mut bool) -> bool {
    if n.kind() == "labeled_statement"
        && n.child_by_field_name("label")
            .is_some_and(|l| crate::text(l, src) == "where")
    {
        *after_where = true;
    }
    *after_where
}

/// An ancestor on the walk: the node, its field in its parent, whether it is a table row,
/// and whether a `where:` label came among its children so far.
type Anc<'t> = (Node<'t>, Option<&'t str>, bool, bool);

/// Every gap between two tokens on the same line, in source order.
fn gaps(src: &str, tree: &Tree) -> Vec<Gap> {
    let mut out = Vec::new();
    let mut c = tree.walk();
    let mut anc: Vec<Anc> = Vec::new();
    let mut tables = 0usize;
    let mut prev: Option<Tok> = None;
    loop {
        let n = c.node();
        if is_atom(n) {
            let tok = Tok {
                node: n,
                parent: anc.last().map_or("", |a| a.0.kind()),
                field: c.field_name(),
                table: tables > 0 || anc.last().is_some_and(|a| a.3),
                odd: match anc.as_slice() {
                    [.., up, (p, ..)] if p.kind() == "closure" => {
                        up.0.kind() == "expression_statement"
                            || src[..p.start_byte()].ends_with('$')
                    }
                    _ => false,
                },
            };
            if let Some(a) = &prev {
                let (s, e) = (a.node.end_byte(), n.start_byte());
                if a.node.end_position().row == n.start_position().row
                    && src.as_bytes()[s..e]
                        .iter()
                        .all(|b| matches!(b, b' ' | b'\t'))
                {
                    let (want, rule) = want(a, &tok, &anc, src);
                    let group = match anc.as_slice() {
                        [.., (list, ..), (entry, ..)] if rule == "colon" && want == Want::Zero => {
                            Some((
                                list.start_byte(),
                                list.start_position().row,
                                entry.start_position().row,
                            ))
                        }
                        _ => None,
                    };
                    out.push(Gap {
                        start: s,
                        end: e,
                        want,
                        rule,
                        group,
                    });
                }
            }
            prev = Some(tok);
        } else {
            let mut after_where = anc.last().is_some_and(|a| a.3);
            let t = is_table(n, src, &mut after_where);
            if let Some(a) = anc.last_mut() {
                a.3 = after_where;
            }
            tables += usize::from(t);
            anc.push((n, c.field_name(), t, false));
            c.goto_first_child();
            continue;
        }
        while !c.goto_next_sibling() {
            if !c.goto_parent() {
                return out;
            }
            if anc.pop().is_some_and(|a| a.2) {
                tables -= 1;
            }
        }
    }
}

/// Nodes whose `{` … `}` get one space inside and one before.
const BODIES: &[&str] = &[
    "block",
    "closure",
    "class_body",
    "enum_body",
    "switch_block",
];

/// Parents whose anonymous children (other than brackets and commas) are infix operators.
const INFIX: &[&str] = &[
    "binary_expression",
    "assignment_expression",
    "spaceship_expression",
    "regex_find_expression",
    "regex_match_expression",
    "power_expression",
    "identity_expression",
    "logical_implication_expression",
    "elvis_expression",
    "ternary_expression",
    "membership_expression",
    "instanceof_expression",
    "cast_expression",
    "lambda_expression",
];

/// Parents where `=` gives a declaration or parameter its value. Not a closure parameter's
/// default (`{ int b=2 -> }`): the grammar reads `b = 2 ->` differently, so it stays as written.
const DECLARES: &[&str] = &[
    "variable_declarator",
    "local_variable_declaration",
    "field_declaration",
    "multi_assignment_declaration",
    "multi_assignment_expression",
    "formal_parameter",
];

const UNARY: &[&str] = &[
    "unary_expression",
    "update_expression",
    "unary_update_expression",
    "spread_arguments",
];

/// Member access and ranges, whose spacing is left as written.
const MEMBER: &[&str] = &[
    ".", "?.", "*.", ".&", ".@", "*.@", "?.@", "??.", ".*", "..", "..<", "<..", "<..<", "...", "@",
];

/// Where a call's `(` may lose the space before it: the call is a whole statement, argument,
/// value or element. Anywhere else (`foo (x).y`, `foo (x) + 1`) the space may be what makes
/// Groovy read it as a command call with a parenthesized argument, so it stays.
const CALL_CONTEXTS: &[&str] = &[
    "expression_statement",
    "argument_list",
    "variable_declarator",
    "local_variable_declaration",
    "return_statement",
    "list_literal",
    "map_entry",
    "named_argument",
];

fn is_op(t: &Tok) -> bool {
    let k = t.node.kind();
    !t.node.is_named()
        && ((INFIX.contains(&t.parent) && !matches!(k, "(" | ")" | "[" | "]" | ","))
            || (k == "=" && DECLARES.contains(&t.parent))
            || (k == "->" && matches!(t.parent, "closure_parameters" | "switch_arrow_case"))
            || (matches!(k, "in" | ":") && t.parent == "for_in_statement"))
}

/// `a -b`: a space before a binary operator and none after reads as a prefix operator on a
/// command argument, whatever the parser made of it; left as written.
pub(crate) fn lopsided(op: Node, src: &str) -> bool {
    let b = src.as_bytes();
    let before = op.start_byte() > 0 && matches!(b[op.start_byte() - 1], b' ' | b'\t');
    let after = b
        .get(op.end_byte())
        .is_some_and(|c| c.is_ascii_whitespace());
    before && !after
}

/// `x as Kind<Path>[]` read as `Kind < Path > []`: a `<` or `>` comparison chained with the
/// other one is a generic type the grammar didn't recognize; spacing it would change the parse.
pub(crate) fn generic_like(op: Node) -> bool {
    let cmp = |n: Option<Node>| {
        n.is_some_and(|n| {
            n.kind() == "binary_expression"
                && n.child_by_field_name("operator")
                    .is_some_and(|o| matches!(o.kind(), "<" | ">"))
        })
    };
    op.parent().is_some_and(|e| {
        cmp(e.parent()) || cmp(e.child_by_field_name("left")) || cmp(e.child_by_field_name("right"))
    })
}

/// The spacing between `a` and the next token `b` on its line. `anc` holds `b`'s ancestors.
fn want(a: &Tok, b: &Tok, anc: &[Anc], src: &str) -> (Want, &'static str) {
    use Want::*;
    let (ak, bk) = (a.node.kind(), b.node.kind());
    let (pa, pb) = (a.parent, b.parent);
    if a.table || b.table || kind::is(a.node, kind::COMMENT) || kind::is(b.node, kind::COMMENT) {
        return (Keep, "");
    }
    if MEMBER.contains(&ak) || MEMBER.contains(&bk) {
        return (Keep, "");
    }
    // commas and semicolons
    if bk == "," {
        return if matches!(ak, "(" | "[" | ",") {
            (Keep, "")
        } else {
            (Zero, "comma")
        };
    }
    if ak == "," {
        // after Groovy 2.4's empty element (`f(a,,b)`), kept as written
        let empty = a.node.prev_sibling().is_some_and(|p| p.kind() == ",");
        return if empty || matches!(bk, ")" | "]" | "}") {
            (Keep, "")
        } else {
            (One, "comma")
        };
    }
    if bk == ";" {
        // `while (x) ;`: the `;` is the loop body
        return if b.field.is_some() || matches!(ak, "(" | ";") {
            (Keep, "")
        } else {
            (Zero, "semicolon")
        };
    }
    if ak == ";" {
        return if matches!(bk, ")" | ";") {
            (Keep, "")
        } else {
            (One, "semicolon")
        };
    }
    // inside parentheses and brackets
    if ak == "(" || bk == ")" {
        return (Zero, "parens");
    }
    if ak == "[" || bk == "]" {
        return (Zero, "brackets");
    }
    // `String []`, `new int [5]`; a subscript `a [1]` stays as written
    if bk == "[" && matches!(pb, "array_type" | "dimension" | "dimension_expression") {
        return (Zero, "brackets");
    }
    // generics: `List<String>`, `class A<T>`
    let generic = |p: &str| matches!(p, "type_arguments" | "type_parameters");
    if (ak == "<" && generic(pa)) || (bk == ">" && generic(pb)) {
        return (Zero, "generics");
    }
    if bk == "<" && pb == "type_arguments" && a.field == Some("base") {
        return (Zero, "generics");
    }
    if (ak == "::" && pa == "method_reference_expression")
        || (bk == "::" && pb == "method_reference_expression")
    {
        return (Zero, "member");
    }
    // prefix and postfix operators: `-x`, `!x`, `*args`, `i++`
    if matches!(ak, "+" | "-") && pa == "unary_expression" && after_name_cast(a.node, src) {
        return (Keep, "");
    }
    if UNARY.contains(&pa) && !a.node.is_named() && a.node.prev_sibling().is_none() {
        return if b.node.is_named() || bk == "(" {
            (Zero, "unary")
        } else {
            (Keep, "")
        };
    }
    if UNARY.contains(&pb) && !b.node.is_named() && b.node.next_sibling().is_none() {
        return if a.node.is_named() || matches!(ak, ")" | "]") {
            (Zero, "unary")
        } else {
            (Keep, "")
        };
    }
    // infix operators, assignment, ternary, `->`, `as`, `in`, `instanceof`
    let op = if is_op(b) {
        Some(b)
    } else if is_op(a) {
        Some(a)
    } else {
        None
    };
    if let Some(op) = op {
        if matches!(op.parent, "binary_expression" | "power_expression") && lopsided(op.node, src) {
            return (Keep, "");
        }
        if matches!(op.node.kind(), "<" | ">")
            && op.parent == "binary_expression"
            && generic_like(op.node)
        {
            return (Keep, "");
        }
        return (One, "operator");
    }
    // map entries, named arguments, labels, case labels: `a: 1`, `case 1:`
    if bk == ":" && matches!(pb, "map_entry" | "named_argument") {
        return (Zero, "colon");
    }
    if bk == ":" && matches!(pb, "labeled_statement" | "switch_case" | "switch_default") {
        return (Zero, "label");
    }
    if ak == ":" && matches!(pa, "map_entry" | "named_argument") {
        return (One, "colon");
    }
    // `(String) x`
    if ak == ")" && pa == "parenthesized_type_cast" {
        return (One, "cast");
    }
    // `if (`, `for (`, `while (`, `switch (`, `catch (`, `synchronized (`
    if bk == "("
        && pa == pb
        && matches!(
            ak,
            "if" | "for" | "while" | "switch" | "catch" | "synchronized"
        )
    {
        return (One, "keyword");
    }
    // `foo(x)`, `new Foo(x)`, `@Foo(x)`, `def foo(x)`
    if bk == "(" && pb == "argument_list" && anc.len() >= 3 {
        let (call, field, _, _) = anc[anc.len() - 2];
        let ctx = anc[anc.len() - 3].0.kind();
        let ok = match call.kind() {
            "annotation" => true,
            "method_invocation" | "object_creation_expression" => {
                CALL_CONTEXTS.contains(&ctx)
                    || (ctx == "assignment_expression" && field == Some("right"))
            }
            _ => false,
        };
        // the name ends the callee: not `(byte[]) (x)`, a cast read as a call
        let named = a.node.is_named() || ak == ">";
        return if ok && named && a.node.start_byte() >= call.start_byte() {
            (Zero, "call")
        } else {
            (Keep, "")
        };
    }
    if bk == "(" && pb == "formal_parameters" && a.field == Some("name") {
        return (Zero, "call");
    }
    // braces: `) {`, `{ x }`, `} else`. Nested braces (`{{`, `}}`) and a closure that
    // only makes sense as template text (`${x}` outside a string, a closure standing alone
    // as a statement, as in `{{name}}` placeholders) stay as written.
    if bk == "{" && BODIES.contains(&pb) {
        return if ak == "{" || b.odd {
            (Keep, "")
        } else {
            (One, "brace")
        };
    }
    if ak == "{" && BODIES.contains(&pa) {
        return if matches!(bk, "{" | "}") || a.odd {
            (Keep, "")
        } else {
            (One, "brace")
        };
    }
    if bk == "}" && BODIES.contains(&pb) {
        return if ak == "}" || b.odd {
            (Keep, "")
        } else {
            (One, "brace")
        };
    }
    if ak == "}" && BODIES.contains(&pa) && matches!(bk, "else" | "catch" | "finally" | "while") {
        return (One, "brace");
    }
    (Collapse, "collapse")
}

/// The lines a token on `lines[i]` (indented by `indent`) may be aligned with: the lines just
/// above and below, and, within 20 lines and until a line indented less, the lines indented
/// the same way (map entries aligned across nested values, siblings across a blank line).
fn neighbors(lines: &[(String, &str)], i: usize, indent: &str) -> Vec<usize> {
    let mut v: Vec<usize> = [i.checked_sub(1), Some(i + 1)]
        .into_iter()
        .flatten()
        .filter(|&j| j < lines.len())
        .collect();
    let mut siblings = |it: &mut dyn Iterator<Item = usize>| {
        for j in it {
            let l = &lines[j].0;
            let body = l.trim_start();
            if body.is_empty() || body.starts_with("//") {
                continue;
            }
            if l.len() - body.len() < indent.len() {
                break;
            }
            if l.starts_with(indent) && l.len() - body.len() == indent.len() {
                v.push(j);
            }
        }
    };
    siblings(&mut (i.saturating_sub(20)..i).rev());
    siblings(&mut (i + 1..lines.len().min(i + 21)));
    v
}

/// Lines longer than this many bytes are left as re-indented. Alignment is looked up by
/// column, so every line's characters are indexed once per sweep; with lines this short,
/// and columns looked up no further than `COLS`, a sweep is linear in the file.
const MAX_LINE: usize = 1000;
const COLS: usize = 2 * MAX_LINE;
/// See `respace`.
const MAX_SWEEPS: usize = 64;

/// The first `COLS` characters of `s`, for lookups by column.
fn cols(s: &str) -> Vec<char> {
    s.chars().take(COLS).collect()
}

/// Whether `line` has `ch` at column `col`, not continuing a run of `ch`.
fn same_at(line: &[char], col: usize, ch: char) -> bool {
    line.get(col) == Some(&ch) && (col == 0 || line[col - 1] != ch)
}

/// Whether `line` has `ch` at column `col` after a blank: a token lined up there.
fn aligned_at(line: &[char], col: usize, ch: char) -> bool {
    same_at(line, col, ch) && col > 0 && line[col - 1].is_whitespace()
}

/// Whether `line` has a `:` at column `col` after a key of other than `len` characters: keys
/// of different lengths padded to line their colons up (`9 :` over `10:`). Keys of the same
/// length (`access :` over `access:`) line up only by coincidence.
fn colon_column(line: &[char], col: usize, len: usize) -> bool {
    if !same_at(line, col, ':') {
        return false;
    }
    let before = &line[..col];
    let end = before.len() - before.iter().rev().take_while(|c| **c == ' ').count();
    let key = &before[..end];
    let n = match key.last() {
        Some(&q @ ('\'' | '"')) => key[..end - 1]
            .iter()
            .rev()
            .position(|&c| c == q)
            .map_or(0, |p| p + 2),
        _ => key
            .iter()
            .rev()
            .take_while(|c| c.is_alphanumeric() || **c == '_' || **c == '$')
            .count(),
    };
    n > 0 && n != len
}

/// Whether `line` has, at column `col`, something `ch` could be aligned with: a token after
/// a blank (`x  = 1` over `foo = 2`), or `ch` itself starting a token (`name   :` over
/// `version:`).
fn token_at(line: &[char], col: usize, ch: char) -> bool {
    let word = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    match (col.checked_sub(1).and_then(|p| line.get(p)), line.get(col)) {
        (_, None) => false,
        (_, Some(c)) if c.is_whitespace() => false,
        (None, Some(_)) => true,
        (Some(&p), Some(&c)) => p.is_whitespace() || (c == ch && p != c && !(word(p) && word(c))),
    }
}

/// One line being respaced: where its text comes from and which gaps it holds.
struct Row<'s> {
    /// index into `lines`
    line: usize,
    /// its indent, as written
    pad: String,
    /// the source offset of its text
    pos: usize,
    /// the text before each of its gaps, and after the last
    segs: Vec<&'s str>,
    /// `segs` in characters
    seg_cols: Vec<usize>,
    /// its gaps, in `gaps`
    gaps: std::ops::Range<usize>,
}

/// A layout of a row: each gap's width, the column of the token after it, and the last gap
/// that is a run of two or more spaces before code (alignment the line is laid out around).
struct Layout {
    widths: Vec<usize>,
    cols: Vec<usize>,
    anchor: Option<usize>,
}

/// A nearby line for `lay`: its text by column, and the columns of its tokens that stay put
/// when it is respaced with every gap as its rule wants (all of them, for a line that isn't
/// respaced).
type Near<'a> = (&'a [char], &'a [bool]);

/// What `lay` needs to know about each gap besides its rule.
struct GapInfo {
    /// a tab in a gap whose rule leaves it as written (`Keep`): written back verbatim
    tab: bool,
    /// the first character after the gap
    ch: char,
    /// a comment follows the gap
    comment: bool,
    /// a key's `:` whose group broke (see `loosen`): never kept as alignment
    loose: Cell<bool>,
}

/// Lay out `row` from its gaps' widths in `base`: the first `freeze` gaps stay as they are;
/// each other gap becomes what its rule wants unless it is kept because what follows it lines
/// up with something in `near` (a run of two or more spaces; a single space before a key's
/// `:`, against the `:` of a key of another length). A run kept for alignment absorbs the
/// shift of the changes before it on the line, so what it lines up keeps its column; a run
/// the rules leave as written (before a trailing comment) absorbs it only when what follows
/// lines up with a token on a nearby line that stays where it is, and otherwise moves with
/// the line, as the lines around it do. With `forced`, a gap changed once stays changed (and
/// is recorded as such); without it, nothing is remembered.
fn lay(
    row: &Row,
    here: (&[Gap], &[GapInfo]),
    base: &[usize],
    freeze: usize,
    forced: Option<&[Cell<bool>]>,
    near: &[Near],
) -> Layout {
    let (gs, info) = here;
    let mut col = row.pad.chars().count();
    let mut shift = 0isize;
    let mut out = Layout {
        widths: Vec::with_capacity(gs.len()),
        cols: Vec::with_capacity(gs.len()),
        anchor: None,
    };
    for (k, (x, at)) in gs.iter().zip(info).enumerate() {
        col += row.seg_cols[k];
        let w = base[k];
        let ruled = match x.want {
            _ if at.tab || k < freeze => w,
            Want::Keep => w,
            Want::Zero => 0,
            Want::One => 1,
            Want::Collapse => w.min(1),
        };
        let kept = if at.tab || w < 2 {
            w
        } else {
            (w as isize - shift).max(1) as usize
        };
        let ch = at.ch;
        let aligned = ruled != w
            && !at.loose.get()
            && !forced.is_some_and(|f| f[k].get())
            && ((w == 1
                && ruled == 0
                && x.rule == "colon"
                && near
                    .iter()
                    .any(|n| colon_column(n.0, col + 1, row.seg_cols[k])))
                || (kept >= 2 && near.iter().any(|n| token_at(n.0, col + kept, ch))));
        let stays = |c: usize| {
            near.iter()
                .any(|n| token_at(n.0, c, ch) && n.1.get(c).copied().unwrap_or(false))
        };
        let to = if ruled == w {
            if kept == w || stays(col + kept) {
                kept
            } else {
                w
            }
        } else if aligned {
            kept
        } else {
            ruled
        };
        if ruled != w
            && !aligned
            && let Some(f) = forced
        {
            f[k].set(true);
        }
        shift += to as isize - w as isize;
        if to >= 2 && !at.comment {
            out.anchor = Some(k);
        }
        col += to;
        out.widths.push(to);
        out.cols.push(col);
    }
    out
}

/// The text of `row` with its gaps `widths` wide (a kept gap holding a tab is written as is).
fn text_of(row: &Row, gs: &[Gap], info: &[GapInfo], src: &str, widths: &[usize]) -> String {
    let mut s = row.pad.clone();
    for (k, seg) in row.segs.iter().enumerate() {
        s.push_str(seg);
        if let (Some(x), Some(&w)) = (gs.get(k), widths.get(k)) {
            if info[k].tab {
                s.push_str(&src[x.start..x.end]);
            } else {
                s.extend(std::iter::repeat_n(' ', w));
            }
        }
    }
    s
}

/// Respace `lines` (the re-indented output, each with its terminator) in place. `bodies[i]`
/// is, for a line holding source text, the source offset of that text and the length of the
/// indent written before it; `None` for blank lines and lines kept verbatim. False, with
/// `lines` as they were, when the sweeps below don't settle.
///
/// Whether spacing is alignment depends on the lines around it, which may change too, so
/// lines are respaced against their neighbors' current text until nothing changes. Every
/// decision is made from the current text alone, never from what a line was before, so
/// formatting the result again makes the same decisions and changes nothing:
///
/// - a gap that isn't frozen (below) is kept only if what follows it lines up with the
///   current text around it (`lay`); otherwise it gets its rule's width, and stays that way
///   (`forced`). In the result, every kept gap lines up with the result.
/// - a line keeps its spacing up to (and including) a gap, its freeze point, when that gap is
///   one of its candidates (`candidates`), worked out from the current text of it and its
///   neighbors: the last run of two or more spaces that lines up when the line is respaced
///   freely, or a `=`, `:` or comment respacing would move out of line with the same token
///   on a nearby line that stays where it is. A line's freeze point starts above every gap
///   and only moves down, each sweep to its highest candidate not above where it was. In the
///   result, each freeze point is a candidate of the result's own text, so formatting it
///   again finds it again (or a higher one, which keeps the same text).
///
/// Termination: the state is the set of gaps that have been changed (`forced`, which only
/// grows) and each line's freeze point (which only moves down); both are bounded by the
/// number of gaps. A gap neither frozen nor forced is kept because it lines up, or forced in
/// that sweep. So in a sweep that changes no state every line's text is a function of the
/// state alone, and the next sweep reproduces it and stops: there are at most two sweeps per
/// state change. In practice two to four sweeps settle a file; if `MAX_SWEEPS` don't, the
/// file is skipped rather than written half-respaced.
///
/// A tab between tokens reaches the next multiple of `tab` columns of its line as written, so
/// `a\t\t+ b` is as wide as it looks in an editor with that tab width, not two columns.
pub(crate) fn respace(
    src: &str,
    tree: &Tree,
    lines: &mut [(String, &str)],
    bodies: &[Option<(usize, usize)>],
    tab: usize,
) -> bool {
    respace_capped(src, tree, lines, bodies, tab, MAX_SWEEPS)
}

/// Columns `s` takes from column `col`, a tab reaching the next multiple of `tab`.
pub(crate) fn width_at(s: &str, col: usize, tab: usize) -> usize {
    s.chars().fold(
        col,
        |c, ch| if ch == '\t' { c + tab - c % tab } else { c + 1 },
    ) - col
}

/// Default mode's half of `respace` (#133): on each line of `bodies` (the caller passes only
/// lines whose indent moved by other than a multiple of `tab`), every tab between tokens that
/// `respace` would also turn into spaces does so here, to its tab stop of the line as written,
/// so tab-aligned columns survive the new indent and `normalize_spacing` run on the result
/// sees the same widths as it does on the original. Tabs in gaps left as written (before a
/// comment, `a\t.b()`, a `where:` table) and inside strings and comments stay.
pub(crate) fn expand_tabs(
    src: &str,
    tree: &Tree,
    lines: &mut [(String, &str)],
    bodies: &[Option<(usize, usize)>],
    tab: usize,
) {
    let (gaps, info, rows, source) = prepare(src, tree, lines, bodies, tab);
    expand(src, lines, &gaps, &info, &rows, &source);
}

/// The gaps, what `lay` needs about each, the lines that may change, and each of their gaps'
/// widths as written.
fn prepare<'s>(
    src: &'s str,
    tree: &Tree,
    lines: &[(String, &str)],
    bodies: &[Option<(usize, usize)>],
    tab: usize,
) -> (Vec<Gap>, Vec<GapInfo>, Vec<Row<'s>>, Vec<Vec<usize>>) {
    let gaps = gaps(src, tree);
    let info: Vec<GapInfo> = gaps
        .iter()
        .map(|x| {
            let after = &src[x.end..];
            GapInfo {
                tab: x.want == Want::Keep && src[x.start..x.end].contains('\t'),
                ch: after.chars().next().unwrap_or(' '),
                comment: after.starts_with("//") || after.starts_with("/*"),
                loose: Cell::new(false),
            }
        })
        .collect();
    // the lines that may change
    let mut rows: Vec<Row> = Vec::new();
    let mut g = 0;
    for (i, body) in bodies.iter().enumerate() {
        let Some((pos, pad)) = *body else { continue };
        let end = pos + lines[i].0.len() - pad;
        while g < gaps.len() && gaps[g].start < pos {
            g += 1;
        }
        let first = g;
        while g < gaps.len() && gaps[g].end <= end {
            g += 1;
        }
        let here = &gaps[first..g];
        if lines[i].0.len() <= MAX_LINE
            && here
                .iter()
                .any(|x| x.want != Want::Keep || x.end - x.start > 1)
        {
            let mut segs = Vec::with_capacity(here.len() + 1);
            let mut from = pos;
            for x in here {
                segs.push(&src[from..x.start]);
                from = x.end;
            }
            segs.push(&src[from..end]);
            rows.push(Row {
                line: i,
                pad: lines[i].0[..pad].to_string(),
                pos,
                seg_cols: segs.iter().map(|s| s.chars().count()).collect(),
                segs,
                gaps: first..g,
            });
        }
    }
    // each gap's width in columns, a tab reaching the next tab stop of the line as written,
    // before it was re-indented (a kept tab gap counts as written, a column per character, as
    // the sweeps see it)
    let source: Vec<Vec<usize>> = rows
        .iter()
        .map(|r| {
            let start = src[..r.pos].rfind('\n').map_or(0, |i| i + 1);
            let mut col = width_at(&src[start..r.pos], 0, tab);
            gaps[r.gaps.clone()]
                .iter()
                .zip(&info[r.gaps.clone()])
                .zip(&r.segs)
                .map(|((x, i), seg)| {
                    col += width_at(seg, col, tab);
                    let gap = &src[x.start..x.end];
                    let w = width_at(gap, col, tab);
                    col += w;
                    if i.tab { gap.len() } else { w }
                })
                .collect()
        })
        .collect();
    (gaps, info, rows, source)
}

/// Any tab between tokens not left as written becomes spaces to its tab stop, so a run is as
/// wide as it looked.
fn expand(
    src: &str,
    lines: &mut [(String, &str)],
    gaps: &[Gap],
    info: &[GapInfo],
    rows: &[Row],
    source: &[Vec<usize>],
) {
    for (k, r) in rows.iter().enumerate() {
        let (gs, inf) = (&gaps[r.gaps.clone()], &info[r.gaps.clone()]);
        if gs
            .iter()
            .zip(inf)
            .any(|(x, i)| !i.tab && src[x.start..x.end].contains('\t'))
        {
            lines[r.line].0 = text_of(r, gs, inf, src, &source[k]);
        }
    }
}

fn respace_capped(
    src: &str,
    tree: &Tree,
    lines: &mut [(String, &str)],
    bodies: &[Option<(usize, usize)>],
    tab: usize,
    max_sweeps: usize,
) -> bool {
    let (gaps, info, rows, source) = prepare(src, tree, lines, bodies, tab);
    let original: Vec<String> = rows.iter().map(|r| lines[r.line].0.clone()).collect();
    // tabs become spaces before the sweeps, so they see a run as wide as it looked
    expand(src, lines, &gaps, &info, &rows, &source);
    // indents don't change, so neither do the lines each line is compared with
    let near: Vec<Vec<usize>> = rows
        .iter()
        .map(|r| neighbors(lines, r.line, &r.pad))
        .collect();
    let mut needed = vec![false; lines.len()];
    for &j in near.iter().flatten() {
        needed[j] = true;
    }
    let mut of_line = vec![None; lines.len()];
    for (k, r) in rows.iter().enumerate() {
        of_line[r.line] = Some(k);
    }
    let forced: Vec<Cell<bool>> = gaps.iter().map(|_| Cell::new(false)).collect();
    let groups = key_groups(&gaps, &rows);
    // each row's gaps' current widths, and the gap after which it is frozen
    let mut current = source.clone();
    let mut freeze = vec![usize::MAX; rows.len()];
    for _ in 0..max_sweeps {
        let grid: Vec<Vec<char>> = lines
            .iter()
            .zip(&needed)
            .map(|(l, &n)| if n { cols(&l.0) } else { Vec::new() })
            .collect();
        let here = |k: usize| {
            let r = rows[k].gaps.clone();
            (&gaps[r.clone()], &info[r])
        };
        // where each row's tokens are now, and where they'd go with the row respaced freely
        let now: Vec<Layout> = (0..rows.len())
            .map(|k| lay(&rows[k], here(k), &current[k], usize::MAX, None, &[]))
            .collect();
        let mut changed = loosen(&groups, &info, &now);
        // the columns where a token stays put with every gap of its line as its rule wants
        let fixed: Vec<Vec<bool>> = grid
            .iter()
            .enumerate()
            .map(|(j, g)| match of_line[j] {
                Some(k) if !g.is_empty() => {
                    let ruled = lay(&rows[k], here(k), &current[k], 0, None, &[]);
                    let mut f = vec![false; g.len()];
                    let first = rows[k].pad.chars().count();
                    let stay = std::iter::once((first, first))
                        .chain(now[k].cols.iter().copied().zip(ruled.cols.iter().copied()));
                    for (at, to) in stay {
                        if at == to && at < f.len() {
                            f[at] = true;
                        }
                    }
                    f
                }
                _ => vec![true; g.len()],
            })
            .collect();
        let near_of = |k: usize| -> Vec<Near> {
            near[k]
                .iter()
                .map(|&j| (grid[j].as_slice(), fixed[j].as_slice()))
                .collect()
        };
        let free: Vec<Layout> = (0..rows.len())
            .map(|k| lay(&rows[k], here(k), &current[k], 0, None, &near_of(k)))
            .collect();
        let cands = candidates(&rows, &info, &current, &now, &free, &near, &grid, &of_line);
        for k in 0..rows.len() {
            let below = cands[k]
                .iter()
                .map(|&c| c + 1)
                .filter(|&c| c <= freeze[k])
                .max()
                .unwrap_or(0);
            changed |= below != freeze[k];
            freeze[k] = below;
            let before: Vec<bool> = forced[rows[k].gaps.clone()].iter().map(Cell::get).collect();
            let l = lay(
                &rows[k],
                here(k),
                &source[k],
                below,
                Some(&forced[rows[k].gaps.clone()]),
                &near_of(k),
            );
            changed |= forced[rows[k].gaps.clone()]
                .iter()
                .zip(&before)
                .any(|(f, &b)| f.get() != b);
            if l.widths != current[k] {
                let (gs, inf) = here(k);
                lines[rows[k].line].0 = text_of(&rows[k], gs, inf, src, &l.widths);
                current[k] = l.widths;
                changed = true;
            }
        }
        if !changed {
            return true;
        }
    }
    for (k, r) in rows.iter().enumerate() {
        lines[r.line].0.clone_from(&original[k]);
    }
    false
}

/// A key's `:` gap: its index in `gaps`, its row, and its index among the row's gaps.
type Key = (usize, usize, usize);

/// The keys of each map or argument list whose first entry is on the line of its `[` or `(`
/// and some other entry on a later line: the first key, and the keys on later lines.
/// Re-indenting moves the later lines and not the first, so their keys may no longer line up
/// with the first.
fn key_groups(gaps: &[Gap], rows: &[Row]) -> Vec<(Key, Vec<Key>)> {
    let mut at = vec![None; gaps.len()];
    for (k, r) in rows.iter().enumerate() {
        for g in r.gaps.clone() {
            at[g] = Some((g, k, g - r.gaps.start));
        }
    }
    let mut by_list: std::collections::HashMap<usize, Vec<usize>> = Default::default();
    for (g, x) in gaps.iter().enumerate() {
        if let Some((list, ..)) = x.group {
            by_list.entry(list).or_default().push(g);
        }
    }
    let mut out = Vec::new();
    for keys in by_list.into_values() {
        let (Some((_, row, first)), Some(lead)) = (gaps[keys[0]].group, at[keys[0]]) else {
            continue;
        };
        let later: Vec<Key> = keys[1..]
            .iter()
            .filter(|&&g| gaps[g].group.is_some_and(|(.., r)| r > row))
            .filter_map(|&g| at[g])
            .collect();
        if first == row && !later.is_empty() {
            out.push((lead, later));
        }
    }
    out
}

/// Marks `loose` every key of a group whose first key's `:` lines up with no later key's `:`
/// in the current text (`now`), so no key of it keeps padding as alignment, rather than the
/// later keys staying lined up with each other and the first not. Whether anything newly
/// became loose.
fn loosen(groups: &[(Key, Vec<Key>)], info: &[GapInfo], now: &[Layout]) -> bool {
    let col = |&(_, k, i): &Key| now[k].cols[i];
    let mut changed = false;
    for (lead, later) in groups {
        if !info[lead.0].loose.get() && later.iter().all(|x| col(x) != col(lead)) {
            for (g, ..) in std::iter::once(lead).chain(later) {
                info[*g].loose.set(true);
            }
            changed = true;
        }
    }
    changed
}

/// For each row, the gaps it may be frozen after, judged from the current text alone: the
/// last run of spaces that lines up when the row is respaced freely (`free`), and each gap
/// before a `=`, `:` or `/` that respacing freely would move out of line with the same token
/// on a nearby line, when that line keeps it where it is: it doesn't move it, moves it
/// elsewhere, or is itself frozen at it. Lines whose tokens line up and would all move the
/// same way aren't frozen, so they move together.
#[allow(clippy::too_many_arguments)]
fn candidates(
    rows: &[Row],
    info: &[GapInfo],
    current: &[Vec<usize>],
    now: &[Layout],
    free: &[Layout],
    near: &[Vec<usize>],
    grid: &[Vec<char>],
    of_line: &[Option<usize>],
) -> Vec<Vec<usize>> {
    let mut out: Vec<Vec<usize>> = free
        .iter()
        .map(|f| f.anchor.into_iter().collect())
        .collect();
    // (row, gap) pairs frozen so far, and those waiting on another pair
    let mut queue: Vec<(usize, usize)> = Vec::new();
    let mut waiting: std::collections::HashMap<(usize, usize), Vec<(usize, usize)>> =
        std::collections::HashMap::new();
    let mut held: std::collections::HashSet<(usize, usize)> = std::collections::HashSet::new();
    for (k, r) in rows.iter().enumerate() {
        for g in 0..r.gaps.len() {
            let ch = info[r.gaps.start + g].ch;
            let (at, to) = (now[k].cols[g], free[k].cols[g]);
            if !matches!(ch, '=' | ':' | '/') || current[k][g] == 0 || at == to {
                continue;
            }
            for &j in &near[k] {
                if !aligned_at(&grid[j], at, ch) {
                    continue;
                }
                // the token lined up with it on line j, if that line may move it
                let other = of_line[j].and_then(|kj| {
                    let gj = now[kj].cols.binary_search(&at).ok()?;
                    (free[kj].cols[gj] != at).then_some((kj, gj, free[kj].cols[gj]))
                });
                match other {
                    Some((kj, gj, there)) if there == to => {
                        waiting.entry((kj, gj)).or_default().push((k, g));
                    }
                    _ => {
                        if held.insert((k, g)) {
                            queue.push((k, g));
                        }
                    }
                }
            }
        }
    }
    while let Some(p) = queue.pop() {
        out[p.0].push(p.1);
        for q in waiting.remove(&p).unwrap_or_default() {
            if held.insert(q) {
                queue.push(q);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use crate::format::{Outcome, Style, format};

    fn on() -> Style {
        Style {
            normalize_spacing: true,
            ..Style::default()
        }
    }

    /// Formatted with spacing on, checked idempotent.
    fn fmt(src: &str) -> String {
        let out = match format(src, &on()) {
            Outcome::Unchanged => src.to_string(),
            Outcome::Formatted(o) => o,
            Outcome::Skipped(why) => panic!("skipped: {why}"),
        };
        assert_eq!(
            format(&out, &on()),
            Outcome::Unchanged,
            "not idempotent: {out:?}"
        );
        out
    }

    /// Each case is (input, expected), as one file.
    fn check(cases: &[(&str, &str)]) {
        for (src, want) in cases {
            assert_eq!(fmt(&format!("{src}\n")), format!("{want}\n"), "{src}");
        }
    }

    #[test]
    fn commas_semicolons_parens_brackets() {
        check(&[
            ("f(a,b , c)", "f(a, b, c)"),
            ("f( a, b )", "f(a, b)"),
            ("def l = [ 1,2 ]", "def l = [1, 2]"),
            ("def m = [ : ]", "def m = [:]"),
            ("def t = [1, 2, ]", "def t = [1, 2, ]"),
            ("print(x) ;", "print(x);"),
            (
                "for (int i = 0 ;i < 3 ;i++) {}",
                "for (int i = 0; i < 3; i++) {}",
            ),
            ("for (;;) {}", "for (;;) {}"),
            ("while (x) ;", "while (x) ;"),
            ("String [] a = new String [3]", "String[] a = new String[3]"),
        ]);
    }

    #[test]
    fn operators() {
        check(&[
            ("x=a+b*c", "x = a + b * c"),
            ("x+=1", "x += 1"),
            ("def y=1", "def y = 1"),
            ("c = a?b:d", "c = a ? b : d"),
            ("e = a?:d", "e = a ?: d"),
            ("e = a??d", "e = a ?? d"),
            ("e ??=d", "e ??= d"),
            ("t = 2**3", "t = 2 ** 3"),
            ("x = a<=>b", "x = a <=> b"),
            ("x = a<b", "x = a < b"),
            ("ok = x  in  xs", "ok = x in xs"),
            ("k = z  as  String", "k = z as String"),
            ("i = x  instanceof  Y", "i = x instanceof Y"),
            ("def f(a=1) {}", "def f(a = 1) {}"),
            ("def lam = (a,b)->a+b", "def lam = (a, b) -> a + b"),
            ("xs.each{a,b->a}", "xs.each { a, b -> a }"),
            ("def c = {->1}", "def c = { -> 1 }"),
        ]);
    }

    #[test]
    fn unary_spread_member_access_and_ranges() {
        check(&[
            ("x = - y", "x = -y"),
            ("x = ! y", "x = !y"),
            ("i ++", "i++"),
            ("m = f( * args)", "m = f(*args)"),
            ("u = String :: valueOf", "u = String::valueOf"),
            ("c = (int) - y", "c = (int) -y"),
            // left as written
            ("s = (width) - 1", "s = (width) - 1"),
            ("s = (width) -1", "s = (width) -1"),
            ("s = (a.b) + c", "s = (a.b) + c"),
            ("n = list*.name", "n = list*.name"),
            ("o = p?.q", "o = p?.q"),
            ("p = foo.&bar", "p = foo.&bar"),
            ("r = 1..2", "r = 1..2"),
            ("r = 1 .. 2", "r = 1 .. 2"),
            ("s = 1..<n", "s = 1..<n"),
            ("x .y", "x .y"),
        ]);
    }

    #[test]
    fn colons_casts_generics_annotations() {
        check(&[
            ("def m = [a:1, b : 2]", "def m = [a: 1, b: 2]"),
            ("g(a:1, b :2)", "g(a: 1, b: 2)"),
            ("foo a:1", "foo a: 1"),
            ("lbl :\nfor (i in xs) {}", "lbl:\nfor (i in xs) {}"),
            (
                "switch (x) {\n    case 1 :\n        break\n    default :\n        break\n}",
                "switch (x) {\n    case 1:\n        break\n    default:\n        break\n}",
            ),
            ("def k = (String)z", "def k = (String) z"),
            ("List <String> v = []", "List<String> v = []"),
            (
                "Map<String,Integer> w = [:]",
                "Map<String, Integer> w = [:]",
            ),
            ("def zz = new Foo<Bar> ()", "def zz = new Foo<Bar>()"),
            ("class C< T > {}", "class C<T> {}"),
            ("def <T> T f() {}", "def <T> T f() {}"),
            ("@Ann (x=1)\ndef w() {}", "@Ann(x = 1)\ndef w() {}"),
        ]);
    }

    #[test]
    fn keywords_calls_and_braces() {
        check(&[
            ("if(x){y()}else{z()}", "if (x) { y() } else { z() }"),
            ("while(x) z()", "while (x) z()"),
            ("for(i in xs){}", "for (i in xs) {}"),
            ("switch(x){\n}", "switch (x) {\n}"),
            (
                "try{ a() }catch(E e){ b() }finally{ c() }",
                "try { a() } catch (E e) { b() } finally { c() }",
            ),
            ("synchronized(x) {}", "synchronized (x) {}"),
            // a map key spelled like a keyword is a key
            ("def m = [else:1, catch :2]", "def m = [else: 1, catch: 2]"),
            ("do { x() }while(y)", "do { x() } while (y)"),
            ("foo (x)", "foo(x)"),
            ("def a = foo (x)", "def a = foo(x)"),
            ("stage ('b') {\n}", "stage('b') {\n}"),
            (
                "def f2 ( String a , int b ){ return a }",
                "def f2(String a, int b) { return a }",
            ),
            ("f{ it }", "f { it }"),
            ("def  x  = 1", "def x = 1"),
            // a cast in parentheses before a parenthesized value isn't a call
            ("x = (byte[])  (y)", "x = (byte[]) (y)"),
            // template placeholders that happen to parse
            ("println {{bar}}", "println {{bar}}"),
            ("println ${bar}", "println ${bar}"),
            ("{includeTools}", "{includeTools}"),
        ]);
    }

    #[test]
    fn spacing_that_can_change_meaning_is_left_alone() {
        check(&[
            // to a reader, a command call with a negative argument
            ("a -b", "a -b"),
            ("println -1", "println -1"),
            // Groovy may read these as `foo((x).bar())` and `foo((x) + 1)`
            ("def a1 = foo (x).bar()", "def a1 = foo (x).bar()"),
            ("y = foo (x) + 1", "y = foo (x) + 1"),
            // a subscript, or a command call with a list
            ("a [1]", "a [1]"),
            ("ok = x !in y", "ok = x !in y"),
            ("ok = x  !in  y", "ok = x  !in  y"),
            // a generic type the grammar reads as `Kind < Path > []`
            ("y = x as Kind<Path>[]", "y = x as Kind<Path>[]"),
            // `b = 2 ->` parses differently from `b=2 ->`
            (
                "def c = { int a, int b=2 -> a+b }",
                "def c = { int a, int b=2 -> a + b }",
            ),
        ]);
    }

    #[test]
    fn strings_comments_and_multiline_tokens_are_untouched() {
        check(&[
            ("def s = \"a ${b+c}   d\"", "def s = \"a ${b+c}   d\""),
            ("f(a,b)// c", "f(a, b)// c"),
            ("f( /* x */a)", "f( /* x */a)"),
            (
                "def t = '''x  =  y\n  a  ,b'''  ,  q",
                "def t = '''x  =  y\n  a  ,b'''  ,  q",
            ),
            ("def s = '''a'''+'b'", "def s = '''a''' + 'b'"),
        ]);
    }

    #[test]
    fn alignment_is_kept() {
        let aligned = [
            // `=` columns
            "def x1   = 1\ndef yy22 = 2\n",
            // map keys and values
            "def m = [\n    name   : 'x',\n    version: '1',\n]\n",
            "def m = [\n    a:   1,\n    bb:  foo,\n]\n",
            // trailing comments
            "a()      // one\nbb(1)    // two\n",
            // Gradle dependency columns
            "dependencies {\n    compile     'a:b'\n    testCompile 'c:d'\n}\n",
            // the spacing before the last aligned column stays as it is
            "m[4]  == [ 4,  4,  3]\nm[10] == [10,  9,  8]\n",
            // a quoted key lined up with the next one's `:`
            "def m = [\n    'a'   : 1,\n    'bcde': 2,\n]\n",
            // a change would push the comment out of its column: the line stays
            "def fooAB(a,b) {2} // a\ndef fooABCDEFG = 1 // b\n",
            "Tt1  obj = new Tt1()  // a\nTtt2 obj = new Tt2()  // b\n",
            // a group lined up with a line that doesn't change stays as a whole
            "ff(a:1) // x\nff(b:2) // y\n\ng(c: 3) // z\n",
            // a single space lining up colons
            "def m = [\n    9 : 'a',\n    10: 'b',\n]\n",
            // keys aligned across nested values and a blank line
            "def m = [\n    a   : [\n        x: 1,\n    ],\n\n    bcd : [\n        y: 2,\n    ],\n]\n",
        ];
        for src in aligned {
            assert_eq!(fmt(src), src);
        }
        // a lone run isn't alignment
        assert_eq!(fmt("def z  = 3\n"), "def z = 3\n");
        // lines that change the same way keep their columns lined up: the comments move
        // together, since neither has a comment that stays to line up with
        assert_eq!(
            fmt("def fooAB(a,b) {2}   //-> case A\ndef fooAD(a,c) {2}   //-> case D\n"),
            "def fooAB(a, b) { 2 }   //-> case A\ndef fooAD(a, c) { 2 }   //-> case D\n"
        );
        // the same, where the last row's comment has more room (no comma): every row
        // changes, and the comments stay in one column
        assert_eq!(
            fmt("m = [\n    0 : 1, // a\n    1 : 1, // b\n    5 : 2  // c\n]\n"),
            "m = [\n    0: 1, // a\n    1: 1, // b\n    5: 2  // c\n]\n"
        );
        // a change before an aligned comment keeps the comment's column
        assert_eq!(
            fmt("foo(a,b)    // one\nbar(c, d)   // two\n"),
            "foo(a, b)   // one\nbar(c, d)   // two\n"
        );
        // runs that only line up with each other as they change still settle, idempotently
        // (`fmt` checks): from an openboxes map whose keys were half aligned
        fmt(
            "def m = [\n    productCode  : a,\n    productName  : a,\n    displayName : a,\n    qtyOrderedNotShipped : a,\n    orderNumber  : a,\n    supplierLocation  : a,\n    shipmentNumber  : a,\n    shipDate  : a,\n    shipmentType  : a\n]\n",
        );
        // each run is judged on its own: the `=` column stays, the run after it goes
        assert_eq!(fmt("x  = 1\nyy = 2\nz  =  3\n"), "x  = 1\nyy = 2\nz  = 3\n");
    }

    #[test]
    fn keys_lined_up_with_a_first_key_on_the_bracket_line() {
        // re-indenting moves the later keys out of the first key's column: none stays padded
        // (issue #123, from a skill definition's map)
        check(&[
            (
                "foo([projectId  : 1,\n     subjectId  : 2,\n     description: 3])",
                "foo([projectId: 1,\n    subjectId: 2,\n    description: 3])",
            ),
            (
                "x = [projectId  : 1,\n     subjectId  : 2,\n     description: 3]",
                "x = [projectId: 1,\n    subjectId: 2,\n    description: 3]",
            ),
            // an unpadded first key the later keys don't line up with
            (
                "foo([description: 3,\n     subjectId  : 2,\n     projectId  : 1])",
                "foo([description: 3,\n    subjectId: 2,\n    projectId: 1])",
            ),
        ]);
        // the first key still lines up after re-indenting: the group stays aligned
        let kept = "foo(projectId  : 1,\n    subjectId  : 2,\n    description: 3)\n";
        assert_eq!(fmt(kept), kept);
        // maps on one line each, lined up across lines, aren't a group of their own
        let table = "x = [\n    [a  : 1, bb : 2],\n    [ccc: 3, d  : 4],\n]\n";
        assert_eq!(fmt(table), table);
    }

    #[test]
    fn colons_in_one_column_by_coincidence_are_not_alignment() {
        // the same key with one space each lines up only because the keys are the same length
        assert_eq!(
            fmt("f(\n    access :1,\n    access :2,\n)\n"),
            "f(\n    access: 1,\n    access: 2,\n)\n"
        );
        // nor over the same key a column later, with no space
        assert_eq!(
            fmt("x = [\n    [p: 'ab', access :1],\n    [p: 'abc', access:2],\n]\n"),
            "x = [\n    [p: 'ab', access: 1],\n    [p: 'abc', access: 2],\n]\n"
        );
        // reduced from streamaserver/streama's application.groovy, where a row was left half
        // respaced against a row that then changed, and a second run changed it again: every
        // row ends up the same way (`fmt` checks a second pass changes nothing)
        let rows = "x = [\n  [pattern:'/userActivity/**',  access :['A']],\n  [pattern:'/monitoring/**',  access :['A']],\n  [pattern:'/**/favicon.ico', access :['B']],\n  [pattern:'/api/currentUser',  access :['B']],\n  [pattern:'/api/v1/dash/**',  access :['C']]\n]\n";
        assert_eq!(
            fmt(rows),
            "x = [\n    [pattern: '/userActivity/**', access: ['A']],\n    [pattern: '/monitoring/**', access: ['A']],\n    [pattern: '/**/favicon.ico', access: ['B']],\n    [pattern: '/api/currentUser', access: ['B']],\n    [pattern: '/api/v1/dash/**', access: ['C']]\n]\n"
        );
        // a key padded to line its colon up with a longer one's is alignment
        let padded = "def m = [\n    id  : 1,\n    name: 2,\n    nam : 3,\n]\n";
        assert_eq!(fmt(padded), padded);
    }

    #[test]
    fn spock_tables_and_where_blocks_are_untouched() {
        let src = "def 'f'() {\n    expect:\n    a == b\n    where:\n    a  |b\n    1  |2\n    x << [1,2]\n    c           ; d\n}\n";
        assert_eq!(fmt(src), src);
        // outside `where:`, `|` and `||` are operators like any other
        assert_eq!(
            fmt("def f() {\n    xs.findAll{a||b}\n}\n"),
            "def f() {\n    xs.findAll { a || b }\n}\n"
        );
        // before `where:` the block is formatted as usual
        assert_eq!(
            fmt("def 'f'() {\n    expect:\n    f(a,b)\n    where:\n    a|b\n}\n"),
            "def 'f'() {\n    expect:\n    f(a, b)\n    where:\n    a|b\n}\n"
        );
    }

    #[test]
    fn tabs_between_tokens_count_as_spaces() {
        check(&[
            ("def x\t= 1", "def x = 1"),
            ("foo(a,\tb)", "foo(a, b)"),
            ("if (x)\t{ }", "if (x) { }"),
            ("def a =\t1", "def a = 1"),
            ("def a =\t\t1", "def a = 1"),
            ("def a = \t1", "def a = 1"),
            ("foo(a\t,b)", "foo(a, b)"),
            ("x\t=\t[1,\t2]", "x = [1, 2]"),
        ]);
    }

    #[test]
    fn tabs_that_are_not_spacing_between_tokens_are_kept() {
        check(&[
            // indentation is the indenter's, not this pass's
            ("if (x) {\n\tfoo(a,\tb)\n}", "if (x) {\n    foo(a, b)\n}"),
            // strings, GStrings, slashy and multiline strings, comments
            ("def s = 'a\t\tb'", "def s = 'a\t\tb'"),
            ("def s = \"a\t${b}\tc\"", "def s = \"a\t${b}\tc\""),
            ("def r = /a\t\tb/", "def r = /a\t\tb/"),
            ("def t = '''a\t,\tb\n\tc'''", "def t = '''a\t,\tb\n\tc'''"),
            ("// a\t,\tb", "// a\t,\tb"),
            ("/* a\t,\tb */ f(x)", "/* a\t,\tb */ f(x)"),
            // gaps left as written: before a comment, member access
            ("f(a)\t// c", "f(a)\t// c"),
            ("a\t.b()", "a\t.b()"),
        ]);
    }

    #[test]
    fn tabs_reach_tab_stops() {
        // two tabs after `a` and one after `aa` only look alike a column per tab
        check(&[("x = a\t\t+ b\ny = aa\t+ bb", "x = a + b\ny = aa + bb")]);
        // tabs that line up at a tab stop are alignment, kept as spaces
        check(&[("a\t= 1\nbbbbb\t= 2", "a       = 1\nbbbbb   = 2")]);
        // tab stops are those of the line as written, before it is re-indented
        check(&[(
            "class A {\n\tdef foo\t= 1\n\tdef b\t\t= 2 // x\n\tdef c =\t3\t// y\n}",
            "class A {\n    def foo = 1\n    def b = 2 // x\n    def c = 3\t// y\n}",
        )]);
        // with `use_tabs`, a tab is `indent` columns wide
        let tabs = Style {
            use_tabs: true,
            ..on()
        };
        for (src, want) in [
            ("x = a\t\t+ b\ny = aa\t+ bb\n", "x = a + b\ny = aa + bb\n"),
            ("a\t= 1\nbbb\t= 2\n", "a   = 1\nbbb = 2\n"),
        ] {
            let out = match format(src, &tabs) {
                Outcome::Formatted(o) => o,
                o => panic!("{src:?}: {o:?}"),
            };
            assert_eq!(out, want, "{src:?}");
            assert_eq!(format(&out, &tabs), Outcome::Unchanged, "{out:?}");
        }
    }

    #[test]
    fn spock_tables_with_tabs_are_untouched() {
        let src = "def 'f'() {\n    expect:\n    f(a)\n    where:\n    a\t|\tb\n    1\t|\t2\n}\n";
        assert_eq!(fmt(src), src);
    }

    #[test]
    fn sweeps_that_do_not_settle_leave_the_lines_as_they_were() {
        // any change takes two sweeps: one to make it, one to see nothing else moves
        let src = "f(a,b)\n";
        let tree = crate::parse(src);
        let mut lines = vec![("f(a,b)".to_string(), "\n")];
        let bodies = [Some((0, 0))];
        assert!(!super::respace_capped(
            src, &tree, &mut lines, &bodies, 8, 1
        ));
        assert_eq!(lines[0].0, "f(a,b)");
        assert!(super::respace_capped(src, &tree, &mut lines, &bodies, 8, 2));
        assert_eq!(lines[0].0, "f(a, b)");
    }

    #[test]
    fn long_lines_and_many_aligned_runs_stay_linear() {
        use crate::scaling::assert_scales_up_to;
        // `runs` assignments on a line, each run of spaces lining up with the line above
        let row = |runs: usize, pad: usize| {
            let r: String = (0..runs)
                .map(|i| format!("v{i}{}  = {i}; ", "x".repeat(pad)))
                .collect();
            r.trim_end().to_string() + "\n"
        };
        // rows whose runs all line up (kept), then rows that line up only here and there
        // (sweeps settle: `fmt` checks a second pass changes nothing)
        let rows = |rows: usize, runs: usize| {
            let aligned = row(runs, 0).repeat(rows);
            assert_eq!(fmt(&aligned), aligned);
            let ragged: String = (0..rows).map(|i| row(runs, i % 3)).collect();
            fmt(&ragged);
        };
        // more rows: linear, up to about 10 MB, the largest file formatted. From 2,000 rows,
        // where a pass over the whole file per row is a fair part of the cost, not from the
        // size that first costs `MIN_COST`, where it hides behind respacing the rows
        assert_scales_up_to("rows of aligned runs", |n| rows(n, 10), 2_000, 80_000, 4, 8);
        // longer rows: alignment is looked up by column, and walking each line from its start
        // per lookup was quadratic in the line, times the sweeps. A line over `MAX_LINE`
        // keeps its spacing, so a row can't grow past 64 runs: the calls repeat instead
        assert_scales_up_to("runs per row", |n| rows(20, n), 4, 64, 4, 8);
        // a line over the limit: left as re-indented, in time linear in its length
        let long = |n: usize| {
            let long = format!("x = [{}a:b]\n", "a:b,".repeat(n));
            assert_eq!(fmt(&long), long);
        };
        assert_scales_up_to("a line over the limit", long, 1_000, 2_000_000, 4, 8);
    }

    #[test]
    fn off_by_default() {
        let src = "if(x){\n    foo (a,b)\n}\n";
        assert_eq!(format(src, &Style::default()), Outcome::Unchanged);
    }
}
