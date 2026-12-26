//! Rules on declaring `equals`, `hashCode` and `toString`.

use super::super::ast::{
    annotations, has_modifier, is_comment, method_name, object_param, params, unparen,
};
use super::super::{Violation, at};
use crate::text;
use std::collections::HashSet;
use tree_sitter::Node;

/// EqualsAndHashCode: a class that defines `equals(Object)` without `hashCode()`. Not when an
/// annotation generates it (`@EqualsAndHashCode`, `@Canonical`, `@Immutable`, `@Value`-style
/// transforms). CodeNarc also flags `hashCode()` without `equals`, but that keeps the
/// contract (identity equality, any hash), and on real code it only found deliberate test
/// fixtures, so groovyfmt doesn't.
pub(super) fn equals_and_hash_code(src: &str, n: Node, v: &mut Vec<Violation>) {
    let Some(body) = n.child_by_field_name("body") else {
        return;
    };
    let (mut equals, mut hash) = (None, false);
    let mut c = body.walk();
    for m in body.named_children(&mut c).filter(|m| {
        matches!(m.kind(), "method_declaration" | "constructor_declaration")
            && matches!(method_name(src, *m), "equals" | "hashCode")
            && !has_modifier(*m, "static")
    }) {
        let p = params(m);
        match method_name(src, m) {
            "equals" if p.len() == 1 && object_param(src, p[0]) => equals = Some(m),
            "hashCode" if p.is_empty() => hash = true,
            _ => {}
        }
    }
    let Some(equals) = equals.filter(|_| !hash) else {
        return;
    };
    if identity_only(src, equals)
        || (has_modifier(n, "abstract") && calls_abstract(src, body, equals))
    {
        return;
    }
    let generated = annotations(src, n).iter().any(|a| {
        matches!(
            *a,
            "EqualsAndHashCode" | "Canonical" | "Immutable" | "Value" | "AutoValue" | "Data"
        )
    });
    // a superclass can supply the hashCode()
    let mut c = n.walk();
    if !generated && !n.children(&mut c).any(|k| k.kind() == "superclass") {
        let name = n.child_by_field_name("name").map_or("", |x| text(x, src));
        v.push(at(
            n.child_by_field_name("name").unwrap_or(n),
            "EqualsAndHashCode",
            format!(
                "Class {name} defines equals(Object) but not hashCode(); equal objects must have equal hash codes, so define hashCode() too"
            ),
        ));
    }
}

/// Whether `equals(Object)` is never broader than identity, so the inherited identity
/// `hashCode()` keeps the contract: its body is one statement, optionally `return`, of
/// `false`, `this.is(o)`, `o.is(this)`, `DefaultGroovyMethods.is(this, o)` and `o == null`,
/// joined by `||` (grails-core's `VersionComparator` and `NullSafeNavigator`).
pub(super) fn identity_only(src: &str, equals: Node) -> bool {
    let (Some(p), Some(body)) = (
        params(equals)
            .first()
            .and_then(|p| p.child_by_field_name("name")),
        equals.child_by_field_name("body"),
    ) else {
        return false;
    };
    let p = text(p, src);
    let mut c = body.walk();
    let stmts: Vec<Node> = body
        .named_children(&mut c)
        .filter(|s| !is_comment(*s))
        .collect();
    let [s] = stmts[..] else { return false };
    if !matches!(s.kind(), "return_statement" | "expression_statement") {
        return false;
    }
    fn identity(src: &str, p: &str, e: Node) -> bool {
        let e = unparen(e);
        let side = |f| e.child_by_field_name(f);
        match e.kind() {
            "boolean_literal" => text(e, src) == "false",
            "binary_expression" => match e.child_by_field_name("operator").map_or("", |o| o.kind())
            {
                "||" => [side("left"), side("right")]
                    .iter()
                    .all(|x| x.is_some_and(|x| identity(src, p, x))),
                "==" => {
                    let t = [side("left"), side("right")].map(|x| x.map_or("", |x| text(x, src)));
                    t == ["null", p] || t == [p, "null"]
                }
                _ => false,
            },
            "method_invocation" => {
                let Some(f) = side("function") else {
                    return false;
                };
                let mut ops: Vec<&str> = side("arguments")
                    .map(|a| {
                        a.named_children(&mut a.walk())
                            .map(|x| text(x, src))
                            .collect()
                    })
                    .unwrap_or_default();
                let name = if f.kind() == "field_access" {
                    let object = f.child_by_field_name("object").map_or("", |o| text(o, src));
                    if object != "DefaultGroovyMethods" {
                        ops.push(object);
                    }
                    f.child_by_field_name("field").map_or("", |x| text(x, src))
                } else {
                    text(f, src)
                };
                name == "is" && (ops == [p, "this"] || ops == ["this", p])
            }
            _ => false,
        }
    }
    s.named_child(0).is_some_and(|e| identity(src, p, e))
}

/// Whether `equals` calls one of the methods its class declares abstract: equality is left
/// to the subclasses (hoist-core's `Filter`), so `hashCode()` belongs with them too.
pub(super) fn calls_abstract(src: &str, class_body: Node, equals: Node) -> bool {
    let mut c = class_body.walk();
    let abstract_methods: HashSet<&str> = class_body
        .named_children(&mut c)
        .filter(|m| m.kind() == "method_declaration" && has_modifier(*m, "abstract"))
        .map(|m| method_name(src, m))
        .collect();
    let mut calls = false;
    if let Some(body) = equals.child_by_field_name("body") {
        crate::preorder(body, |x| {
            if x.kind() == "method_invocation"
                && let Some(f) = x.child_by_field_name("function")
            {
                let name = match f.kind() {
                    "identifier" => text(f, src),
                    "field_access"
                        if f.child_by_field_name("object")
                            .is_some_and(|o| text(o, src) == "this") =>
                    {
                        f.child_by_field_name("field").map_or("", |x| text(x, src))
                    }
                    _ => "",
                };
                calls |= abstract_methods.contains(name);
            }
            !calls
        });
    }
    calls
}

