// SPDX-License-Identifier: LicenseRef-Proprietary
//! Every `auth.*` act the program writes is either an access record or a change of somebody's way to sign in.
use super::*;
use std::collections::BTreeSet;
use std::path::Path;

/// They say who changed what and stay as long as the company is a customer.
const CHANGES: [&str; 13] = [
    "auth.bootstrap.issue",
    "auth.coldstart.seed",
    "auth.otp.issue",
    "auth.passkey.admin_reset",
    "auth.passkey.enroll_handoff_issued",
    "auth.passkey.register",
    "auth.passkey.rename",
    "auth.passkey.revoke",
    "auth.passkey.revoke_all",
    "auth.recovery_challenge.issue",
    "auth.recovery_codes.generate",
    "auth.recovery_contact.upsert",
    "auth.refresh.revoke_all",
];
/// A setting, a line of the server's log and the name a refused try gives its door carry the same prefix.
const NO_ACTS: [&str; 3] = [
    "auth.credential_reset",
    "auth.idle_timeout_minutes",
    "auth.jwt.unknown_kid",
];

fn acts(folder: &Path, found: &mut BTreeSet<String>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            if !["tests", "target", "node_modules"]
                .contains(&path.file_name().unwrap().to_str().unwrap())
            {
                acts(&path, found);
            }
        } else if path
            .extension()
            .is_some_and(|kind| kind == "rs" || kind == "sql")
        {
            let text = std::fs::read_to_string(&path).unwrap();
            for quote in ['"', '\''] {
                let prefix = format!("{quote}auth.");
                found.extend(text.split(&prefix).skip(1).filter_map(|rest| {
                    let (act, _) = rest.split_once(quote)?;
                    let plain = |c: char| c.is_ascii_lowercase() || c == '_' || c == '.';
                    (!act.is_empty() && act.chars().all(plain)).then(|| format!("auth.{act}"))
                }));
            }
        }
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn every_sign_in_act_has_its_retention(owner: PgPool) {
    let backend = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let mut found = BTreeSet::new();
    acts(&backend.join("crates"), &mut found);
    acts(&backend.join("app"), &mut found);
    found.retain(|act| !NO_ACTS.contains(&act.as_str()));
    let found: Vec<String> = found.into_iter().collect();
    let without: Vec<String> = sqlx::query_scalar(
        "SELECT act FROM unnest($1::text[]) act WHERE audit_row_rule(act, NULL) IS DISTINCT FROM 'audit.access_log.retention' ORDER BY act COLLATE \"C\"",
    )
    .bind(&found)
    .fetch_all(&owner)
    .await
    .unwrap();
    assert!(found.len() > without.len() + 15, "{found:?}");
    assert_eq!(
        without, CHANGES,
        "an access record belongs into audit_row_rule, a change into CHANGES"
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_change_of_rights_has_the_retention_of_one(owner: PgPool) {
    let without: Vec<String> = sqlx::query_scalar(
        "SELECT act FROM unnest($1::text[]) act WHERE audit_row_rule(act, NULL) IS DISTINCT FROM 'audit.permission_change.retention'",
    )
    .bind(["access.grants.apply", "access.role.update", "account_link.approved", "ops_holder.designate", "ops_holder.release"].as_slice())
    .fetch_all(&owner)
    .await
    .unwrap();
    assert_eq!(without, [""; 0]);
}
