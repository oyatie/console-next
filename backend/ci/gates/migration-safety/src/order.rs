// SPDX-License-Identifier: LicenseRef-Proprietary
use crate::class::header;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn check(workspace_dir: &Path) -> Result<(), String> {
    let Some(base) = std::env::var_os("MIGRATION_BASE").filter(|base| !base.is_empty()) else {
        return Ok(());
    };
    let base = base.to_str().ok_or("MIGRATION_BASE must be UTF-8")?;
    let previous = migration_versions(workspace_dir, base)?;
    let current = migration_versions(workspace_dir, "HEAD")?;
    let mut violations = Vec::new();
    // Databases record each applied version with its checksum, so a migration on the base never changes. The fork point
    // is the base itself in CI, which merges the base first; a branch behind the base answers for its own changes.
    let fork = git(workspace_dir, &["merge-base", base, "HEAD"])?;
    for (file, (_, blob)) in &migration_versions(workspace_dir, fork.trim())? {
        let change = match current.get(file) {
            None => "was deleted or renamed",
            Some((_, current)) if current != blob => "was edited",
            Some(_) => continue,
        };
        violations.push(format!(
            "{}: a migration on {base} {change}; add a new migration instead",
            file.display()
        ));
    }
    let mut newest: BTreeMap<&Path, (&Path, i64)> = BTreeMap::new();
    for (file, &(version, _)) in &previous {
        let root = file.parent().unwrap_or_else(|| Path::new(""));
        newest
            .entry(root)
            .and_modify(|entry| {
                if version > entry.1 {
                    *entry = (file, version);
                }
            })
            .or_insert((file, version));
    }
    let shipped: BTreeSet<i64> = previous.values().map(|&(version, _)| version).collect();

    for (file, (version, _)) in &current {
        if previous.contains_key(file) {
            continue;
        }
        let root = file.parent().unwrap_or_else(|| Path::new(""));
        if let Some((latest_file, latest_version)) = newest.get(root)
            && version <= latest_version
        {
            violations.push(format!(
                "{}: added migration version {version} must sort after newest base version \
                 {latest_version} ({} on {base})",
                file.display(),
                latest_file.display()
            ));
        }
        // A contract added with its expand would ship before the expand has run under the previous release.
        let content = committed(workspace_dir, "HEAD", file)?;
        match header(&content, "-- contract-of:").as_slice() {
            [] => {}
            [expand]
                if !expand.is_empty() && expand.bytes().all(|digit| digit.is_ascii_digit()) =>
            {
                if !expand
                    .parse()
                    .is_ok_and(|expand: i64| shipped.contains(&expand))
                {
                    violations.push(format!(
                        "{}: contract-of {expand} must name a migration already in production, and {base} \
                         does not carry it; land the contract in a later release than its expand",
                        file.display()
                    ));
                }
            }
            _ => violations.push(format!(
                "{}: declare one -- contract-of: <expand version>, digits only",
                file.display()
            )),
        }
    }
    if violations.is_empty() {
        Ok(())
    } else {
        Err(violations.join("\n"))
    }
}

pub(crate) fn committed(root: &Path, revision: &str, file: &Path) -> Result<String, String> {
    git(root, &["show", &format!("{revision}:{}", file.display())])
}

fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    String::from_utf8(output.stdout).map_err(|error| error.to_string())
}

pub(crate) fn migration_versions(
    root: &Path,
    revision: &str,
) -> Result<BTreeMap<PathBuf, (i64, String)>, String> {
    let output = Command::new("git")
        .args(["ls-tree", "-r", "--full-name", "-z", revision, "--", "."])
        .current_dir(root)
        .output()
        .map_err(|error| format!("cannot read migration history at {revision}: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "cannot read migration history at {revision}: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let paths = String::from_utf8(output.stdout)
        .map_err(|error| format!("migration paths at {revision} must be UTF-8: {error}"))?;
    let mut versions = BTreeMap::new();
    for entry in paths.split('\0').filter(|entry| !entry.is_empty()) {
        // `<mode> <type> <object>\t<path>`: the object names the content.
        let (object, name) = entry
            .split_once('\t')
            .and_then(|(meta, name)| Some((meta.rsplit_once(' ')?.1, name)))
            .ok_or_else(|| format!("unreadable tree entry at {revision}: {entry}"))?;
        let file = Path::new(name);
        if file.extension().is_none_or(|ext| ext != "sql")
            || !file
                .components()
                .any(|part| part.as_os_str() == "migrations")
            || file
                .components()
                .any(|part| matches!(part.as_os_str().to_str(), Some("target" | ".git")))
        {
            continue;
        }
        let version = file
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.split_once('_'))
            .and_then(|(prefix, _)| prefix.parse::<i64>().ok())
            .ok_or_else(|| format!("invalid migration version at {revision}: {name}"))?;
        versions.insert(file.to_owned(), (version, object.to_owned()));
    }
    Ok(versions)
}
