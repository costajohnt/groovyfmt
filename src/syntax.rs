//! Where a file failed to parse, as messages. They say what groovyfmt could not parse, never
//! that the code is invalid Groovy: the grammar is not the compiler, and about 0.5% of valid
//! files fail to parse. A few constructs that parse are also reported because Groovy 2.4, 3
//! and 4 all reject them (`rejected`).

use crate::Locator;
use crate::text;
use std::ops::Range;
use tree_sitter::{Node, Tree};

/// Places reported per file; the rest are only counted.
pub const MAX_REPORTED: usize = 10;

#[derive(Debug, PartialEq)]
pub struct SyntaxError {
    pub line: usize, // 1-based
    pub col: usize,  // 1-based, in characters
    /// Where the reported token ends (where it starts, for a missing one).
    pub end_line: usize,
    pub end_col: usize,
    pub message: String,
}

/// `errors` for source text, and the places that parse but that Groovy 2.4, 3 and 4 all
/// reject (`rejected`).
pub fn check(src: &str) -> (Vec<SyntaxError>, usize) {
    let tree = crate::parse(src);
    let (mut found, mut total) = errors(src, &tree);
    let mut extra = rejected(src, &tree);
    total += extra.len();
    extra.sort_by_key(|(range, _)| range.start);
    extra.truncate(MAX_REPORTED);
    found.extend(extra.into_iter().map(|(range, message)| {
        let (line, col) = position(src, byte_point(src, range.start));
        let (end_line, end_col) = position(src, byte_point(src, range.end));
        SyntaxError {
            line,
            col,
            end_line,
            end_col,
            message,
        }
    }));
    found.sort_by_key(|e| (e.line, e.col));
    found.truncate(MAX_REPORTED);
    (found, total)
}

