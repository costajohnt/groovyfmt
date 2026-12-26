//! Questions about the Groovy syntax tree that rules of several modules ask: what a call, a
//! statement, a declaration or an operand is. No rule lives here.

use super::has_interpolation;
use crate::text;
use tree_sitter::Node;

/// A statement read as a method call: `name args`, `name(args)`, `name(args) { body }`,
/// `name { body }` or a bare `name`.
pub(super) struct Call<'a> {
    pub node: Node<'a>,
    pub name: &'a str,
    /// Arguments, not counting a trailing closure.
    pub args: Vec<Node<'a>>,
    /// The trailing closure.
    pub body: Option<Node<'a>>,
}

pub(super) fn call<'a>(n: Node<'a>, src: &'a str) -> Option<Call<'a>> {
    let mut args = Vec::new();
    let name = match n.kind() {
        "command_chain" => {
            let mut c = n.walk();
            args.extend(n.children_by_field_name("argument", &mut c));
            let r = n.child_by_field_name("receiver")?;
            this_qualified(r, src).unwrap_or(r)
        }
        "expression_statement" => {
            let e = n.named_child(0)?;
            match e.kind() {
                "identifier" => {
                    args.extend(glued(n).and_then(|g| {
                        if g.kind() == "expression_statement" {
                            g.named_child(0)
                        } else {
                            Some(g)
                        }
                    }));
                    e
                }
                "method_invocation" => {
                    let f = e.child_by_field_name("function")?;
                    let f = if f.kind() == "identifier" {
                        f
                    } else {
                        this_qualified(f, src)?
                    };
                    if let Some(a) = e.child_by_field_name("arguments") {
                        let mut c = a.walk();
                        args.extend(
                            a.named_children(&mut c)
                                .filter(|x| !x.kind().contains("comment")),
                        );
                    }
                    args.extend(e.child_by_field_name("closure"));
                    f
                }
                _ => return None,
            }
        }
        _ => return None,
    };
    let body = if args.last().is_some_and(|a| a.kind() == "closure") {
        args.pop()
    } else {
        None
    };
    Some(Call {
        node: n,
        name: text(name, src),
        args,
        body,
    })
}

/// `name` in `this.name`, which is the same call as `name` (`this.agent any`, `this.steps { }`).
pub(super) fn this_qualified<'a>(n: Node<'a>, src: &str) -> Option<Node<'a>> {
    (n.kind() == "field_access"
        && n.child_by_field_name("object")
            .is_some_and(|o| text(o, src) == "this"))
    .then(|| n.child_by_field_name("field"))
    .flatten()
    .filter(|f| f.kind() == "identifier")
}

/// The grammar reads a command whose argument is an identifier or a method call, `agent any`
/// or `compile project(':a')`, as two statements, `agent` and `any`. This is the second one:
/// the statement right after a bare identifier, on the same line.
pub(super) fn glued(n: Node) -> Option<Node> {
    let next = n.next_named_sibling()?;
    (n.kind() == "expression_statement"
        && n.named_child(0).is_some_and(|e| e.kind() == "identifier")
        && !next.kind().contains("comment")
        && next.start_position().row == n.end_position().row
        // `n` isn't itself the second half: in `agent none; steps { }`, `none` takes no argument
        && n.prev_named_sibling().and_then(glued) != Some(n))
    .then_some(next)
}

/// The statements of a closure, without comments, and without the second half of a
/// command the grammar split in two (`glued`).
pub(super) fn statements(body: Node) -> Vec<Node> {
    let mut c = body.walk();
    body.named_children(&mut c)
        .filter(|s| {
            !s.kind().contains("comment")
                && s.kind() != "closure_parameters"
                && s.prev_named_sibling().and_then(glued) != Some(*s)
        })
        .collect()
}

/// Without wrapping parentheses.
pub(super) fn unparen(mut n: Node) -> Node {
    while n.kind() == "parenthesized_expression"
        && let Some(c) = n.named_child(0)
    {
        n = c;
    }
    n
}

pub(super) fn is_comment(n: Node) -> bool {
    n.kind().contains("comment")
}

pub(super) fn is_jump(n: Node) -> bool {
    matches!(
        n.kind(),
        "return_statement" | "throw_statement" | "break_statement" | "continue_statement"
    )
}

/// The statement after `n` in its block, skipping comments.
pub(super) fn next_statement(n: Node) -> Option<Node> {
    let mut s = n.next_named_sibling()?;
    while is_comment(s) {
        s = s.next_named_sibling()?;
    }
    Some(s)
}

/// The statement before `n` in its block, skipping comments.
pub(super) fn prev_statement(n: Node) -> Option<Node> {
    let mut s = n.prev_named_sibling()?;
    while is_comment(s) {
        s = s.prev_named_sibling()?;
    }
    Some(s)
}

