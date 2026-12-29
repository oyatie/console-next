// SPDX-License-Identifier: LicenseRef-Proprietary
//! One company with two sites and three departments, a November run, and people whose moves,
//! leave and exits are all recorded through the HR service.
use console_hr_adapter_postgres::HrService;
use console_kernel_core::{BranchScope, UserId};
use console_payroll_adapter_postgres::roster::materialise_roster_in_tx;
use console_platform_authz::{Principal, Role};
use serde_json::{Value, json};
use sqlx::PgPool;
use time::{Date, macros::date};
use uuid::Uuid;

use super::harness::{Harness, call};
use super::pay_view;

#[path = "../../../../hr/adapter-postgres/tests/support/lifecycle_grant.rs"]
mod lifecycle_grant;

pub const HIRED: Date = date!(2020 - 01 - 02);

pub struct World {
    pub h: Harness,
    hr: HrService,
    principal: Principal,
    pub entity: Uuid,
    pub run: Uuid,
    /// Two departments at the first site, one at the second.
    pub units: [Uuid; 3],
    pub sites: [Uuid; 2],
}

pub async fn world(pool: PgPool) -> World {
    let h = Harness::new(pool, "department-moves").await;
    let org = *h.org.as_uuid();
    let admin = console_platform_test_support::seed_org_and_super_admin(&h.pool, org, "hr").await;
    lifecycle_grant::grant(&h.pool, org, *admin.as_uuid()).await;
    let (run, _) = h.run_with_line("STAGED", admin).await;
    let entity: Uuid = sqlx::query_scalar(
        "SELECT g.legal_entity_id FROM payroll_draft_runs r JOIN pay_groups g ON g.id=r.pay_group_id WHERE r.id=$1",
    )
    .bind(run)
    .fetch_one(&h.pool)
    .await
    .unwrap();
    let (sites, units) = (
        [Uuid::new_v4(), Uuid::new_v4()],
        [(); 3].map(|()| Uuid::new_v4()),
    );
    let mut sql = String::new();
    for site in sites {
        sql.push_str(&format!(
            "INSERT INTO workplaces (org_id,id,legal_entity_id,needs_confirmation,created_change_mode) \
             VALUES ('{org}','{site}','{entity}',true,'MIGRATION');"
        ));
    }
    for (n, unit) in units.iter().enumerate() {
        sql.push_str(&format!(
            "INSERT INTO org_units (org_id,id) VALUES ('{org}','{unit}'); \
             INSERT INTO org_unit_revisions (org_id,org_unit_id,version,command_id,actor_id,payload_digest,attributes,receipt) \
             VALUES ('{org}','{unit}',1,gen_random_uuid(),'{admin}',decode(repeat('ab',32),'hex'), \
             '{{\"kind\":\"department\",\"name\":\"Team {n}\",\"status\":\"active\"}}','{{}}'); \
             INSERT INTO org_unit_placements (org_id,org_unit_id,legal_entity_id,workplace_id,represents_workplace, \
             valid_from,change_mode,command_id) VALUES ('{org}','{unit}','{entity}','{}',false,'2020-01-01','MIGRATION', \
             gen_random_uuid());",
            sites[n / 2],
            admin = admin.as_uuid(),
        ));
    }
    let hr = HrService::new(console_platform_test_support::runtime_role_pool(&h.pool).await);
    let principal = Principal::new(
        admin,
        h.org,
        std::collections::BTreeSet::from([Role::SuperAdmin]),
        BranchScope::All,
    );
    let w = World {
        h,
        hr,
        principal,
        entity,
        run,
        units,
        sites,
    };
    w.seed(sql).await;
    w
}