/// What the grammar takes leniently and Groovy 2.4, 3 and 4 reject: a shebang after the first
/// line, as after a license comment (only the top level holds one); a second `package`
/// statement; a `$` in a double-quoted string that starts no name or `${`, as in `$(` or
/// `$[`; a backslash in a quoted string that starts no escape, `'a\d+'`; a label on a
/// `return`'s line, which is a command call as its value, `return readJSON text: x`; a line
/// ending in `A.<T>` (`split_type_arguments`). All but the
/// first two are found from the text, so a file without them costs no walk of the tree. Each
/// is a byte range and a message, in no particular order.
// ponytail: a primitive type name as a variable's name (`{ char -> }`) is rejected by Groovy
// too, but where the grammar misreads a valid declaration the name lands on `int` or `boolean`,
// so checking it reported valid files.
fn rejected(src: &str, tree: &Tree) -> Vec<(Range<usize>, String)> {
    let root = tree.root_node();
    let mut out = Vec::new();
    let mut c = root.walk();
    let mut packages = 0;
    for n in root.children(&mut c) {
        if n.kind() == "shebang" && n.start_position().row > 0 {
            out.push(at(n, "a shebang (`#!`) must be on the file's first line"));
        }
        if n.kind() == "package_declaration" {
            packages += 1;
            if packages > 1 {
                out.push(at(n, "a file has at most one `package` statement"));
            }
        }
    }
    // A `$` in a double-quoted string that starts no name or `${`: `"$(x)"`, `"$[x]"`, `"a$"`.
    let mut nodes = Locator::new(root);
    let mut strings = GStrings::default();
    for (i, _) in src.match_indices('$') {
        let escaped = src[..i].bytes().rev().take_while(|&b| b == b'\\').count() % 2 == 1;
        let next = src[i + 1..].chars().next();
        if escaped
            || next.is_some_and(|c| c == '{' || c == '_' || c.is_alphabetic())
            || !strings.text_at(src, i, nodes.at(i))
        {
            continue;
        }
        let message = if next == Some('(') {
            "`$(` in a double-quoted string: write `${...}`, or `\\$` for a dollar sign".into()
        } else {
            "`$` in a double-quoted string must start a name or `${...}`: write `\\$` for a dollar sign"
                .into()
        };
        out.push((i..i + 1 + usize::from(next == Some('(')), message));
    }
    // A backslash in a quoted string that starts no escape: `'a\d+'` (a slashy string,
    // `/a\d+/`, takes it).
    let mut after_escape = 0;
    let mut nodes = Locator::new(root);
    let mut strings = GStrings::default();
    for (i, _) in src.match_indices('\\') {
        if i < after_escape {
            continue;
        }
        let rest = &src[i + 1..];
        let Some(c) = rest.chars().next() else { break };
        after_escape = i + 1 + c.len_utf8();
        let valid = match c {
            'b' | 't' | 'n' | 'f' | 'r' | 's' | '"' | '\'' | '\\' | '$' | '\n' | '\r' => true,
            '0'..='7' => true,
            'u' => {
                let hex = rest.trim_start_matches('u');
                hex.len() >= 4 && hex.as_bytes()[..4].iter().all(u8::is_ascii_hexdigit)
            }
            _ => false,
        };
        if valid {
            continue;
        }
        let quoted = nodes.at(i).next().is_some_and(|n| {
            n.kind() == "string_literal" && src[n.start_byte()..].starts_with('\'')
        }) || strings.text_at(src, i, nodes.at(i));
        if quoted {
            out.push((
                i..after_escape,
                format!(
                    "`\\{c}` is not an escape in a quoted string: write `\\\\{c}`, or use a slashy string"
                ),
            ));
        }
    }
    let mut nodes = Locator::new(root);
    for (i, _) in src.match_indices("return") {
        let mut up = nodes.at(i);
        let Some(r) = up
            .next()
            .filter(|n| n.kind() == "return")
            .and_then(|_| up.next())
            .filter(|r| r.kind() == "return_statement")
        else {
            continue;
        };
        // Only a label: a name argument (`return foo x`) is rejected too, but where the grammar
        // misreads a valid value (`return pipeline { }`, `return y.new X()`) a statement
        // follows the same way.
        let next = up.next().and_then(|p| p.first_child_for_byte(r.end_byte()));
        if let Some(next) = next.filter(|n| {
            n.kind() == "labeled_statement"
                && n.start_position().row == r.end_position().row
                && !src[r.start_byte()..n.start_byte()]
                    .trim_end()
                    .ends_with(';')
        }) {
            out.push(at(
                next,
                "a `return` value can't be a command call: put its arguments in parentheses",
            ));
        }
    }
    // A dotted name as a map key or named argument, `[a: 1, b.c: 2]` (#230): Groovy takes a
    // name, a literal or a parenthesized expression there. Found from the `:`s.
    let mut nodes = Locator::new(root);
    for (i, _) in src.match_indices(':') {
        let mut up = nodes.at(i);
        if let Some(key) = up
            .next()
            .filter(|n| n.kind() == ":")
            .and_then(|_| up.next())
            .filter(|e| matches!(e.kind(), "map_entry" | "named_argument"))
            .and_then(|e| e.child_by_field_name("key"))
            .filter(|k| k.kind() == "field_access" && k.end_byte() <= i)
        {
            out.push(at(
                key,
                "a dotted map key must be quoted or in parentheses: `'a.b': x` or `(a.b): x`",
            ));
        }
    }
    for t in split_type_arguments(src, root) {
        out.push(at(
            t,
            "a `.<Type>` must have its name on the same line, `A.<T>name`: the line ends after the type arguments",
        ));
    }
    // A method declared in a closure or block, `{ def f(n) { n } }` (#235): only a script's
    // top level or a class body holds one. Not when the declaration reads as a command
    // call: Groovy 3 and 4 take `foo bar() { }`, `a.B f() { }`, `List<X> f() { }` and
    // `X[] f() { }` so. Not in a file that failed to parse, whose methods can land anywhere.
    // ponytail: a method or constructor's own body is left out too, since the grammar puts
    // valid methods there (an enum constant with arguments and a body read as a constructor, a
    // nested `private static record R(...) { }` read as a method named R); method in method
    // goes unreported until the grammar reads those.
    if root.has_error() {
        return out;
    }
    let in_block = |p: Node, owner: Option<Node>| match p.kind() {
        "closure" => true,
        "block" => owner
            .is_some_and(|o| !matches!(o.kind(), "method_declaration" | "constructor_declaration")),
        _ => false,
    };
    // Found from the `{`s that open a method's body, which costs less than a walk of the tree.
    let mut nodes = Locator::new(root);
    for (i, _) in src.match_indices('{') {
        if !declaration_before(src, i) {
            continue;
        }
        let mut up = nodes.at(i);
        let Some(n) = up
            .next()
            .filter(|b| b.kind() == "{")
            .and_then(|_| up.next())
            .filter(|b| b.kind() == "block")
            .and_then(|_| up.next())
            .filter(|m| m.kind() == "method_declaration")
        else {
            continue;
        };
        if up.next().is_some_and(|p| in_block(p, up.next()))
            && n.child_by_field_name("return_type").is_none_or(|t| {
                let name = text(t, src);
                t.kind() == "type_identifier"
                    && (name.starts_with(|c: char| c.is_uppercase())
                        || matches!(
                            name,
                            "void"
                                | "boolean"
                                | "byte"
                                | "char"
                                | "short"
                                | "int"
                                | "long"
                                | "float"
                                | "double"
                        ))
            })
        {
            out.push(at(
                n,
                "a method can't be declared in a closure or block: declare it at the top level or in a class, or assign a closure",
            ));
        }
    }
    out
}