/// Whether `n` sits in the code of `top` itself, not in a closure, lambda, method or class
/// declared inside it, whose code runs some other time.
pub(super) fn same_frame(n: Node, top: Node) -> bool {
    let mut p = n.parent();
    while let Some(a) = p {
        if a == top {
            return true;
        }
        if matches!(
            a.kind(),
            "closure" | "lambda_expression" | "class_body" | "method_declaration"
        ) {
            return false;
        }
        p = a.parent();
    }
    false
}

/// Whether a `constructor_declaration` is really a method: the grammar reads a method with
/// modifiers and no return type (`private static helper() { }`) as a constructor unless its
/// name is the class's.
pub(super) fn is_method(src: &str, n: Node) -> bool {
    let class = n
        .parent()
        .and_then(|b| b.parent())
        .and_then(|c| c.child_by_field_name("name"));
    n.child_by_field_name("name")
        .is_some_and(|m| class.is_none_or(|c| text(c, src) != text(m, src)))
}

/// A variable or a chain of plain property reads, `a` or `this.a.b`: the same text means the
/// same value.
pub(super) fn is_path(n: Node) -> bool {
    match n.kind() {
        "identifier" => true,
        "field_access" => {
            n.child_by_field_name("object").is_some_and(is_path)
                && n.child_by_field_name("field")
                    .is_some_and(|f| f.kind() == "identifier")
        }
        _ => false,
    }
}

/// Whether `n` (a declaration) has the modifier token `m`.
pub(super) fn has_modifier(n: Node, m: &str) -> bool {
    let mut c = n.walk();
    n.children(&mut c).any(|k| k.kind() == m)
}

/// The simple names of the annotations on a declaration.
pub(super) fn annotations<'a>(src: &'a str, n: Node) -> Vec<&'a str> {
    let mut c = n.walk();
    n.children(&mut c)
        .filter(|a| a.kind() == "annotation")
        .filter_map(|a| a.child_by_field_name("name"))
        .map(|a| text(a, src).rsplit('.').next().unwrap_or(""))
        .collect()
}

/// A method's parameters.
pub(super) fn params(m: Node) -> Vec<Node> {
    m.child_by_field_name("parameters")
        .map_or_else(Vec::new, |p| {
            let mut c = p.walk();
            p.named_children(&mut c)
                .filter(|x| x.kind() == "formal_parameter")
                .collect()
        })
}

/// A parameter declared `Object`, `java.lang.Object`, `def` or untyped.
pub(super) fn object_param(src: &str, p: Node) -> bool {
    p.child_by_field_name("type")
        .is_none_or(|t| matches!(text(t, src), "Object" | "java.lang.Object" | "def"))
}

pub(super) fn method_name<'a>(src: &'a str, m: Node) -> &'a str {
    m.child_by_field_name("name").map_or("", |n| text(n, src))
}

/// The text of a quoted string literal (`'...'`, `"..."` or a triple-quoted one) with
/// nothing interpolated and no escapes. `None` for a slashy string, whose author chose a
/// regular expression, and for anything else.
pub(super) fn plain_quoted(src: &str, n: Node) -> Option<String> {
    let n = unparen(n);
    if n.kind() != "string_literal" || has_interpolation(n) {
        return None;
    }
    let t = text(n, src);
    let q = ["'''", "\"\"\"", "'", "\""]
        .into_iter()
        .find(|q| t.len() >= 2 * q.len() && t.starts_with(q) && t.ends_with(q))?;
    let body = &t[q.len()..t.len() - q.len()];
    (!body.contains('\\')).then(|| body.to_string())
}

/// The method a call names: `name` in `x.name(...)`.
pub(super) fn called_method<'a>(src: &'a str, n: Node) -> Option<&'a str> {
    n.child_by_field_name("function")
        .filter(|f| f.kind() == "field_access")
        .and_then(|f| f.child_by_field_name("field"))
        .map(|f| text(f, src))
}

/// The arguments of a call in parentheses; `None` for a closure or command argument.
pub(super) fn call_args(n: Node) -> Option<Node> {
    n.child_by_field_name("arguments")
        .filter(|a| a.kind() == "argument_list")
}

/// The node above `n`, past any parentheses.
pub(super) fn parent_past_parens(n: Node) -> Option<Node> {
    let mut up = n.parent();
    while let Some(p) = up.filter(|p| p.kind() == "parenthesized_expression") {
        up = p.parent();
    }
    up
}

pub(super) fn operator<'a>(n: Node<'a>) -> &'a str {
    n.child_by_field_name("operator").map_or("", |o| o.kind())
}