impl World {
    /// Fixture rows from before the console, written as the owner.
    // rls-arming: ok owner writes fixture rows only. The HR service and HTTP reads use console_rt.
    pub async fn seed(&self, sql: String) {
        let mut tx = self.h.pool.begin().await.unwrap();
        sqlx::query("SET LOCAL session_replication_role = replica")
            .execute(tx.as_mut())
            .await
            .unwrap();
        sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
            .execute(tx.as_mut())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    /// A department at the same site as `unit`.
    pub async fn beside(&self, unit: Uuid) -> Uuid {
        let id = Uuid::new_v4();
        self.seed(format!(
            "INSERT INTO org_units (org_id,id) SELECT org_id,'{id}' FROM org_units WHERE id='{unit}'; \
             INSERT INTO org_unit_revisions (org_id,org_unit_id,version,command_id,actor_id,payload_digest,attributes,receipt) \
             SELECT org_id,'{id}',version,gen_random_uuid(),actor_id,payload_digest,attributes,receipt FROM org_unit_revisions \
             WHERE org_unit_id='{unit}'; \
             INSERT INTO org_unit_placements (org_id,org_unit_id,legal_entity_id,workplace_id,represents_workplace, \
             valid_from,change_mode,command_id) SELECT org_id,'{id}',legal_entity_id,workplace_id,false,valid_from, \
             change_mode,gen_random_uuid() FROM org_unit_placements WHERE org_unit_id='{unit}'"
        ))
        .await;
        id
    }

    /// Someone hired into the first department at the first site.
    pub async fn hire(&self, name: &str) -> Uuid {
        let (id, org, entity) = (Uuid::new_v4(), self.h.org.as_uuid(), self.entity);
        let (unit, site, by) = (self.units[0], self.sites[0], self.principal.user_id);
        self.seed(format!(
            "INSERT INTO employees (id,org_id,company,name,position,org_unit,org_unit_id,employment_status,hire_date,hire_on, \
             source_filename,source_sheet,source_row,source_key) VALUES ('{id}','{org}','Synthetic Co.','{name}','Staff', \
             'Team 0','{unit}','ACTIVE','{HIRED}','{HIRED}','seed.xlsx','S1',1,'{id}'); \
             INSERT INTO employment_assignments (org_id,employee_id,legal_entity_id,workplace_id,valid_from,cause,actor_id,command_id) \
             VALUES ('{org}','{id}','{entity}','{site}','{HIRED}','HIRE','{by}',gen_random_uuid()); \
             INSERT INTO employee_lifecycle_events (org_id,employee_id,event_type,to_status,to_org_unit,to_org_unit_id, \
             effective_date,comment,created_by) VALUES ('{org}','{id}','ONBOARD','ACTIVE','Team 0','{unit}','{HIRED}','hire','{by}')",
            by = by.as_uuid(),
        ))
        .await;
        id
    }

    pub async fn record(&self, who: Uuid, kind: &str, on: &str, extra: Value) -> Uuid {
        let mut body = json!({"event_type": kind, "effective_date": on, "comment": "synthetic"});
        body.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let event = self
            .hr
            .record_lifecycle_event(
                self.principal.clone(),
                who,
                Uuid::new_v4().to_string(),
                serde_json::from_value(body).unwrap(),
            )
            .await
            .unwrap_or_else(|e| panic!("{kind} on {on}: {} {}", e.code, e.message));
        id(&event)
    }

    pub async fn rescind(&self, who: Uuid, event: Uuid) {
        let request = json!({"reason_code": "INPUT_ERROR", "confirm_cascades": true});
        self.hr
            .rescind_lifecycle_event(
                self.principal.clone(),
                who,
                event,
                serde_json::from_value(request).unwrap(),
            )
            .await
            .unwrap();
    }

    /// Reports and confirms an exit, answering its case.
    pub async fn exit(&self, who: Uuid, on: &str) -> Uuid {
        let report = json!({"employee_id": who, "effective_exit_date": on, "site_manager_note": "synthetic",
                            "exit_reason_code": "PERSONAL"});
        let (_, case) = self
            .hr
            .report_exit_case(
                self.principal.clone(),
                Uuid::new_v4().to_string(),
                serde_json::from_value(report).unwrap(),
            )
            .await
            .unwrap();
        let signoffs = json!({"privacy_notice_ack": true, "korean_labor_law_ack": true,
                              "payroll_cutoff_ack": true, "retirement_settlement_ack": true});
        self.hr
            .confirm_exit_case(
                self.principal.clone(),
                None,
                id(&case),
                serde_json::from_value(json!({"signoffs": signoffs})).unwrap(),
            )
            .await
            .unwrap();
        id(&case)
    }

    pub async fn reverse_exit(&self, case: Uuid) {
        let reason = serde_json::from_value(json!({"reason": "still at work"})).unwrap();
        self.hr
            .close_exit_case(self.principal.clone(), case, reason, "REJECTED")
            .await
            .unwrap();
    }

    /// The November roster as payroll writes it, each line paid 2.7 million won net.
    pub async fn pay_november(&self) {
        let org = *self.h.org.as_uuid();
        let mut tx = self.h.pool.begin().await.unwrap();
        sqlx::query("SELECT set_config('app.current_org', $1, true)")
            .bind(org.to_string())
            .execute(tx.as_mut())
            .await
            .unwrap();
        let (start, end) = (date!(2026 - 11 - 01), date!(2026 - 11 - 30));
        materialise_roster_in_tx(&mut tx, org, self.run, start, end)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        self.seed(format!(
            "INSERT INTO payroll_line_calculations (org_id,run_id,line_id,version,gross_won,deductions,total_deductions_won, \
             net_won,tax_table_version) SELECT org_id,run_id,id,1,3000000,'[]',300000,2700000,'NTS-2026' \
             FROM payroll_draft_lines WHERE run_id='{run}'; \
             UPDATE payroll_draft_lines SET calculation_status='READY_FOR_REVIEW' \
             WHERE run_id='{run}' AND calculation_status<>'VOID'; \
             UPDATE payroll_draft_runs SET status='CALCULATED' WHERE id='{run}'",
            run = self.run,
        ))
        .await;
    }

    /// A payroll reader of one department and nothing else.
    pub async fn reader(&self, unit: Uuid) -> UserId {
        let user = self.h.user("department-reader").await;
        self.may_read(user, unit).await;
        user
    }

    pub async fn may_read(&self, user: UserId, unit: Uuid) {
        let grant = pay_view::grant_view(&self.h.pool, self.h.org, user, None).await;
        self.seed(format!(
            "UPDATE access_grants SET scope_kind='DEPARTMENT', org_unit_id='{unit}' WHERE id='{grant}'"
        ))
        .await;
    }

    /// The run as `user` reads it, or `None` when they may not see it.
    pub async fn register(&self, user: UserId) -> Option<Value> {
        let app = self.h.app(&[]).await;
        let token = self.h.token(user).await;
        let base = "/api/v1/payroll/runs";
        let (_, page) = call(&app, &token, "GET", base, None).await;
        let (status, detail) =
            call(&app, &token, "GET", &format!("{base}/{}", self.run), None).await;
        let listed = page["total"] == 1;
        assert_eq!(
            listed,
            status.is_success(),
            "the list and the run disagree: {page} {detail}"
        );
        listed.then_some(detail)
    }
}

pub fn id(value: &Value) -> Uuid {
    value["id"].as_str().unwrap().parse().unwrap()
}

/// The names on a register, sorted.
pub fn names(register: &Value) -> Vec<&str> {
    let mut names: Vec<&str> = register["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|line| line["employee_display_name"].as_str().unwrap())
        .collect();
    names.sort_unstable();
    names
}
