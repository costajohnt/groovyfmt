//! Rules on arithmetic, random numbers and number classes.

use super::super::ast::{is_comment, unparen};
use super::super::{Violation, at};
use crate::text;
use tree_sitter::Node;

/// BigDecimalInstantiation: `new BigDecimal(1.1)` or `new java.math.BigDecimal(1.1d)`, a
/// BigDecimal made from a double, which is inexact. As in CodeNarc, the first argument must
/// be a decimal literal (a BigDecimal or double in Groovy); `1.1f` and integers are fine.
pub(super) fn big_decimal(src: &str, n: Node, v: &mut Vec<Violation>) {
    let ty = n.child_by_field_name("type").map_or("", |t| text(t, src));
    if !matches!(ty, "BigDecimal" | "java.math.BigDecimal")
        || n.child_by_field_name("body").is_some()
    {
        return;
    }
    let Some(arg) = n
        .child_by_field_name("arguments")
        .and_then(|a| a.named_children(&mut a.walk()).find(|c| !is_comment(*c)))
    else {
        return;
    };
    let t = text(arg, src);
    let lower = t.to_ascii_lowercase();
    let decimal = arg.kind() == "number_literal"
        && !lower.starts_with("0x")
        && !lower.starts_with("0b")
        && (lower.contains('.') || lower.contains('e') || lower.ends_with('d'))
        && !lower.ends_with('f');
    if decimal {
        let number = t.trim_end_matches(['d', 'D', 'g', 'G']);
        v.push(at(
            n,
            "BigDecimalInstantiation",
            format!(
                "Call to {} uses the double constructor and should probably be replaced with new {ty}(\"{number}\")",
                text(n, src)
            ),
        ));
    }
}

/// UnnecessaryModOne: `x % 1`, which is always 0.
pub(super) fn mod_one(src: &str, n: Node, v: &mut Vec<Violation>) {
    let one = n
        .child_by_field_name("right")
        .filter(|r| r.kind() == "number_literal")
        .and_then(|r| {
            text(r, src)
                .trim_end_matches(|c: char| c.is_ascii_alphabetic())
                .parse::<f64>()
                .ok()
        })
        == Some(1.0);
    if one && let Some(l) = n.child_by_field_name("left") {
        let l = text(l, src);
        v.push(at(
            n,
            "UnnecessaryModOne",
            format!(
                "{} is guaranteed to be zero. Did you mean ({l} & 1) or ({l} % 2)",
                text(n, src)
            ),
        ));
    }
}

/// IntegerGetInteger: `Integer.getInteger(name)` or `Integer.getInteger(name, default)`,
/// which reads a system property, not a number from a String.
pub(super) fn integer_get_integer(src: &str, n: Node, v: &mut Vec<Violation>) {
    let on_integer = n
        .child_by_field_name("function")
        .and_then(|f| f.child_by_field_name("object"))
        .is_some_and(|o| text(o, src) == "Integer");
    let args = n.child_by_field_name("arguments").map_or(0, |a| {
        a.named_children(&mut a.walk())
            .filter(|c| !is_comment(*c))
            .count()
    });
    let sig = match args {
        1 => "Integer.getInteger(String)",
        2 => "Integer.getInteger(String, Integer)",
        _ => return,
    };
    if on_integer && n.child_by_field_name("closure").is_none() {
        v.push(at(
            n,
            "IntegerGetInteger",
            format!("{sig} is a confusing API for reading System properties. Prefer the System.getProperty(String) API."),
        ));
    }
}

/// `Math.random()`, without arguments.
pub(super) fn is_math_random(src: &str, n: Node) -> bool {
    let n = unparen(n);
    n.kind() == "method_invocation"
        && text(n, src).replace(char::is_whitespace, "") == "Math.random()"
}

/// `int` or `Integer` take "an", `long` or `Long` take "a"; `None` for other types.
pub(super) fn coerced_to_zero(ty: &str) -> Option<&'static str> {
    match ty {
        "int" | "Integer" => Some("an"),
        "long" | "Long" => Some("a"),
        _ => None,
    }
}

/// RandomDoubleCoercedToZero: `(int) Math.random()` or `Math.random() as long`.
pub(super) fn random_cast(src: &str, n: Node, v: &mut Vec<Violation>) {
    let ty = n.child_by_field_name("type").map_or("", |t| text(t, src));
    if let Some(a) = coerced_to_zero(ty)
        && n.child_by_field_name("value")
            .is_some_and(|x| is_math_random(src, x))
    {
        v.push(at(
            n,
            "RandomDoubleCoercedToZero",
            format!("Casting the result of Math.random() to {a} {ty} always results in 0"),
        ));
    }
}

/// RandomDoubleCoercedToZero: a field declared int, Integer, long or Long whose initial value
/// is `Math.random()`. As in CodeNarc, only fields: a script's or method's local variable
/// isn't checked.
pub(super) fn random_field(src: &str, n: Node, v: &mut Vec<Violation>) {
    let ty = n.child_by_field_name("type").map_or("", |t| text(t, src));
    let Some(a) = coerced_to_zero(ty) else { return };
    let mut c = n.walk();
    for d in n
        .named_children(&mut c)
        .filter(|d| d.kind() == "variable_declarator")
    {
        if d.child_by_field_name("value")
            .is_some_and(|x| is_math_random(src, x))
        {
            v.push(at(
                n,
                "RandomDoubleCoercedToZero",
                format!("Assigning the result of Math.random() to {a} {ty} always results in 0"),
            ));
        }
    }
}

/// RandomDoubleCoercedToZero: `return Math.random()` (or a ternary or elvis branch of it) in a
/// method declared to return int, Integer, long or Long. A `return` inside a closure in the
/// method returns from the closure, so unlike CodeNarc those aren't counted.
pub(super) fn random_returned(src: &str, m: Node, v: &mut Vec<Violation>) {
    let ty = m
        .child_by_field_name("return_type")
        .map_or("", |t| text(t, src));
    let Some(a) = coerced_to_zero(ty) else { return };
    let Some(body) = m.child_by_field_name("body") else {
        return;
    };
    crate::preorder(body, |n| match n.kind() {
        "closure" | "lambda_expression" | "class_body" => false,
        "return_statement" => {
            let mut stack: Vec<Node> = n.named_child(0).into_iter().collect();
            while let Some(e) = stack.pop() {
                let e = unparen(e);
                match e.kind() {
                    "ternary_expression" => stack.extend(
                        ["alternative", "consequence"]
                            .iter()
                            .filter_map(|f| e.child_by_field_name(f)),
                    ),
                    "elvis_expression" => stack.extend(
                        ["default", "value"]
                            .iter()
                            .filter_map(|f| e.child_by_field_name(f)),
                    ),
                    _ if is_math_random(src, e) => v.push(at(
                        e,
                        "RandomDoubleCoercedToZero",
                        format!("Returning the result of Math.random() from {a} {ty}-returning method always returns 0"),
                    )),
                    _ => {}
                }
            }
            false
        }
        _ => true,
    });
}
