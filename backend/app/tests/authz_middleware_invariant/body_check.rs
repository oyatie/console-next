// SPDX-License-Identifier: LicenseRef-Proprietary
use std::collections::BTreeSet;

use super::static_scan::RouterFn;

fn strip_line_comments(s: &str) -> String {
    s.lines()
        .map(|line| match line.find("//") {
            Some(idx) => &line[..idx],
            None => line,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Verify that a self-wrapping `-> Router` body wraps its return value AND every
/// `.merge(...)` branch in `with_request_context(` or `with_platform_context(`
/// (or merges a local binding initialized from a verified wrapped constructor).
pub(super) fn verify_wrapped_router_body(
    crate_rel: &str,
    func: &RouterFn,
    verified_subrouters: &BTreeSet<String>,
) {
    let clean = strip_line_comments(&func.body);
    assert!(
        clean.contains("with_request_context(") || clean.contains("with_platform_context("),
        "{crate_rel} ({} {}::{}): stateless Router must wrap routes in with_request_context or with_platform_context",
        func.visibility,
        func.file.display(),
        func.name
    );
    let mut wrapped_locals = BTreeSet::new();
    for stmt in clean.split(';') {
        if let Some((lhs, rhs)) = stmt
            .trim()
            .strip_prefix("let ")
            .and_then(|r| r.split_once('='))
        {
            let var = lhs
                .trim()
                .trim_start_matches("mut ")
                .split(':')
                .next()
                .unwrap_or("")
                .trim();
            let rhs_wrapped = rhs.contains("with_request_context(")
                || rhs.contains("with_platform_context(")
                || verified_subrouters
                    .iter()
                    .any(|sub| rhs.contains(&format!("{sub}(")));
            if !var.is_empty() && rhs_wrapped {
                wrapped_locals.insert(var.to_owned());
            }
        }
    }
    let tail = last_top_level_expr(&clean);
    let tail_wrapped = tail.contains("with_request_context(")
        || tail.contains("with_platform_context(")
        || wrapped_locals.iter().any(|v| tail.starts_with(v.as_str()));
    assert!(
        tail_wrapped,
        "{crate_rel} ({}::{}): final returned Router must be wrapped by auth middleware; got: {tail}",
        func.file.display(),
        func.name
    );
    for arg in extract_merge_args(tail) {
        let arg = arg.trim();
        let arg_wrapped = arg.contains("with_request_context(")
            || arg.contains("with_platform_context(")
            || wrapped_locals.contains(arg)
            || verified_subrouters
                .iter()
                .any(|sub| arg.contains(&format!("{sub}(")));
        assert!(
            arg_wrapped,
            "{crate_rel} ({}::{}): unwrapped .merge({arg}) escapes auth middleware",
            func.file.display(),
            func.name
        );
    }
}

fn last_top_level_expr(body: &str) -> &str {
    let (mut paren, mut brace, mut last_semi) = (0_usize, 0_usize, None);
    for (i, &b) in body.as_bytes().iter().enumerate() {
        match b {
            b'(' => paren += 1,
            b')' => paren = paren.saturating_sub(1),
            b'{' => brace += 1,
            b'}' => brace = brace.saturating_sub(1),
            b';' if paren == 0 && brace == 0 => last_semi = Some(i),
            _ => {}
        }
    }
    last_semi.map_or(body.trim(), |idx| body[idx + 1..].trim())
}

fn extract_merge_args(expr: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = expr;
    while let Some(idx) = rest.find(".merge(") {
        let after = &rest[idx + ".merge(".len()..];
        let (mut depth, mut end) = (1_usize, None);
        for (i, b) in after.bytes().enumerate() {
            match b {
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        end = Some(i);
                        break;
                    }
                }
                _ => {}
            }
        }
        if let Some(e) = end {
            out.push(&after[..e]);
            rest = &after[e + 1..];
        } else {
            break;
        }
    }
    out
}
