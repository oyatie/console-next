// SPDX-License-Identifier: LicenseRef-Proprietary
use super::{
    Deserialize, GateParseError, GateStatement, NonZeroU64, Value, is_valid_sha256_digest,
    parse_gate_statement,
};

#[derive(Deserialize)]
struct ProductionAdmission {
    artifact: String,
    image: String,
    revision: String,
    bake: String,
}

/// The read-only host spool indexes a verified deployment artifact by the
/// image in its bundle. Retain the original subject for evidence consumers.
pub fn parse_production_admission(
    raw: &str,
    admission: &str,
    digest: &str,
) -> Result<GateStatement, GateParseError> {
    const IMAGE: &str = "ghcr.io/oyatie/console-next/console";
    let mismatch = || GateParseError("production admission does not match release".to_owned());
    let a: ProductionAdmission = serde_json::from_str(admission).map_err(|_| mismatch())?;
    let artifact = a.artifact.strip_prefix("oci://").ok_or_else(mismatch)?;
    let deploy = artifact
        .strip_prefix(&format!("{IMAGE}-deploy@"))
        .ok_or_else(mismatch)?;
    let mut stmt = parse_gate_statement(raw, Some(deploy))?;
    let p = &stmt.predicate;
    let run = p
        .runner
        .url
        .as_deref()
        .and_then(|url| url.strip_prefix("https://github.com/oyatie/console-next/actions/runs/"))
        .and_then(|id| id.strip_suffix("/attempts/1"))
        .and_then(|id| id.parse::<NonZeroU64>().ok());
    if !is_valid_sha256_digest(digest)
        || a.image != format!("{IMAGE}@{digest}")
        || stmt.subject.len() != 1
        || stmt.release_image(deploy).as_deref() != Some(artifact)
        || a.bake != p.bake
        || a.revision.len() != 40
        || a.revision == "0".repeat(40)
        || !a
            .revision
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        || !["backend", "web"]
            .iter()
            .all(|k| p.inputs.get(*k).and_then(Value::as_str) == Some(&a.revision))
        || p.inputs.contains_key("infra")
        || p.runner.kind != "gha"
        || run.is_none()
        || p.approver.is_some()
        || !p.issued_at.is_some_and(|issued| issued > 0)
    {
        return Err(mismatch());
    }
    stmt.admitted_image = Some(a.image);
    if !stmt.promotion_gates_pass() {
        return Err(mismatch());
    }
    Ok(stmt)
}

impl GateStatement {
    pub fn promotion_gates_pass(&self) -> bool {
        const COMMON: [&str; 6] = [
            "code-gates",
            "api-compat",
            "sbom",
            "scan",
            "smoke",
            "codeql",
        ];
        let gates = &self.predicate.gates;
        let mut names = std::collections::BTreeSet::new();
        if !gates.iter().all(|g| {
            names.insert(g.name.as_str())
                && (g.result == "pass" || (g.name == "repro" && g.result == "skip"))
        }) {
            return false;
        }
        // The host also signs candidate and rehearsal gates; its weekly reproducibility check may skip.
        COMMON.iter().all(|name| names.contains(name))
            && if self.admitted_image.is_some() {
                const SUITES: [&str; 3] = ["db-tests", "e2e-live", "route-load"];
                names.len() == COMMON.len() + SUITES.len()
                    && SUITES.iter().all(|suite| names.contains(suite))
                    && self.predicate.suites.as_ref().is_some_and(|runs| {
                        runs.iter().all(|r| {
                            r["run_attempt"] == 1
                                && r["id"].as_u64().is_some_and(|id| id > 0)
                                && r["workflow"]
                                    .as_str()
                                    .and_then(|w| w.strip_suffix(".yml"))
                                    .is_some_and(|name| SUITES.contains(&name))
                        }) && SUITES
                            .iter()
                            .all(|s| runs.iter().any(|r| r["workflow"] == format!("{s}.yml")))
                    })
            } else if self.predicate.suites.is_some() {
                false
            } else if self.predicate.inputs.contains_key("infra") {
                names.contains("candidate") && names.contains("rehearse")
            } else {
                names.len() == COMMON.len()
            }
    }
}
