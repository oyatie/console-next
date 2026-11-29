// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn completed_count_uses_approval_period_priority_weights_and_exclusions(pool: PgPool) {
    console_platform_request_context::scope_org(console_kernel_core::OrgId::one(), async move {
        let seeded = seed_golden_dataset(&pool).await;
        let report = company_report(&pool).await;
        let company = report.rollup(&KpiRollupScope::Company).unwrap();

        assert_eq!(company.completed_count, 3);
        assert_eq!(company.weighted_completed_points, 6);
        assert!(company.work_order_ids.contains(&seeded.p1_completed));
        assert!(
            company
                .work_order_ids
                .contains(&seeded.p2_revoked_exclusion_completed)
        );
        assert!(company.work_order_ids.contains(&seeded.p3_completed));
        assert!(!company.work_order_ids.contains(&seeded.p1_boolean_excluded));
        assert!(!company.work_order_ids.contains(&seeded.p2_active_exclusion));
        assert!(!company.work_order_ids.contains(&seeded.p1_outside_period));
    })
    .await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn streamed_report_counts_every_source_row_beyond_the_old_register_cap(pool: PgPool) {
    console_platform_request_context::scope_org(OrgId::one(), async move {
        let seeded = seed_golden_dataset(&pool).await;
        sqlx::query("INSERT INTO regular_inspection_schedules(branch_id,equipment_id,mechanic_id,cycle,interval_days,due_date,status,created_by,org_id,created_at,updated_at)
             SELECT $1,$2,$3,'MONTHLY',30,DATE '1980-01-01'+n,'SCHEDULED',$3,$4,now(),now() FROM generate_series(0,10000) n")
             .bind(seeded.branch_a.as_uuid()).bind(seeded.equipment_a).bind(seeded.tech_a.as_uuid())
             .bind(OrgId::one().as_uuid()).execute(&pool).await.unwrap();
        let repo=PgKpiRepository::new(console_platform_test_support::runtime_role_pool(&pool).await);
        let report=repo.query_summary(KpiQuery {
            period:Period{start:datetime!(1980-01-01 00:00 UTC),end:datetime!(2010-01-01 00:00 UTC)},
            audience: BranchScope::single(seeded.branch_a).into(),scope:KpiScope::Company,
        }).await.unwrap();
        let company=report.rollup(&KpiRollupScope::Company).unwrap();
        assert_eq!(company.inspection_schedule_due_count,10001);
        assert_eq!(company.inspection_schedule_completed_count,0);
        assert_eq!(company.inspection_plan_completion_bps,Some(0));
        assert!(company.work_order_ids.is_empty());
        assert_eq!(report.rollup(&KpiRollupScope::Technician(seeded.tech_a)).unwrap().inspection_schedule_due_count,10001);
    }).await;
}
