// SPDX-License-Identifier: LicenseRef-Proprietary
use console_gate_audit_coverage::check_source_tree;
use std::fs;

#[test]
fn gate_passes_a_handler_through_the_phase_locking_audit_wrapper()
-> Result<(), Box<dyn std::error::Error>> {
    let ws = std::env::temp_dir().join(format!("phase-audits-{}", std::process::id()));
    fs::create_dir_all(ws.join("app/src"))?;
    fs::write(
        ws.join("app/src/own_record.rs"),
        r#"
// console-gate: state-changing-handler
pub async fn create(pool: &PgPool, org: OrgId) -> Result<Value, Error> {
    with_phase_audits(pool, org, move |tx| Box::pin(async move {
        sqlx::query("UPDATE users SET employee_id = $1").execute(tx.as_mut()).await?;
        Ok((json!({}), vec![event]))
    })).await
}
"#,
    )?;

    let result = check_source_tree(&ws);
    assert!(
        result.passed(),
        "expected a with_phase_audits handler to pass, got {:#?}",
        result.violations
    );
    Ok(())
}