/// Type arguments after a dot whose name is on a later line, a line ending in
/// `LibraryType.<LIBRARY_TYPE>` (#241): Groovy 2.4, 3 and 4 reject it (3 and 4 take
/// `A.<T>name` on one line), while the grammar takes the next line's first name as the
/// field, joining the lines. The formatter skips such a file. Found from the `>`s.
pub(crate) fn split_type_arguments<'a>(src: &str, root: Node<'a>) -> Vec<Node<'a>> {
    let mut nodes = Locator::new(root);
    // The name after such a `>` is on a later line. After most of a file's `>`s, the ones of
    // `->` and comparisons, there is code on the same line, and those cost no lookup.
    let ends_line = |i: usize| {
        let next = src[i + 1..].trim_start_matches([' ', '\t']).bytes().next();
        !src[..i].ends_with('-')
            && next.is_none_or(|b| !b.is_ascii_graphic() || b"/\\".contains(&b))
    };
    src.match_indices('>')
        .filter(|(i, _)| ends_line(*i))
        .filter_map(|(i, _)| {
            let mut up = nodes.at(i);
            up.next().filter(|n| n.kind() == ">")?;
            let t = up.next().filter(|t| t.kind() == "type_arguments")?;
            up.next()
                .filter(|f| f.kind() == "field_access")?
                .child_by_field_name("field")
                .filter(|f| f.start_position().row > t.end_position().row)
                .map(|_| t)
        })
        .collect()
}

/// Whether the text before the `{` at `i` reads `word name(...)`, as a method declaration's
/// does (`def f(n)`, `String g()`), so a call's `f(x) {` costs no lookup in the tree.
// ponytail: parentheses in a parameter's default string, and a `throws` clause, hide a method.
fn declaration_before(src: &str, i: usize) -> bool {
    let b = src[..i].trim_end().as_bytes();
    if b.last() != Some(&b')') {
        return false;
    }
    // a parameter list is short: looking further back for its `(` only costs time
    let from = b.len().saturating_sub(4096);
    let mut depth = 0;
    let Some(open) = b[from..].iter().rposition(|&c| {
        depth += match c {
            b')' => 1,
            b'(' => -1,
            _ => 0,
        };
        depth == 0
    }) else {
        return false;
    };
    let open = from + open;
    let word = |c: &u8| c.is_ascii_alphanumeric() || *c == b'_' || *c == b'$';
    let before = src[..open].trim_end_matches([' ', '\t']).as_bytes();
    let name = before.iter().rev().take_while(|c| word(c)).count();
    let rest = &before[..before.len() - name];
    let kept = rest.trim_ascii_end();
    name > 0
        && kept.len() < rest.len()
        && kept
            .last()
            .is_some_and(|c| word(c) || matches!(c, b'>' | b']'))
}

fn at(n: Node, message: &str) -> (Range<usize>, String) {
    (n.byte_range(), message.into())
}

/// Whether a position is in the text of a double-quoted string, asked at rising positions.
/// Not after an unclosed `${` in it: where the grammar takes a `${` for text
/// (`"""{"a": "${f('$.x')}"}"""`, after a `"` in a triple-quoted string) its code is text too.
#[derive(Default)]
struct GStrings {
    scanned: usize,       // up to where the two below are known
    open: Option<usize>,  // the last `${`
    close: Option<usize>, // the last `}`
}

