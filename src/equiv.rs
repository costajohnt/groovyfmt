//! The safety checks behind every edit: formatting, wrapping, `--lines` and `--fix` keep
//! every token and the shape of the parse tree, outside the ranges an edit rewrites.

use crate::kind;
use std::ops::Range;
use tree_sitter::{Node, Tree, TreeCursor};

/// A node's kind, field in its parent and depth, in document order (see `shape`).
pub type Shape = Vec<(u16, Option<u16>, usize)>;

/// Whether `n` lies within one of `skip`.
fn skipped(n: Node, skip: &[Range<usize>]) -> bool {
    skip.iter()
        .any(|r| r.start <= n.start_byte() && n.end_byte() <= r.end)
}

/// Leaf tokens outside `skip`, as (kind, text). With `trim_comments`, comments are compared
/// without trailing whitespace, since stripping it from a line comment is a legitimate
/// formatting change; any other leaf, string fragments included, must match exactly.
pub fn tokens<'a>(
    src: &'a str,
    tree: &Tree,
    skip: &[Range<usize>],
    trim_comments: bool,
) -> Vec<(u16, &'a str)> {
    let mut v = Vec::new();
    crate::preorder(tree.root_node(), |n| {
        if skipped(n, skip) {
            return false;
        }
        if n.child_count() == 0 {
            let t = crate::text(n, src);
            let trim = trim_comments && kind::is(n, kind::COMMENT);
            v.push((n.kind_id(), if trim { t.trim_end() } else { t }));
        }
        true
    });
    v
}

/// Whether two texts have the same leaf tokens, comments aside from the whitespace they end in:
/// `tokens(a, a_tree, &[], true) == tokens(b, b_tree, &[], true)`, read side by side.
fn same_tokens((a, a_tree): (&str, &Tree), (b, b_tree): (&str, &Tree)) -> bool {
    let token = |n: Node, src| {
        let t = crate::text(n, src);
        let comment = kind::is(n, kind::COMMENT);
        (n.kind_id(), if comment { t.trim_end() } else { t })
    };
    let (mut x, mut y) = (Leaves::new(a_tree), Leaves::new(b_tree));
    loop {
        match (x.next(), y.next()) {
            (None, None) => return true,
            (Some(m), Some(n)) if token(m, a) == token(n, b) => {}
            _ => return false,
        }
    }
}

/// The leaves of a tree, in document order.
struct Leaves<'t> {
    cursor: TreeCursor<'t>,
    /// The cursor is at the last leaf returned (`Some(true)`), at the root before the first
    /// (`Some(false)`), or past the end
    at: Option<bool>,
}

impl<'t> Leaves<'t> {
    fn new(tree: &'t Tree) -> Leaves<'t> {
        Leaves {
            cursor: tree.walk(),
            at: Some(false),
        }
    }
}

impl<'t> Iterator for Leaves<'t> {
    type Item = Node<'t>;

    fn next(&mut self) -> Option<Node<'t>> {
        if self.at? {
            while !self.cursor.goto_next_sibling() {
                if !self.cursor.goto_parent() {
                    self.at = None;
                    return None;
                }
            }
        }
        while self.cursor.goto_first_child() {}
        self.at = Some(true);
        Some(self.cursor.node())
    }
}

/// Visit each node outside `skip` as (kind, field, depth) in document order, until `f`
/// returns false. The depths fix the tree's structure, so two trees with equal shapes have
/// the same nodes, nested the same way, in the same roles. Spacing can keep the tokens and
/// still change the parse (`a [1]`).
fn each(tree: &Tree, skip: &[Range<usize>], mut f: impl FnMut((u16, Option<u16>, usize)) -> bool) {
    let mut c = tree.walk();
    let mut depth = 0;
    loop {
        let n = c.node();
        let out = skipped(n, skip);
        if !out && !f((n.kind_id(), c.field_id().map(|id| id.get()), depth)) {
            return;
        }
        if !out && c.goto_first_child() {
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

/// Every node outside `skip`, named or not, as (kind, field, depth) in document order.
pub fn shape(tree: &Tree, skip: &[Range<usize>]) -> Shape {
    let mut v = Vec::new();
    each(tree, skip, |x| {
        v.push(x);
        true
    });
    v
}

/// Whether `t` parsed cleanly to `want`, a whole-tree `shape`, without building its own.
pub fn has_shape(t: &Tree, want: &[(u16, Option<u16>, usize)]) -> bool {
    let mut i = 0;
    let mut same = !t.root_node().has_error();
    if same {
        each(t, &[], |x| {
            same = want.get(i) == Some(&x);
            i += 1;
            same
        });
    }
    same && i == want.len()
}

/// The characters of `s` that aren't whitespace: equal for two texts that differ only in it.
pub fn non_whitespace(s: &str) -> impl Iterator<Item = char> + '_ {
    s.chars().filter(|c| !c.is_whitespace())
}

/// Whether `out` (parsed as `out_tree`) is `src` (parsed as `tree`) with only whitespace
/// changed: it parses, and has the same tokens and, with `same_shape`, the same tree.
pub fn whitespace_only(
    (src, tree): (&str, &Tree),
    (out, out_tree): (&str, &Tree),
    same_shape: bool,
) -> bool {
    !out_tree.root_node().has_error()
        && same_tokens((src, tree), (out, out_tree))
        && (!same_shape || shape(tree, &[]) == shape(out_tree, &[]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The side-by-side comparison answers as comparing the two lists of tokens does.
    #[test]
    fn same_tokens_is_the_lists_compared() {
        let texts = [
            "",
            "\n",
            "a",
            "a b",
            "a b\n",
            "a( b )",
            "a(b) // c",
            "a(b) // c  \n",
            "a(b) // d",
            "a(b) /* c */",
            "a(b)\nc",
            "def x = 'a'",
            "def x = 'a '",
            "def x = \"a${b}\"",
            "class A { int x; def f() { [1, 2] } }",
            "class A {\n    int x\n    def f() { [1, 2] }\n}",
            "class A {\n  int x\n  def f() {\n    [1, 2]\n  }\n}",
        ];
        for a in texts {
            for b in texts {
                let (x, y) = (crate::parse(a), crate::parse(b));
                assert_eq!(
                    same_tokens((a, &x), (b, &y)),
                    tokens(a, &x, &[], true) == tokens(b, &y, &[], true),
                    "{a:?} {b:?}"
                );
            }
        }
    }
}
