// SPDX-License-Identifier: LicenseRef-Proprietary
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub(super) fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    if !dir.exists() {
        return;
    }
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

/// Discover every crate under `backend/crates` and `backend/app` whose `src/`
/// extracts `Extension<...Principal>` (excluding `crates/platform/request-context`).
pub(super) fn crates_extracting_principal(backend_dir: &Path) -> BTreeMap<String, PathBuf> {
    let mut crate_dirs = vec![backend_dir.join("app")];
    collect_crate_dirs(&backend_dir.join("crates"), &mut crate_dirs);
    let mut found = BTreeMap::new();
    for crate_dir in crate_dirs {
        let rel = crate_dir
            .strip_prefix(backend_dir)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if rel == "crates/platform/request-context" {
            continue;
        }
        let mut files = Vec::new();
        collect_rs_files(&crate_dir.join("src"), &mut files);
        if files
            .iter()
            .any(|f| has_principal_extension(&fs::read_to_string(f).unwrap()))
        {
            found.insert(rel, crate_dir);
        }
    }
    found
}

fn collect_crate_dirs(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if !path.is_dir() {
            continue;
        }
        if path.join("Cargo.toml").is_file() && path.join("src").is_dir() {
            out.push(path);
        } else {
            collect_crate_dirs(&path, out);
        }
    }
}

pub(super) fn has_principal_extension(source: &str) -> bool {
    let prod = strip_cfg_test(source);
    let mut rest = prod.as_str();
    while let Some(idx) = rest.find("Extension<") {
        let after = &rest[idx + "Extension<".len()..];
        if let Some(end) = after.find('>') {
            if after[..end].ends_with("Principal") {
                return true;
            }
        }
        rest = after;
    }
    false
}

pub(super) fn has_optional_principal_extension(source: &str) -> bool {
    let collapsed: String = strip_cfg_test(source)
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    collapsed.contains("Option<Extension<Principal>>")
        || collapsed.contains("Option<Extension<console_platform_authz::Principal>>")
        || collapsed.contains("Option<axum::Extension<Principal>>")
        || collapsed.contains("Option<axum::Extension<console_platform_authz::Principal>>")
}

/// Remove `#[cfg(test)]` items (inline `mod tests { ... }` or external `mod foo;`)
/// without truncating production code that follows.
fn strip_cfg_test(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut pos = 0;
    let bytes = source.as_bytes();
    while let Some(rel) = source[pos..].find("#[cfg(test)]") {
        let start = pos + rel;
        out.push_str(&source[pos..start]);
        let mut cursor = start + "#[cfg(test)]".len();
        loop {
            while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
                cursor += 1;
            }
            if source[cursor..].starts_with("#[") {
                if let Some(end) = source[cursor..].find(']') {
                    cursor += end + 1;
                    continue;
                }
            }
            break;
        }
        let mut i = cursor;
        let mut next = source.len();
        while i < bytes.len() {
            match bytes[i] {
                b';' => {
                    next = i + 1;
                    break;
                }
                b'{' => {
                    next = find_matching_brace(source, i).map_or(source.len(), |c| c + 1);
                    break;
                }
                _ => i += 1,
            }
        }
        pos = next;
    }
    out.push_str(&source[pos..]);
    out
}

#[derive(Debug)]
pub(super) struct RouterFn {
    pub(super) file: PathBuf,
    pub(super) visibility: String,
    pub(super) name: String,
    pub(super) body: String,
}

/// Extract every multi-line `pub fn` / `pub(crate) fn` returning stateless
/// `-> Router` (ignoring `-> Router<State>`) together with its brace-matched body.
pub(super) fn extract_stateless_router_fns(file: &Path, source: &str) -> Vec<RouterFn> {
    let prod = strip_cfg_test(source);
    let prod = prod.as_str();
    let bytes = prod.as_bytes();
    let mut results = Vec::new();
    let mut pos = 0;
    while let Some(offset) = prod[pos..].find("pub") {
        let start = pos + offset;
        if start > 0 && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'_') {
            pos = start + 3;
            continue;
        }
        let after_pub = &prod[start..];
        let (vis, after_vis) = if let Some(r) = after_pub.strip_prefix("pub(crate) fn ") {
            ("pub(crate)", r)
        } else if let Some(r) = after_pub.strip_prefix("pub fn ") {
            ("pub", r)
        } else {
            pos = start + 3;
            continue;
        };
        let fn_name: String = after_vis
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        let header_start = start + (after_pub.len() - after_vis.len());
        let Some(brace_rel) = find_fn_body_brace(&prod[header_start..]) else {
            pos = header_start + fn_name.len().max(1);
            continue;
        };
        let body_open = header_start + brace_rel;
        if let Some(body_close) = find_matching_brace(prod, body_open) {
            if returns_exact_router(&prod[header_start..body_open]) {
                results.push(RouterFn {
                    file: file.to_path_buf(),
                    visibility: vis.to_owned(),
                    name: fn_name,
                    body: prod[body_open + 1..body_close].to_owned(),
                });
            }
            pos = body_close + 1;
        } else {
            pos = body_open + 1;
        }
    }
    results
}

fn find_fn_body_brace(s: &str) -> Option<usize> {
    let (mut paren, mut angle) = (0_usize, 0_usize);
    let bytes = s.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            b'(' => paren += 1,
            b')' => paren = paren.saturating_sub(1),
            b'<' if paren == 0 => angle += 1,
            b'>' if paren == 0 && (i == 0 || bytes[i - 1] != b'-') => {
                angle = angle.saturating_sub(1)
            }
            b'{' if paren == 0 && angle == 0 => return Some(i),
            b';' if paren == 0 && angle == 0 => return None,
            _ => {}
        }
    }
    None
}

fn returns_exact_router(sig: &str) -> bool {
    sig.split("->")
        .nth(1)
        .map(|r| r.split("where").next().unwrap_or(r).trim())
        .is_some_and(|r| matches!(r, "Router" | "axum::Router"))
}

fn find_matching_brace(s: &str, open_idx: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    let (mut depth, mut i) = (0_usize, open_idx);
    while i < bytes.len() {
        match bytes[i] {
            b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'/' => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'"' => {
                i += 1;
                while i < bytes.len() {
                    if bytes[i] == b'\\' {
                        i += 2;
                        continue;
                    }
                    if bytes[i] == b'"' {
                        break;
                    }
                    i += 1;
                }
            }
            b'{' => depth += 1,
            b'}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}