impl GStrings {
    /// `up`: the nodes at `i`, the smallest first.
    fn text_at<'a>(&mut self, src: &str, i: usize, mut up: impl Iterator<Item = Node<'a>>) -> bool {
        let new = &src[self.scanned..i];
        self.open = new.rfind("${").map(|o| self.scanned + o).or(self.open);
        self.close = new.rfind('}').map(|o| self.scanned + o).or(self.close);
        self.scanned = i;
        up.next().is_some_and(|n| n.kind() == "string_fragment")
            && up.next().is_some_and(|s| {
                s.kind() == "string_literal"
                    && src[s.start_byte()..].starts_with('"')
                    && self
                        .open
                        .is_none_or(|o| o < s.start_byte() || self.close > Some(o))
            })
    }
}

/// The tree-sitter point of byte `i`.
fn byte_point(src: &str, i: usize) -> tree_sitter::Point {
    let before = &src[..i];
    let row = before.matches('\n').count();
    let column = i - before.rfind('\n').map_or(0, |n| n + 1);
    tree_sitter::Point { row, column }
}

/// A tree-sitter point as a 1-based line and column; tree-sitter columns count bytes, these
/// count characters, as lint does.
fn position(src: &str, p: tree_sitter::Point) -> (usize, usize) {
    let line = src.split('\n').nth(p.row).unwrap_or("");
    let col = line
        .get(..p.column)
        .map_or(p.column, |prefix| crate::chars_before(prefix, p.row));
    (p.row + 1, col + 1)
}

/// The message for a file that took more steps to parse than its size allows.
pub const GAVE_UP: &str = "too much work for a file of its size, as thousands of chained casts, lambdas or nested calls can be";

/// The places in `tree` that did not parse, in document order: the first `MAX_REPORTED`,
/// and how many there are in all. Nothing inside an ERROR node is reported again.
pub fn errors(src: &str, tree: &Tree) -> (Vec<SyntaxError>, usize) {
    if crate::gave_up(src, tree) {
        let start = SyntaxError {
            line: 1,
            col: 1,
            end_line: 1,
            end_col: 1,
            message: GAVE_UP.into(),
        };
        return (vec![start], 1);
    }
    let (mut found, mut total) = (Vec::new(), 0);
    crate::preorder(tree.root_node(), |n| {
        if n.is_error() || n.is_missing() {
            total += 1;
            if found.len() < MAX_REPORTED {
                found.push(describe(src, n));
            }
            return false;
        }
        n.has_error()
    });
    (found, total)
}

fn describe(src: &str, n: Node) -> SyntaxError {
    let context = enclosing(n);
    let (at, message) = if n.is_missing() {
        (n, missing(src, n, &context))
    } else {
        unexpected(src, n, &context)
    };
    let pos = |p| position(src, p);
    let (line, col) = pos(at.start_position());
    // an unparsed run can span many lines; only its first token is pointed at
    let end = if at.is_error() {
        at.start_position()
    } else {
        at.end_position()
    };
    let (end_line, end_col) = pos(end);
    SyntaxError {
        line,
        col,
        end_line,
        end_col,
        message,
    }
}

/// `expected `)`` for a MISSING node, naming the bracket it would close when there is one.
fn missing(src: &str, n: Node, context: &str) -> String {
    let kind = n.kind();
    let what = if n.is_named() {
        words(kind).to_string()
    } else {
        format!("`{kind}`")
    };
    let opener = match kind {
        "}" => Some("{"),
        ")" => Some("("),
        "]" => Some("["),
        _ => None,
    };
    // the nearest earlier sibling opening what this would have closed
    let mut s = n.prev_sibling();
    while let (Some(o), Some(open)) = (s, opener) {
        if o.kind() == open || (open == "{" && o.kind() == "${") {
            let line = o.start_position().row + 1;
            return format!(
                "expected {what} to close the `{}` on line {line}",
                text(o, src)
            );
        }
        s = o.prev_sibling();
    }
    format!("expected {what} {context}")
}

