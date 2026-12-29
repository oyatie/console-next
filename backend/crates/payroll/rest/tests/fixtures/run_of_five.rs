// SPDX-License-Identifier: LicenseRef-Proprietary
use crate::harness::Harness;
use console_kernel_core::UserId;
use uuid::Uuid;

pub(crate) struct Places {
    pub entity: Uuid,
    pub other_entity: Uuid,
    pub sites: [Uuid; 2],
    pub units: [Uuid; 2],
}

/// One run of five people. Each net pay is a different power of ten, so a total names its lines:
///   Alpha One    site 0, unit 0  1       account on file
///   Beta One     site 0, unit 0  blocked, with a stored figure that no longer counts
///   Beta Two     site 0, unit 1  10      no account on file
///   Alpha Two    site 1, unit 1  100     account on file, held by an open exception
///   Gamma One    another entity  1000    account on file; only a whole-run reader sees it
pub(crate) async fn run_of_five(h: &Harness, actor: UserId) -> (Uuid, Places) {
    let (run, first) = h.run_with_line("CALCULATED", actor).await;
    let org = *h.org.as_uuid();
    let entity: Uuid = sqlx::query_scalar(
        "SELECT g.legal_entity_id FROM payroll_draft_runs r JOIN pay_groups g ON g.id=r.pay_group_id WHERE r.id=$1",
    ).bind(run).fetch_one(&h.pool).await.unwrap();
    let places = Places {
        entity,
        other_entity: Uuid::new_v4(),
        sites: [Uuid::new_v4(), Uuid::new_v4()],
        units: [Uuid::new_v4(), Uuid::new_v4()],
    };
    // rls-arming: ok owner builds historical fixture rows only. HTTP reads use console_rt.
    let mut tx = h.pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    for site in places.sites {
        sqlx::query("INSERT INTO workplaces (org_id,id,legal_entity_id,needs_confirmation,created_change_mode)
             VALUES ($1,$2,$3,true,'MIGRATION')")
            .bind(org).bind(site).bind(entity).execute(tx.as_mut()).await.unwrap();
    }
    for unit in places.units {
        sqlx::query("INSERT INTO org_units (org_id,id) VALUES ($1,$2)")
            .bind(org)
            .bind(unit)
            .execute(tx.as_mut())
            .await
            .unwrap();
        sqlx::query("INSERT INTO org_unit_revisions (org_id,org_unit_id,version,command_id,actor_id,payload_digest,attributes,receipt)
            VALUES ($1,$2,1,gen_random_uuid(),$3,decode(repeat('ab',32),'hex'),
            '{\"kind\":\"department\",\"name\":\"Team\",\"status\":\"active\"}','{}')")
            .bind(org).bind(unit).bind(actor.as_uuid()).execute(tx.as_mut()).await.unwrap();
        sqlx::query("INSERT INTO org_unit_placements
            (org_id,org_unit_id,legal_entity_id,workplace_id,represents_workplace,valid_from,change_mode,command_id)
            VALUES ($1,$2,$3,$4,false,'2020-01-01','MIGRATION',gen_random_uuid())")
            .bind(org).bind(unit).bind(entity).bind(places.sites[0]).execute(tx.as_mut()).await.unwrap();
    }
    sqlx::query("DELETE FROM payroll_draft_lines WHERE run_id=$1")
        .bind(run)
        .execute(tx.as_mut())
        .await
        .unwrap();
    let [near, far] = places.sites;
    let [team, sibling] = places.units;
    let mut on_file = Vec::new();
    for (name, home, site, unit, status, net) in [
        ("Alpha One", entity, near, team, "READY_FOR_REVIEW", 1_i64),
        ("Beta One", entity, near, team, "BLOCKED_LEGAL_GATE", 5),
        ("Beta Two", entity, near, sibling, "READY_FOR_REVIEW", 10),
        ("Alpha Two", entity, far, sibling, "READY_FOR_REVIEW", 100),
        (
            "Gamma One",
            places.other_entity,
            Uuid::new_v4(),
            Uuid::new_v4(),
            "READY_FOR_REVIEW",
            1000,
        ),
    ] {
        let employee: Uuid = if name == "Alpha One" {
            first
        } else {
            sqlx::query_scalar(
                "INSERT INTO employees (birth_date, org_id,company,name,employee_number,employment_status,
                 source_filename,source_sheet,source_row,source_key)
                 VALUES ('1990-01-01', $1,'Synthetic Co.',$2,$2,'ACTIVE','seed.xlsx','S1',1,$2) RETURNING id",
            )
            .bind(org)
            .bind(name)
            .fetch_one(tx.as_mut())
            .await
            .unwrap()
        };
        sqlx::query("UPDATE employees SET org_unit_id=$2 WHERE id=$1")
            .bind(employee)
            .bind(unit)
            .execute(tx.as_mut())
            .await
            .unwrap();
        sqlx::query("INSERT INTO employee_lifecycle_events
              (org_id,employee_id,event_type,to_status,to_org_unit_id,effective_date,comment,created_by)
              VALUES ($1,$2,'ONBOARD','ACTIVE',$3,'2020-01-02','hire',$4)")
            .bind(org).bind(employee).bind(unit).bind(actor.as_uuid())
            .execute(tx.as_mut()).await.unwrap();
        sqlx::query(
            "INSERT INTO employment_assignments
              (org_id,employee_id,legal_entity_id,workplace_id,valid_from,cause,actor_id,command_id)
              VALUES ($1,$2,$3,$4,'2020-01-02','HIRE',$5,gen_random_uuid())",
        )
        .bind(org)
        .bind(employee)
        .bind(home)
        .bind(site)
        .bind(actor.as_uuid())
        .execute(tx.as_mut())
        .await
        .unwrap();
        let line: Uuid = sqlx::query_scalar("INSERT INTO payroll_draft_lines
              (org_id,run_id,employee_id,employee_source_key,employee_display_name,employee_company,
               gross_pay_source_present,net_pay_source_present,bank_account_registered,nts_tax_row_status,
               calculation_status,legal_entity_id,workplace_id,org_unit_id)
              VALUES ($1,$2,$3,$4,$4,'Synthetic Co.',true,true,true,'VERIFIED_SOURCE_ROW',$5,$6,$7,$8) RETURNING id")
            .bind(org).bind(run).bind(employee).bind(name).bind(status).bind(home).bind(site).bind(unit)
            .fetch_one(tx.as_mut()).await.unwrap();
        sqlx::query("INSERT INTO payroll_line_calculations
              (org_id,run_id,line_id,version,gross_won,deductions,total_deductions_won,net_won,tax_table_version)
              VALUES ($1,$2,$3,1,$4*3,'[]',$4*2,$4,'NTS-2026')")
            .bind(org).bind(run).bind(line).bind(net).execute(tx.as_mut()).await.unwrap();
        if name == "Alpha Two" {
            sqlx::query(
                "INSERT INTO payroll_run_exceptions
                  (org_id,run_id,line_id,employee_id,employee_display_name,kind,severity,summary_ko)
                  VALUES ($1,$2,$3,$4,$5,'OVERTIME_ALLOWANCE','warn','Check overtime premium')",
            )
            .bind(org)
            .bind(run)
            .bind(line)
            .bind(employee)
            .bind(name)
            .execute(tx.as_mut())
            .await
            .unwrap();
        }
        if name != "Beta Two" {
            on_file.push(employee);
        }
    }
    tx.commit().await.unwrap();
    for employee in on_file {
        h.account_on_file(employee, actor, true).await;
    }
    (run, places)
}
