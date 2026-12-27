// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

const MOVED: &str = "2099-03-16";

/// Someone without a department, so the move is between workplaces alone.
async fn placed(admin: &Ctx, number: &str, sites: [&(String, String); 2], entity: &str) -> String {
    let [(from, branch), (to, _)] = sites;
    let mut body = employee_body(number, branch, "");
    body["hire_date"] = json!("2026-01-02");
    body.as_object_mut().unwrap().remove("org_unit_id");
    let (status, hired) = admin.call("POST", "/api/v1/employees", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{hired}");
    let id = hired["employee"]["id"].as_str().unwrap().to_owned();
    for (workplace, since) in [(from, "2026-01-02"), (to, MOVED)] {
        let bind = json!({ "employee_id": id, "legal_entity_id": entity, "workplace_id": workplace, "valid_from": since });
        let (status, bound) = admin
            .call("POST", "/api/v1/employment-assignments", Some(bind))
            .await;
        assert_eq!(status, StatusCode::CREATED, "{bound}");
    }
    id
}

/// A decision goes by the workplace of its own day, so both reads name that day's state: the
/// strictest of the month would hold back decisions the server takes.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_move_in_mid_month_follows_the_close_of_each_days_workplace(pool: PgPool) {
    let (admin, people) = world(&pool).await;
    sqlx::query("UPDATE users SET employee_id=$1 WHERE id=$2")
        .bind(Uuid::parse_str(&people[0]).unwrap())
        .bind(admin.user.as_uuid())
        .execute(&pool)
        .await
        .unwrap();
    let entity: String =
        sqlx::query_scalar("SELECT legal_entity_id::text FROM workplaces WHERE org_id=$1")
            .bind(admin.org)
            .fetch_one(&pool)
            .await
            .unwrap();
    places::other_workplace(&pool, &admin, &entity).await;
    let sites: Vec<(String, String)> =
        sqlx::query_as("SELECT id::text, default_branch_id::text FROM workplaces WHERE org_id=$1")
            .bind(admin.org)
            .fetch_all(&pool)
            .await
            .unwrap();
    let [closed, open] = sites.as_slice() else {
        panic!("two workplaces: {sites:?}")
    };
    let leaves = placed(&admin, "LEAVES-CLOSED", [closed, open], &entity).await;
    let joins = placed(&admin, "JOINS-CLOSED", [open, closed], &entity).await;
    sqlx::query("INSERT INTO attendance_month_closes(org_id,month,checks,attested_by,branch_id) VALUES($1,'2099-03-01',$3,$2,$4::uuid)")
        .bind(admin.org).bind(admin.user.as_uuid()).bind(json!({"open_exceptions":0,"pending_leave":0,"already_closed":false})).bind(&closed.1).execute(&pool).await.unwrap();

    for (person, date, state) in [
        (&leaves, "2099-03-10", "CLOSED"),
        (&leaves, "2099-03-20", "OPEN"),
        (&joins, "2099-03-10", "OPEN"),
        (&joins, "2099-03-20", "CLOSED"),
    ] {
        let decisions = format!("/api/v1/attendance/people/{person}/overtime-decisions");
        let (status, register) = admin
            .call("GET", &format!("{decisions}?work_date={date}"), None)
            .await;
        assert_eq!(status, StatusCode::OK, "{register}");
        assert_eq!(
            register["month_state"]["state"], state,
            "{date}: {register}"
        );

        let month = format!("/api/v1/attendance/people/{person}/month?month=2099-03");
        let (status, month) = admin.call("GET", &month, None).await;
        assert_eq!(status, StatusCode::OK, "{month}");
        assert_eq!(month["month_state"]["state"], "CLOSED");
        let days = month["days"].as_array().unwrap();
        assert_eq!(days.len(), 31);
        let day = days.iter().find(|d| d["date"] == date).unwrap();
        assert_eq!(day["month_state"]["state"], state, "{date}: {day}");

        let grid = "/api/v1/attendance/month?month=2099-03&limit=100";
        let (status, grid) = admin.call("GET", grid, None).await;
        assert_eq!(status, StatusCode::OK, "{grid}");
        let rows = grid["rows"].as_array().unwrap();
        let row = rows.iter().find(|r| r["employee_id"] == **person).unwrap();
        assert_eq!(row["month_state"]["state"], "CLOSED");
        let cells = row["cells"].as_array().unwrap();
        let cell = cells.iter().find(|c| c["date"] == date).unwrap();
        // A cell names its state only where it is not the row's.
        let own = (state == "OPEN").then(|| json!({ "state": "OPEN" }));
        assert_eq!(cell.get("month_state"), own.as_ref(), "{date}: {cell}");

        let ask = json!({ "action": "PRIOR_APPROVED", "work_date": date, "from_minutes": 1080, "to_minutes": 1200, "reason": "Stock count" });
        let (status, decided) = admin.call("POST", &decisions, Some(ask)).await;
        if state == "OPEN" {
            assert_eq!(status, StatusCode::CREATED, "{date}: {decided}");
        } else {
            assert_eq!(status, StatusCode::CONFLICT, "{date}: {decided}");
            assert_eq!(decided["error"]["code"], "month_closed");
        }
    }
}