/// For an ERROR node: an unmatched bracket inside it if there is one, since that is usually
/// the cause, else its first token.
fn unexpected<'t>(src: &str, n: Node<'t>, context: &str) -> (Node<'t>, String) {
    let mut leaves = Vec::new();
    crate::preorder(n, |x| {
        if x.child_count() == 0 && x.end_byte() > x.start_byte() {
            leaves.push(x);
        }
        true
    });
    let mut open: Vec<Node> = Vec::new();
    for &l in &leaves {
        let close = match l.kind() {
            "{" | "${" | "(" | "[" | "?[" => {
                open.push(l);
                continue;
            }
            "}" => "{",
            ")" => "(",
            "]" => "[",
            _ => continue,
        };
        match open.pop() {
            Some(o) if o.kind().ends_with(close) => {}
            Some(o) => {
                let line = o.start_position().row + 1;
                return (
                    l,
                    format!(
                        "unexpected `{}`: the `{}` on line {line} is not closed",
                        l.kind(),
                        o.kind()
                    ),
                );
            }
            None => return (l, format!("unexpected `{}` {context}", l.kind())),
        }
    }
    if let Some(o) = open.pop() {
        return (o, format!("`{}` is never closed {context}", o.kind()));
    }
    match leaves.first() {
        Some(&l) => {
            let from = &src[l.start_byte()..n.end_byte().max(l.end_byte())];
            (l, format!("unexpected {} {context}", snippet(from)))
        }
        None if n.end_byte() >= src.len() => (n, format!("unexpected end of file {context}")),
        None => (n, format!("unexpected input {context}")),
    }
}

/// The first line of `t`, at most 30 characters, in backticks, with `…` when cut short.
/// The caller escapes it.
fn snippet(t: &str) -> String {
    let line = t.lines().next().unwrap_or("").trim_end();
    let mut s: String = line.chars().take(30).collect();
    if s.len() < t.trim_end().len() {
        s.push('…');
    }
    format!("`{s}`")
}

/// Where a node sits, in words: its nearest ancestor that is not itself an error.
fn enclosing(n: Node) -> String {
    let mut p = n.parent();
    while let Some(a) = p.filter(|a| a.is_error()) {
        p = a.parent();
    }
    match p.map_or("source_file", |a| a.kind()) {
        "source_file" => "at the top level".into(),
        k => {
            let w = words(k);
            let article = if w.starts_with(['a', 'e', 'i', 'o', 'u']) {
                "an"
            } else {
                "a"
            };
            format!("in {article} {w}")
        }
    }
}