/// Whether class `c`, or a superclass declared in the same file, declares `equals(Object)`,
/// which can delegate to a typed overload.
pub(super) fn declares_object_equals(src: &str, mut c: Node) -> bool {
    let mut root = c;
    while let Some(p) = root.parent() {
        root = p;
    }
    // ponytail: a bounded walk up `extends`, which also stops a cycle
    for _ in 0..8 {
        let Some(body) = c.child_by_field_name("body") else {
            return false;
        };
        let mut w = body.walk();
        if body.named_children(&mut w).any(|m| {
            matches!(m.kind(), "method_declaration" | "constructor_declaration")
                && method_name(src, m) == "equals"
                && !has_modifier(m, "static")
                && matches!(params(m)[..], [p] if object_param(src, p))
        }) {
            return true;
        }
        let Some(sup) = c
            .children(&mut c.walk())
            .find(|k| k.kind() == "superclass")
            .and_then(|s| {
                s.children(&mut s.walk())
                    .filter(|t| t.is_named() && t.kind() != "annotation")
                    .last()
            })
            .map(|t| {
                let t = text(t, src).split('<').next().unwrap_or("");
                t.rsplit('.').next().unwrap_or("").trim()
            })
        else {
            return false;
        };
        let mut next = None;
        crate::preorder(root, |x| {
            if next.is_none()
                && x.kind() == "class_declaration"
                && x.child_by_field_name("name")
                    .is_some_and(|n| text(n, src) == sup)
            {
                next = Some(x);
            }
            next.is_none()
        });
        let Some(next) = next else { return false };
        c = next;
    }
    false
}

/// EqualsOverloaded, ObjectOverrideMisspelledMethodName, ToStringReturnsNull.
pub(super) fn method(src: &str, m: Node, v: &mut Vec<Violation>) {
    let name = method_name(src, m);
    // only equal(s), hashCode and toString in any case
    if !matches!(name.len(), 5 | 6 | 8) || has_modifier(m, "static") {
        return;
    }
    let p = params(m);
    let at_name = |rule, msg: String| at(m.child_by_field_name("name").unwrap_or(m), rule, msg);
    // only the one-parameter form looks like an override; `equals(a, b)` implementing an
    // interface (Hibernate's UserType) or a Spock feature named `equals` is something else
    // nor an abstract declaration, nor an overload that a class's equals(Object) can call
    if name == "equals"
        && p.len() == 1
        && !object_param(src, p[0])
        && m.child_by_field_name("body").is_some()
        // implements a base class's own typed hook (jjwt's `equals(Jwk)`, #212)
        && !annotations(src, m).contains(&"Override")
        && !m
            .parent()
            .and_then(|b| b.parent())
            .is_some_and(|c| declares_object_equals(src, c))
    {
        v.push(at_name(
            "EqualsOverloaded",
            "This equals() takes a typed parameter, so it overloads equals instead of overriding it, and contains and map or set lookups ignore it; declare equals(Object)".into(),
        ));
    }
    let lower = name.to_ascii_lowercase();
    let misspelled = match lower.as_str() {
        "equals" | "equal" => name != "equals" && p.len() == 1 && object_param(src, p[0]),
        "hashcode" => name != "hashCode" && p.is_empty(),
        "tostring" => name != "toString" && p.is_empty(),
        _ => false,
    };
    if misspelled {
        let right = match lower.as_str() {
            "hashcode" => "hashCode",
            "tostring" => "toString",
            _ => "equals",
        };
        v.push(at_name(
            "ObjectOverrideMisspelledMethodName",
            format!("`{name}` looks like a misspelling of {right}, so it doesn't override Object.{right}; rename it to {right}"),
        ));
    }
    if name == "toString"
        && p.is_empty()
        && let Some(body) = m.child_by_field_name("body")
    {
        to_string_returns_null(body, v);
    }
}

/// ToStringReturnsNull: `return null` in toString(), a last statement `null`, or an empty
/// body (which returns null).
pub(super) fn to_string_returns_null(body: Node, v: &mut Vec<Violation>) {
    let msg = || {
        "toString() returns null here, which breaks string concatenation and logging; return a string".to_string()
    };
    let mut c = body.walk();
    let stmts: Vec<Node> = body
        .named_children(&mut c)
        .filter(|s| !is_comment(*s))
        .collect();
    match stmts.last() {
        None => v.push(at(body, "ToStringReturnsNull", msg())),
        Some(s)
            if s.kind() == "expression_statement"
                && s.named_child(0)
                    .is_some_and(|e| unparen(e).kind() == "null_literal") =>
        {
            v.push(at(*s, "ToStringReturnsNull", msg()))
        }
        _ => {}
    }
    crate::preorder(body, |x| {
        if matches!(x.kind(), "closure" | "lambda_expression" | "class_body") {
            return false;
        }
        if x.kind() == "return_statement"
            && x.named_child(0)
                .is_some_and(|e| unparen(e).kind() == "null_literal")
        {
            v.push(at(x, "ToStringReturnsNull", msg()));
        }
        true
    });
}
