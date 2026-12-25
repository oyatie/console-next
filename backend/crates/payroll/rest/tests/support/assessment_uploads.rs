// SPDX-License-Identifier: LicenseRef-Proprietary
//! Two runs that list the same people, and an upload to each that claims their insurance month.
use super::*;
use console_platform_test_support::overlap::overlap;

struct Shop {
    pool: PgPool,
    rt: PgPool,
    keys: Keys,
    token: String,
    people: [Uuid; 2],
    runs: [Uuid; 2],
    body: Value,
}

impl Shop {
    /// The runs' lines are stored in opposite order.
    async fn open(pool: PgPool) -> Self {
        let (keys, rt) = (Keys::generate(), runtime_role_pool(&pool).await);
        let org = OrgId::one();
        seed_org(&pool, org).await;
        let actor = seed_user(&pool, org, "EXECUTIVE", None).await;
        pay_view::grant_manage(&pool, org, actor, None).await;
        let token = keys.token(&pool, actor, org, "EXECUTIVE").await;
        let people = [
            seed_employee(&pool, org, "Alice").await,
            seed_employee(&pool, org, "Bob").await,
        ];
        let place = Uuid::new_v4();
        sqlx::query("WITH entity AS (INSERT INTO legal_entities (org_id,id,biz_kind,created_change_mode) VALUES ($1,$2,'CORPORATION','MIGRATION'))
            INSERT INTO workplaces (org_id,id,legal_entity_id,needs_confirmation,created_change_mode) VALUES ($1,$2,$2,true,'MIGRATION')")
            .bind(org.as_uuid()).bind(place).execute(&pool).await.unwrap();
        seed_period_lock(&pool, org).await;
        let runs = [
            seed_run(&pool, org, actor).await,
            seed_run(&pool, org, actor).await,
        ];
        for (run, order) in [(runs[0], [0, 1]), (runs[1], [1, 0])] {
            for person in order {
                sqlx::query("INSERT INTO payroll_draft_lines (org_id,run_id,employee_id,employee_source_key,employee_display_name,employee_company,attendance_event_count,legal_entity_id,workplace_id)
                    VALUES ($1,$2,$3,$3::text,'Person','SAE',1,$4,$4)")
                    .bind(org.as_uuid()).bind(run).bind(people[person]).bind(place).execute(&pool).await.unwrap();
            }
        }
        let month: String = sqlx::query_scalar(
            "UPDATE payroll_draft_runs SET status='ATTENDANCE_CLOSED' WHERE id = ANY($1) RETURNING to_char(period_end,'YYYY-MM')",
        )
        .bind(runs)
        .fetch_one(&pool)
        .await
        .unwrap();
        let rows = people.map(|person| json!({"employee_id":person,"expected_revision":0,"source_ref":"JUNE-PAY",
            "payroll":{"monthly_gross_pay_won":3000000,
                "nts_tax_row":{"table_version":"reviewed","monthly_income_tax_won":74350,"local_income_tax_won":7430},
                "employer_insurance":{"legal_entity_id":place,"workplace_id":place,"assessment_month":month,"evidence_ref":"AGENCY",
                    "employment_stabilization":{"method":"PUBLISHED","assessment_base_won":2000000,"employer_class":"BELOW150"}}}}));
        let body = json!({ "wage_sources": rows });
        Self {
            pool,
            rt,
            keys,
            token,
            people,
            runs,
            body,
        }
    }

    async fn upload(&self, n: usize) -> (StatusCode, Value) {
        let path = format!("/api/v1/payroll/runs/{}/wage-sources", self.runs[n]);
        let body = Some(self.body.clone());
        send(&self.rt, &self.keys, "POST", &path, &self.token, body).await
    }

    /// Everything an upload writes: the run and its lines as they are, with the claims, and how
    /// many pay sources, calculations and audit entries it has.
    async fn kept(&self, n: usize) -> (String, [i64; 3]) {
        let (rows, sources, calculations, entries) = sqlx::query_as(
            "SELECT r::text || (SELECT string_agg(l::text, ' ' ORDER BY l.id) FROM payroll_draft_lines l WHERE l.run_id = r.id),
                    (SELECT count(*) FROM payroll_wage_sources s WHERE s.run_id = r.id),
                    (SELECT count(*) FROM payroll_line_calculations c WHERE c.run_id = r.id),
                    (SELECT count(*) FROM audit_events a WHERE a.target_id = r.id::text)
             FROM payroll_draft_runs r WHERE r.id = $1",
        )
        .bind(self.runs[n])
        .fetch_one(&self.pool)
        .await
        .unwrap();
        (rows, [sources, calculations, entries])
    }
}

/// Read as stored, each upload first claims the person the other needs last: the database ends one
/// of them, which says that somebody else is uploading and leaves its run as it was.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn two_uploads_that_hold_each_others_people_end_in_one_refusal(pool: PgPool) {
    sqlx::raw_sql("DO $$ BEGIN EXECUTE format('ALTER DATABASE %I SET enable_indexscan = off', current_database());
        EXECUTE format('ALTER DATABASE %I SET enable_bitmapscan = off', current_database()); END $$")
        .execute(&pool).await.unwrap();
    let shop = Shop::open(pool.clone()).await;
    let before = [shop.kept(0).await, shop.kept(1).await];
    // The first upload stops between its two people until the second waits for it.
    let mut held = pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM payroll_draft_lines WHERE run_id=$1 AND employee_id=$2 FOR UPDATE")
        .bind(shop.runs[0])
        .bind(shop.people[1])
        .execute(held.as_mut())
        .await
        .unwrap();
    let beside = overlap(&pool, held, shop.upload(0), shop.upload(1)).await;
    assert!(beside.overlapped, "the first upload did not wait");
    let answers = [beside.first, beside.second];
    let refused = usize::from(answers[0].0 == StatusCode::OK);
    let (status, answer) = &answers[refused];
    assert_eq!(*status, StatusCode::CONFLICT, "{answer}");
    assert_eq!(answer["error"]["code"], "payroll_upload_in_progress");
    assert_eq!(shop.kept(refused).await, before[refused]);
    let stored = 1 - refused;
    assert_eq!(answers[stored].0, StatusCode::OK, "{}", answers[stored].1);
    let entries = before[stored].1[2] + 1;
    assert_eq!(shop.kept(stored).await.1, [2, 2, entries]);
    // Had both claimed in one order, the second would only have waited, and a deadlock been met by nobody.
    let mut met = 0_i64;
    for _ in 0..60 {
        met = sqlx::query_scalar(
            "SELECT deadlocks FROM pg_stat_database WHERE datname = current_database()",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        if met > 0 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
    assert_eq!(met, 1, "the uploads claimed their people in one order");
}

/// Of what can end a claim, only a deadlock and the end of the wait say that somebody else is
/// uploading: a statement cut short or a rule broken stays the server's own, logged failure.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn only_a_claim_that_another_upload_holds_up_is_refused_for_it(pool: PgPool) {
    let shop = Shop::open(pool.clone()).await;
    let before = shop.kept(0).await;
    let (conflict, failure) = (StatusCode::CONFLICT, StatusCode::INTERNAL_SERVER_ERROR);
    for (state, status, code) in [
        ("40P01", conflict, "payroll_upload_in_progress"),
        ("55P03", conflict, "payroll_upload_in_progress"),
        ("40001", failure, "internal"),
        ("57014", failure, "internal"),
        ("23514", failure, "internal"),
    ] {
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "CREATE OR REPLACE FUNCTION stop() RETURNS trigger LANGUAGE plpgsql AS
                 $$ BEGIN RAISE EXCEPTION 'stopped' USING ERRCODE = '{state}'; END $$;
             CREATE OR REPLACE TRIGGER stop BEFORE UPDATE OF employer_assessment_month
                 ON payroll_draft_lines FOR EACH ROW EXECUTE FUNCTION stop();"
        )))
        .execute(&pool)
        .await
        .unwrap();
        let (answered, answer) = shop.upload(0).await;
        assert_eq!(answered, status, "{state}: {answer}");
        assert_eq!(answer["error"]["code"], code, "{state}: {answer}");
        assert_eq!(shop.kept(0).await, before, "{state}");
    }
    sqlx::raw_sql("DROP TRIGGER stop ON payroll_draft_lines")
        .execute(&pool)
        .await
        .unwrap();
    // The one that had to try again learns what the other has stored since.
    let (status, answer) = shop.upload(0).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    let (status, answer) = shop.upload(1).await;
    assert_eq!(status, StatusCode::CONFLICT, "{answer}");
    assert_eq!(answer["error"]["code"], "payroll_assessment_claimed");
}