/// The common node kinds in plain words; any other kind with its underscores as spaces.
fn words(kind: &str) -> std::borrow::Cow<'_, str> {
    let w = match kind {
        "identifier" => "name",
        "block" => "block",
        "closure" => "closure",
        "class_body" | "enum_body" | "interface_body" => "class body",
        "class_declaration" => "class declaration",
        "method_declaration" => "method declaration",
        "argument_list" => "argument list",
        "formal_parameters" => "parameter list",
        "formal_parameter" => "parameter",
        "import_declaration" => "import",
        "package_declaration" => "package declaration",
        "local_variable_declaration" | "variable_declarator" => "variable declaration",
        "field_declaration" => "field declaration",
        "binary_expression" | "unary_expression" => "expression",
        "parenthesized_expression" => "parenthesized expression",
        "method_invocation" => "method call",
        "command_chain" => "command call",
        "map_literal" => "map",
        "list_literal" => "list",
        "string_literal" => "string",
        "gstring_brace_interpolation" => "`${}` interpolation",
        "if_statement" => "if statement",
        "for_statement" | "for_in_statement" => "for loop",
        "while_statement" => "while loop",
        "switch_block" => "switch",
        "try_statement" => "try statement",
        "annotation" => "annotation",
        "type_arguments" => "type argument list",
        "subscript_expression" => "subscript",
        "lambda_expression" => "lambda",
        _ => return kind.replace('_', " ").into(),
    };
    w.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msgs(src: &str) -> Vec<String> {
        let (v, total) = errors(src, &crate::parse(src));
        assert_eq!(v.len(), total.min(MAX_REPORTED));
        v.iter()
            .map(|e| format!("{}:{}: {}", e.line, e.col, e.message))
            .collect()
    }

    #[test]
    fn type_arguments_at_a_lines_end() {
        let found = |src: &str| split_type_arguments(src, crate::parse(src).root_node()).len();
        for end in ["\n", " \t\n", "\r\n", " // why\n", " /* why */\n"] {
            assert_eq!(found(&format!("def x = A.<T>{end}foo\n")), 1, "{end:?}");
        }
        assert_eq!(found("def x = A.<List<T>>\nfoo\n"), 1);
        assert_eq!(found("def x = A.<T>foo\n"), 0);
        assert_eq!(found("def x = { a -> \n a >\n b }\n"), 0);
    }

    fn checked(src: &str) -> Vec<String> {
        check(src)
            .0
            .iter()
            .map(|e| format!("{}:{}: {}", e.line, e.col, e.message))
            .collect()
    }

    /// Each lookup from a character to its node, and from there to the nodes around it, once
    /// started from the root of the tree (#312).
    #[test]
    fn deep_nesting_is_checked_in_linear_time() {
        for (open, close) in [
            ("a ? b : ", ""),
            ("[a: ", "]"),
            ("{ return ", " }"),
            ("List<", ">"),
        ] {
            let run = |n: usize| {
                let src = format!("def x = {}1{}\n", open.repeat(n), close.repeat(n));
                std::hint::black_box(check(&src));
            };
            crate::scaling::assert_scales_up_to(open, run, 1_000, 64_000, 4, 8);
        }
        // and each of these its place in the file, or in one long string
        for (start, line) in [("", "x = \"$(\"\n"), ("x = \"\"\"", "$( \\d\n")] {
            let run = |n: usize| {
                let end = if start.is_empty() { "" } else { "\"\"\"\n" };
                std::hint::black_box(check(&format!("{start}{}{end}", line.repeat(n))));
            };
            crate::scaling::assert_scales_up_to(line, run, 1_000, 256_000, 4, 8);
        }
        // or in strings nested in each other
        let run = |n: usize| {
            let src = format!("x = {}1{}\n", "\"${".repeat(n), "} $( \"".repeat(n));
            std::hint::black_box(check(&src));
        };
        crate::scaling::assert_scales_up_to("nested strings", run, 1_000, 64_000, 4, 8);
    }

    #[test]
    fn constructs_groovy_rejects_are_reported() {
        let shebang = "a shebang (`#!`) must be on the file's first line";
        assert_eq!(
            checked("// license\n#!/usr/bin/env groovy\nprintln 1\n"),
            [format!("2:1: {shebang}")]
        );
        assert_eq!(
            checked("#!/usr/bin/env groovy\nprintln 1\n"),
            Vec::<String>::new()
        );
        assert_eq!(
            checked("package a\npackage b\n"),
            ["2:1: a file has at most one `package` statement"]
        );
        let dollar = "`$(` in a double-quoted string: write `${...}`, or `\\$` for a dollar sign";
        assert_eq!(
            checked("x = \"a $(uname) b\"\ny = \"\"\"\n$(z)\"\"\"\n"),
            [format!("1:8: {dollar}"), format!("3:1: {dollar}")]
        );
        // escaped, single-quoted, slashy, dollar-slashy, in a GString's code: Groovy takes them
        assert_eq!(
            checked("a = \"\\$(x)\"\nb = '$(x)'\nc = /$(x)/\nd = $/ $(x) /$\ne = \"${f('$(')}\"\n"),
            Vec::<String>::new()
        );
        let lone = "`$` in a double-quoted string must start a name or `${...}`: write `\\$` for a dollar sign";
        assert_eq!(
            checked("a = \"$[x]\"\nb = \"\"\"cost: $5\"\"\"\nc = \"a$\"\n"),
            [
                format!("1:6: {lone}"),
                format!("2:14: {lone}"),
                format!("3:7: {lone}")
            ]
        );
        assert_eq!(
            checked("a = \"$x ${y} \\$5 $\u{e9}\"\nb = '$5'\nc = /a$/\nd = $/ $5 /$\n"),
            Vec::<String>::new()
        );
        // code in a `${}` the grammar takes for text, after a `"` in a triple-quoted string
        assert_eq!(
            checked("a = \"\"\"{\"s\": \"${f('$.x', '\\d')}\"}\"\"\"\n"),
            Vec::<String>::new()
        );
        assert_eq!(
            checked("a = 'a\\d+'\nb = '''\\e'''\nc = \"x\\.y\"\nd = \"${'\\w'}\"\n"),
            [
                "1:7: `\\d` is not an escape in a quoted string: write `\\\\d`, or use a slashy string",
                "2:8: `\\e` is not an escape in a quoted string: write `\\\\e`, or use a slashy string",
                "3:7: `\\.` is not an escape in a quoted string: write `\\\\.`, or use a slashy string",
                "4:9: `\\w` is not an escape in a quoted string: write `\\\\w`, or use a slashy string",
            ]
        );
        // escapes Groovy takes (`\s` in 3 and 4), a slashy string's backslashes, comments
        assert_eq!(
            checked(
                "a = '\\b\\t\\n\\f\\r\\s\\\"\\'\\\\\\$\\0\\17\\u00e9 \\\\d'\nb = \"\\\\d \\$ \\u0041\"\nc = /a\\d/\nd = $/\\d/$\ne = 'a\\\nb' // \\d\n"
            ),
            Vec::<String>::new()
        );
        let ret = "a `return` value can't be a command call: put its arguments in parentheses";
        assert_eq!(
            checked("def f(x) {\n    return readJSON text: x\n}\ndef g(x) { return foo a: x }\n"),
            [format!("2:21: {ret}"), format!("4:23: {ret}")]
        );
        assert_eq!(
            checked(
                "def f(x) {\n    if (x) return 1 else return 2\n    return x; a: y\n    return pipeline { }\n    return y.new X()\n}\nreturnValue x\n"
            ),
            Vec::<String>::new()
        );
    }

    /// #230: Groovy 2.4, 3 and 4 reject each.
    #[test]
    fn dotted_map_keys_are_reported() {
        let key = "a dotted map key must be quoted or in parentheses: `'a.b': x` or `(a.b): x`";
        assert_eq!(
            checked("m = [a: 1, b.c: 2]\nf(a: 1, this.x: 2)\n"),
            [format!("1:12: {key}"), format!("2:9: {key}")]
        );
        assert_eq!(
            checked(
                "m = [(b.c): 1, 'b.c': 2, b: 3, (f()): 4]\nx = c ? a.b : d\nswitch (x) { case A.B: break }\nf a: b.c\n"
            ),
            Vec::<String>::new()
        );
    }

    /// #235: a `\` ending a line in a quoted string continues it, with LF or CRLF.
    #[test]
    fn string_line_continuations_parse_with_either_line_ending() {
        let lf =
            "def s = 'a,\\\nb'\ndef g = \"x $s \\\ny\"\nf('(\\\n)')\nprintln \"${f('a \\\nb')}\"\n";
        assert_eq!(checked(lf), Vec::<String>::new());
        assert_eq!(checked(&lf.replace('\n', "\r\n")), Vec::<String>::new());
    }

    /// #235: Groovy 2.4, 3 and 4 reject a method in a closure or block; 3 and 4 read the
    /// second set as command calls or expressions.
    #[test]
    fn methods_in_closures_and_blocks_are_reported() {
        let m = "a method can't be declared in a closure or block: declare it at the top level or in a class, or assign a closure";
        assert_eq!(
            checked(
                "def c = {\n    def f(n) { n }\n}\nif (x) {\n    String g() { 'a' }\n}\nx { void h() { } }\n"
            ),
            [
                format!("2:5: {m}"),
                format!("5:5: {m}"),
                format!("7:5: {m}")
            ]
        );
        assert_eq!(
            checked(
                "def f() { }\nclass A {\n    def g() { }\n    def r = new Runnable() { void run() { } }\n}\nenum E { A; int f() { 1 } }\ndef c = {\n    foo baz() { }\n    a.B f() { }\n    List<X> g() { }\n    X[] h() { }\n}\n"
            ),
            Vec::<String>::new()
        );
        // where the grammar puts valid methods in a body: an enum constant with
        // arguments read as a constructor, a nested record with modifiers read as a method
        assert_eq!(
            checked(
                "enum E {\n    A() {\n        def x = 1\n        String f() { 'a' }\n    }\n}\nclass C {\n    private static record R(int a) {\n        boolean f() { true }\n    }\n}\n"
            ),
            Vec::<String>::new()
        );
        // a file that failed to parse reports only that
        assert_eq!(
            checked("def c = {\n    def f(n) { n }\n}\nx = (\n"),
            ["4:5: `(` is never closed at the top level"]
        );
    }

    /// #241: Groovy 2.4, 3 and 4 reject a line ending in `A.<T>`, which the grammar joins to
    /// the next line; 3 and 4 take `A.<T>name` on one line, and the dot ending a line.
    #[test]
    fn type_arguments_ending_a_line_are_reported() {
        let m = "a `.<Type>` must have its name on the same line, `A.<T>name`: the line ends after the type arguments";
        assert_eq!(
            checked(
                "androidx {\n    type = LibraryType.<LIBRARY_TYPE>\n    mavenVersion = LibraryVersions.<GROUPID>\n    inceptionYear = \"<YEAR>\"\n}\n"
            ),
            [format!("2:24: {m}"), format!("3:36: {m}")]
        );
        assert_eq!(checked("x = A.<B>\n    foo()\n"), [format!("1:7: {m}")]);
        assert_eq!(
            checked(
                "x = A.<B>foo()\ny = A.<B>c\nz = A.\n    <B>c\nList<Map<K, V>> m = Collections.<Map<K, V>>emptyList()\nif (a > b) { c -> c }\n"
            ),
            Vec::<String>::new()
        );
    }

    #[test]
    fn clean_files_have_no_errors() {
        assert_eq!(
            msgs("class A {\n    def f() { 1 }\n}\n"),
            Vec::<String>::new()
        );
        assert_eq!(msgs(""), Vec::<String>::new());
    }

    #[test]
    fn missing_closers_name_their_opener() {
        // tree-sitter puts a missing token right after the last one it read
        assert_eq!(
            msgs("def x = {\n"),
            ["1:10: expected `}` to close the `{` on line 1"]
        );
        assert_eq!(
            msgs("def f(a, b {\n}\n"),
            ["1:11: expected `)` to close the `(` on line 1"]
        );
        assert_eq!(
            msgs("x = [1, 2\ny = 3\n"),
            ["1:10: expected `]` to close the `[` on line 1"]
        );
        assert_eq!(msgs("def s = \"abc\n"), ["1:13: expected `\"` in a string"]);
    }

    #[test]
    fn unbalanced_brackets_inside_an_error_are_the_message() {
        // the `{` of `pipeline` is the one left open
        let src =
            "pipeline {\n  stages {\n    stage(\"x\") {\n      steps { sh \"ls\"\n    }\n  }\n}\n";
        assert_eq!(msgs(src), ["1:10: `{` is never closed at the top level"]);
        let src = "class A {\n  def f() {\n    if (x {\n      y()\n    }\n  }\n}\n";
        assert_eq!(msgs(src), ["3:8: `(` is never closed in a block"]);
        assert_eq!(
            msgs("class A {\n  def f() { return 1 }}\n}\n"),
            ["3:1: unexpected `}` at the top level"]
        );
    }

    #[test]
    fn columns_count_characters() {
        // `é` is two bytes: the `{` ends at byte 23, character 22
        assert_eq!(
            msgs("def s = 'é'; def x = {\n"),
            ["1:23: expected `}` to close the `{` on line 1"]
        );
    }

    #[test]
    fn unparsed_text_is_quoted_from_its_first_token_and_cut_short() {
        assert_eq!(
            msgs("import 'a'\n"),
            ["1:1: unexpected `import` at the top level"]
        );
        assert_eq!(
            msgs("f(a b 'x')\n"),
            ["1:7: unexpected `'x'` in an argument list"]
        );
        assert_eq!(snippet("abc\ndef"), "`abc…`");
        assert_eq!(snippet(&"é".repeat(40)), format!("`{}…`", "é".repeat(30)));
        assert_eq!(snippet("ab  \n"), "`ab`");
        assert_eq!(
            msgs("def f() { x = }\n"),
            ["1:13: unexpected `=` in a block"]
        );
        // a BOM isn't a column
        assert_eq!(
            msgs("\u{feff}def f() { x = }\n"),
            ["1:13: unexpected `=` in a block"]
        );
    }

    #[test]
    fn at_most_ten_are_reported_and_all_are_counted() {
        let src: String = (0..25).map(|i| format!("def f{i}() {{ x = }}\n")).collect();
        let (v, total) = errors(&src, &crate::parse(&src));
        assert_eq!((v.len(), total), (MAX_REPORTED, 25));
        assert_eq!(v[9].line, 10);
    }
}
