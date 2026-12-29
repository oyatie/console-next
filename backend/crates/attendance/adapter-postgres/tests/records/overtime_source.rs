// SPDX-License-Identifier: LicenseRef-Proprietary
use super::save::{cell, save, scheduled};
use super::support::{TestAccessFuture, TestReads, World, key};
use console_attendance_adapter_postgres::{BoardReadAccess, verify_overtime_source};
use console_attendance_application::overtime::{
    OvertimeAction, OvertimeDecisionInput, OvertimeEvidenceKind, OvertimeWorkSource,
};
use sqlx::{PgPool, Postgres, Transaction};
use time::macros::date;
use uuid::Uuid;

fn allow<'a>(_: &'a mut Transaction<'_, Postgres>) -> TestAccessFuture<'a> {
    Box::pin(async { Ok(Box::new(|_| Ok(true)) as BoardReadAccess) })
}

pub(super) async fn verified(w: &World, s: &OvertimeWorkSource) -> bool {
    let mut tx = w.owner.begin().await.unwrap();
    sqlx::query("SET LOCAL ROLE console_rt")
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query("SELECT set_config('app.current_org',$1,true)")
        .bind(w.org.to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
    verify_overtime_source(&mut tx, w.org, s).await.unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn settlement_source_requires_current_entry_exact_decision_coverage_and_paid_work(
    owner: PgPool,
) {
    let w = scheduled(owner).await;
    let caller = w.hr();
    let date = date!(2026 - 10 - 06);
    let employee = w.people[0];
    // rls-arming: ok owner links the signed actor to their employee for this test.
    sqlx::query("UPDATE users SET employee_id=$1 WHERE id=$2 AND org_id=$3")
        .bind(w.people[1])
        .bind(w.admin)
        .bind(w.org)
        .execute(&w.owner)
        .await
        .unwrap();
    w.store
        .save_entries(&caller, &key(), save(vec![cell(&w, 0, date, "9-20")]))
        .await
        .unwrap();
    // rls-arming: ok owner seeds a signed prior rejection that predates the recorded shift.
    let rejection:Uuid=sqlx::query_scalar("INSERT INTO attendance_overtime_approvals
        (org_id,employee_id,work_date,from_minutes,to_minutes,approver_employee_id,method_code,evidence,recorded_by,recorded_at,decision_kind,decision_reason,idempotency_key,request_fingerprint)
        VALUES ($1,$2,$3,1080,1150,$4,'IN_APP','[]',$5,'2026-10-05T01:00:00Z','PRIOR_REJECTED','Application rejected','prior-rejection-test',repeat('a',64)) RETURNING id")
        .bind(w.org).bind(employee).bind(date).bind(w.people[1]).bind(w.admin).fetch_one(&w.owner).await.unwrap();
    let register = w
        .store
        .overtime_decisions(&caller, employee, date, allow)
        .await
        .unwrap();
    let disputed = register
        .sources
        .iter()
        .find(|r| r.from_minutes == 1080)
        .unwrap();
    assert_eq!(
        (
            disputed.to_minutes,
            disputed.settlement_state,
            disputed.prior_rejection_id,
            disputed.prior_rejection_reason.as_deref()
        ),
        (
            1150,
            "DISPUTED",
            Some(rejection),
            Some("Application rejected")
        )
    );
    assert!(disputed.recognised && disputed.evidence_id.is_none());
    let cmd = OvertimeDecisionInput {
        work_date: date,
        from_minutes: 1080,
        to_minutes: 1150,
        action: OvertimeAction::PostApproved,
        reason: "Confirmed extra shift".into(),
        non_work: None,
        cancels_id: None,
    };
    let (decision, _) = w
        .store
        .decide_overtime(&caller, employee, &key(), cmd.clone(), allow)
        .await
        .unwrap();
    let month = w
        .store
        .person_month(&caller, employee, "2026-10".into())
        .await
        .unwrap();
    let entry = month
        .days
        .iter()
        .find(|d| d.date == date)
        .unwrap()
        .entry
        .as_ref()
        .unwrap()
        .id;
    let source = OvertimeWorkSource {
        employee_id: employee,
        work_date: date,
        entry_id: entry,
        from_minutes: 1100,
        to_minutes: 1150,
        evidence_kind: OvertimeEvidenceKind::Decision,
        evidence_id: decision,
    };
    let register = w
        .store
        .overtime_decisions(&caller, employee, date, allow)
        .await
        .unwrap();
    let approved = register
        .sources
        .iter()
        .find(|r| r.from_minutes == 1080)
        .unwrap();
    assert_eq!(
        (
            approved.settlement_state,
            approved.evidence_id,
            approved.prior_rejection_id,
            approved.entry_id
        ),
        ("APPROVED", Some(decision), Some(rejection), entry)
    );
    assert_eq!(approved.pay_components, ["OVERTIME"]);
    let mut tx = w.owner.begin().await.unwrap();
    sqlx::query("SET LOCAL ROLE console_rt")
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query("SELECT set_config('app.current_org',$1,true)")
        .bind(w.org.to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
    let mut stale = source.clone();
    stale.entry_id = Uuid::new_v4();
    let mut unworked = source.clone();
    unworked.work_date = date!(2026 - 09 - 08);
    let paid = (&source, "OVERTIME");
    for (claims, valid) in [
        (vec![paid], true),
        (vec![(&source, "HOLIDAY")], false),
        (vec![(&source, "NIGHT")], false),
        (vec![paid, paid], true),
        (vec![paid, (&stale, "OVERTIME")], false),
        (vec![(&stale, "OVERTIME"), paid], false),
        (vec![(&unworked, "OVERTIME"), paid], false),
    ] {
        assert_eq!(
            console_attendance_adapter_postgres::verify_overtime_components(
                &mut tx, w.org, &claims
            )
            .await
            .unwrap(),
            valid,
            "{claims:?}"
        );
    }
    tx.rollback().await.unwrap();
    assert!(verified(&w, &source).await);
    for invalid in [
        OvertimeWorkSource {
            entry_id: Uuid::new_v4(),
            ..source.clone()
        },
        OvertimeWorkSource {
            evidence_kind: OvertimeEvidenceKind::ExceptionResolution,
            ..source.clone()
        },
        OvertimeWorkSource {
            to_minutes: 1160,
            ..source.clone()
        },
        OvertimeWorkSource {
            employee_id: w.people[2],
            ..source.clone()
        },
    ] {
        assert!(!verified(&w, &invalid).await);
    }
    let mut changed = cell(&w, 0, date, "9-19");
    changed.base_entry_id = Some(entry);
    w.store
        .save_entries(&caller, &key(), save(vec![changed]))
        .await
        .unwrap();
    assert!(!verified(&w, &source).await);
    let month = w
        .store
        .person_month(&caller, employee, "2026-10".into())
        .await
        .unwrap();
    let current = month
        .days
        .iter()
        .find(|d| d.date == date)
        .unwrap()
        .entry
        .as_ref()
        .unwrap()
        .id;
    let shorter = OvertimeWorkSource {
        entry_id: current,
        to_minutes: 1140,
        ..source.clone()
    };
    assert!(
        !verified(
            &w,
            &OvertimeWorkSource {
                entry_id: current,
                ..source
            }
        )
        .await
    );
    assert!(verified(&w, &shorter).await);
    let reverse = OvertimeDecisionInput {
        action: OvertimeAction::Cancel,
        cancels_id: Some(decision),
        ..cmd
    };
    w.store
        .decide_overtime(&caller, employee, &key(), reverse, allow)
        .await
        .unwrap();
    assert!(!verified(&w, &shorter).await);
}
