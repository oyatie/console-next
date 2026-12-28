// SPDX-License-Identifier: LicenseRef-Proprietary
//! The stored rows the doors act on.
use serde_json::json;
use uuid::Uuid;

use crate::support::add_user;
use crate::world::World;

/// Written as the owner.
pub struct Rows {
    pub group: Uuid,
    pub marked: Uuid,
    pub run: Uuid,
    pub change: Uuid,
    pub step: Uuid,
    pub finding: Uuid,
    pub leave: Uuid,
    pub exit: String,
    /// The account of the person at the department.
    pub login: Uuid,
    /// A role that reads who holds which right.
    pub role: String,
}

pub async fn rows(w: &World) -> Rows {
    let mut tx = w.pool.begin().await.unwrap();
    // rls-arming: ok owner writes synthetic rows no door here is about.
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(&mut *tx)
        .await
        .unwrap();
    let group = "INSERT INTO pay_groups (org_id,id,legal_entity_id,name,pay_date_rule,base_period,\
        variable_period,proration,channel,sensitive,pay_basis_allowed) VALUES ($1,gen_random_uuid(),\
        $2::uuid,$3,'{\"day\":\"LAST_DAY\",\"month_offset\":0,\"non_business_day\":\"PREVIOUS\"}',\
        '{\"start_day\":\"FIRST\",\"month_offset\":0}','{\"start_day\":16,\"month_offset\":-1}',\
        'CALENDAR_DAYS','ATTESTATION_ONLY',$4,ARRAY['MONTHLY']) RETURNING id";
    let mut groups = Vec::new();
    for (name, marked) in [("Monthly", false), ("Board", true)] {
        let id: Uuid = sqlx::query_scalar(group)
            .bind(w.org)
            .bind(&w.le_a)
            .bind(name)
            .bind(marked)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        groups.push(id);
    }
    let run: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_draft_runs (org_id,pay_group_id,kind,attribution_month,pay_date,\
         period_start,period_end,variable_period_start,variable_period_end,source_label,status) \
         VALUES ($1,$2,'REGULAR','2026-10-01','2026-10-30','2026-10-01','2026-10-31','2026-10-01',\
         '2026-10-31','October','ATTENDANCE_CLOSED') RETURNING id",
    )
    .bind(w.org)
    .bind(groups[0])
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let leave = sqlx::query_scalar(
        "INSERT INTO leave_requests(org_id,branch_id,requester_user_id,subject_employee_id,leave_type,\
         days,start_date,end_date,status) VALUES($1,$2::uuid,$3,$4::uuid,'annual',1,'2026-10-01',\
         '2026-10-01','pending') RETURNING id",
    )
    .bind(w.org)
    .bind(&w.branch_a)
    .bind(w.ops.user.as_uuid())
    .bind(&w.a1)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let login = *add_user(&w.pool, w.org, &[]).await.as_uuid();
    sqlx::query("UPDATE users SET employee_id = $2::uuid WHERE id = $1")
        .bind(login)
        .bind(&w.a1)
        .execute(&w.pool)
        .await
        .unwrap();
    let reads = json!([{ "domain": "access", "levels": ["view"] }]);
    let role = w.role("Access reader", reads).await;
    let exit = w
        .ok(
            "POST",
            "/api/v1/hr/exit-cases",
            json!({ "employee_id": w.a1, "effective_exit_date": "2027-03-31", "site_manager_note": "Leaving" }),
        )
        .await;
    Rows {
        group: groups[0],
        marked: groups[1],
        run,
        change: Uuid::new_v4(),
        step: Uuid::new_v4(),
        finding: Uuid::new_v4(),
        leave,
        exit: exit["id"]
            .as_str()
            .unwrap_or_else(|| panic!("{exit}"))
            .to_owned(),
        login,
        role: role["id"].as_str().unwrap().to_owned(),
    }
}
