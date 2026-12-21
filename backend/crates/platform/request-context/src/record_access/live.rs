// SPDX-License-Identifier: LicenseRef-Proprietary
//! Reads decided on the account's live grants, as a write's own check reads them: a built-in role on the session
//! counts for nothing here.

use console_platform_authz::access::{NodeKind, NodePath, NodeRef, load_active_access_slice};
use console_platform_authz::cedar_pbac::visible::load_facts;
use console_platform_authz::{Feature, Principal};
use console_platform_db::{DbError, with_org_conn};
use sqlx::PgPool;
use uuid::Uuid;

/// Whether the account holds `feature` over the whole tenant through its grants now. Any failure reads as no.
pub async fn tenant_wide_now(pool: &PgPool, principal: &Principal, feature: Feature) -> bool {
    let (org, account) = (principal.org_id, *principal.user_id.as_uuid());
    with_org_conn::<_, _, DbError>(pool, org, move |tx| {
        Box::pin(async move {
            let key = feature.as_str();
            let now = time::OffsetDateTime::now_utc();
            let Ok(slice) = load_active_access_slice(tx, org, account, now).await else {
                return Ok(false);
            };
            if slice.allows(key, &NodePath::tenant(org)).unwrap_or(false) {
                return Ok(true);
            }
            // The tenant's ops account holds every key without a grant row.
            let Ok(facts) = load_facts(tx, org, account).await else {
                return Ok(false);
            };
            let tenant = NodeRef {
                kind: NodeKind::Tenant,
                id: *org.as_uuid(),
            };
            Ok(facts.authorize(key, tenant).unwrap_or(false))
        })
    })
    .await
    .unwrap_or(false)
}

/// Each bulk-job act and the key whose tenant-wide holders read its jobs, as their REST reads admit them.
/// The HR crate's tests hold it equal to its own acts, so a new act cannot go dark on live streams.
pub const BULK_JOB_KEYS: [(&str, Feature); 2] = [
    ("setup_delete", Feature::EmployeeDirectoryManage),
    ("exit_report", Feature::ExitCaseReport),
];

/// The acts whose jobs the account reads through its live tenant-wide grants: a stream's doors to their progress.
pub async fn bulk_job_acts(pool: &PgPool, principal: &Principal) -> Vec<&'static str> {
    let mut acts = Vec::new();
    for (act, feature) in BULK_JOB_KEYS {
        if tenant_wide_now(pool, principal, feature).await {
            acts.push(act);
        }
    }
    acts
}

/// A bulk job's receipt reaches its submitter and a holder of its act's key over the whole tenant, as its REST reads
/// admit them.
pub(super) async fn bulk_job(pool: &PgPool, principal: &Principal, id: &str) -> bool {
    let Ok(id) = Uuid::parse_str(id) else {
        return false;
    };
    let org = principal.org_id;
    let submitter = with_org_conn::<_, _, DbError>(pool, org, move |tx| {
        Box::pin(async move {
            Ok(sqlx::query_as::<_, (Uuid, String)>(
                "SELECT requested_by, act FROM employee_bulk_jobs WHERE org_id = $1 AND id = $2",
            )
            .bind(org.as_uuid())
            .bind(id)
            .fetch_optional(tx.as_mut())
            .await?)
        })
    })
    .await;
    let key = |act: &str| {
        BULK_JOB_KEYS
            .iter()
            .find(|(known, _)| *known == act)
            .map(|&(_, feature)| feature)
    };
    match submitter {
        Ok(Some((by, _))) if by == *principal.user_id.as_uuid() => true,
        Ok(Some((_, act))) => match key(&act) {
            Some(feature) => tenant_wide_now(pool, principal, feature).await,
            None => false,
        },
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use console_kernel_core::{BranchScope, UserId};
    use console_platform_authz::{Feature, Principal, Role};
    use console_platform_test_support::MIGRATOR;
    use sqlx::PgPool;
    use uuid::Uuid;

    use super::super::access_tests::Fixture;
    use super::tenant_wide_now;

    /// The directory's edit grant over the whole tenant, as the access screens record one.
    async fn grant(f: &Fixture, account: UserId) {
        let (org, role, by) = (*f.org.as_uuid(), Uuid::new_v4(), *f.actor.as_uuid());
        for sql in [
            "INSERT INTO access_roles (org_id,id,name_ko,status,version,created_by) VALUES ($1,$2,'directory editor','ACTIVE',1,$3)",
            "INSERT INTO access_role_versions (org_id,role_id,version,name_ko,status,change_mode,created_by) VALUES ($1,$2,1,'directory editor','ACTIVE','SETUP',$3)",
        ] {
            sqlx::query(sql)
                .bind(org)
                .bind(role)
                .bind(by)
                .execute(&f.owner)
                .await
                .unwrap(); // rls-arming: ok owner fixture
        }
        sqlx::query("INSERT INTO access_role_lines (org_id,role_id,version,domain,levels) VALUES ($1,$2,1,'hr_basic',ARRAY['view','edit'])")
            .bind(org).bind(role).execute(&f.owner).await.unwrap(); // rls-arming: ok owner fixture
        sqlx::query("INSERT INTO access_grants (org_id,account_id,role_id,scope_kind,valid_from,effective_in_setup,change_mode,reason_code,granted_by) VALUES ($1,$2,$3,'TENANT',now()-interval '1 day',true,'SETUP','TEST',$4)")
            .bind(org).bind(account.as_uuid()).bind(role).bind(by).execute(&f.owner).await.unwrap(); // rls-arming: ok owner fixture
    }

    #[sqlx::test(migrator = "MIGRATOR")]
    async fn a_bulk_job_reaches_its_submitter_and_a_live_tenant_wide_grant_never_a_built_in_role_alone(
        pool: PgPool,
    ) {
        let f = Fixture::new(pool).await;
        let job: Uuid = sqlx::query_scalar(
            "INSERT INTO employee_bulk_jobs (org_id,act,idempotency_key,request_fingerprint,params,requested_by,principal,authority,total) \
             VALUES ($1,'setup_delete',$2,repeat('a',64),'{}',$3,'{}','0:0',1) RETURNING id",
        )
        .bind(f.org.as_uuid())
        .bind(Uuid::new_v4().to_string())
        .bind(f.actor.as_uuid())
        .fetch_one(&f.owner)
        .await
        .unwrap(); // rls-arming: ok owner fixture
        let reads = |p: Principal, id: String| {
            let rt = f.rt.clone();
            async move { super::super::may_read(&rt, &p, "employee_bulk_job", &id, None).await }
        };
        let role_only = Principal::new(
            f.reader,
            f.org,
            BTreeSet::from([Role::SuperAdmin]),
            BranchScope::All,
        );
        assert!(!tenant_wide_now(&f.rt, &role_only, Feature::EmployeeDirectoryManage).await);
        assert!(!reads(role_only.clone(), job.to_string()).await);
        grant(&f, f.reader).await;
        assert!(reads(role_only.clone(), job.to_string()).await);
        assert!(!reads(role_only, Uuid::new_v4().to_string()).await);
        // Its submitter, whatever grant they hold: a branch manager follows the job they sent.
        let submitter = Principal::new(f.actor, f.org, BTreeSet::new(), BranchScope::All);
        assert!(reads(submitter.clone(), job.to_string()).await);
        assert!(!reads(submitter, Uuid::new_v4().to_string()).await);
    }
}
