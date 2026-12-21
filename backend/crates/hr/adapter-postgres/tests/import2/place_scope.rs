// SPDX-License-Identifier: LicenseRef-Proprietary
//! A roster with a column each for the legal entity, the workplace and the department,
//! where two legal entities share names: entity A has the workplaces Head Office and
//! Plant, entity B its own Head Office and a department named Plant. A department name
//! never names a workplace, every name is read within the row's own legal entity, and a
//! department to create is listed under each row's own workplace. Synthetic data only.

use console_hr_adapter_postgres::import::types::EmployeeImportDryRunSummary;
use console_hr_domain::import::detect::WorkbookMappingRequest;
use console_hr_domain::import::plan::Decisions;
use sqlx::PgPool;
use uuid::Uuid;

use crate::entity_fixture;
use crate::file_place::{ENTITY, actor, department, entity};
use crate::harness::{Importer, importer, table};

const HEAD: &str = "Head Office";
const PLANT: &str = "Plant";
const NEW_TEAM: &str = "New Team";

struct Org {
    a_head: Uuid,
    a_plant: Uuid,
    /// The org unit that is entity A's Plant workplace itself.
    a_plant_site: Uuid,
    b_head: Uuid,
    a_sales: Uuid,
    b_sales: Uuid,
    b_plant_team: Uuid,
}

async fn org(i: &Importer) -> Org {
    let (a_head, store) = entity(i, (ENTITY, "000211-0006241", "000-81-00009"), HEAD).await;
    let (entity_a, registration): (Uuid, Uuid) =
        sqlx::query_as("SELECT legal_entity_id, registration_id FROM workplaces WHERE id = $1")
            .bind(a_head)
            .fetch_one(&i.owner)
            .await
            .unwrap();
    let mut plant = entity_fixture::workplace_from(registration, PLANT);
    plant.is_head_office = Some(false);
    let a_plant = store
        .create_workplace(
            &entity_fixture::cmd(&actor(i)),
            entity_a,
            plant,
            entity_fixture::port(),
        )
        .await
        .unwrap()
        .record
        .id;
    let a_plant_site: Uuid = sqlx::query_scalar(
        "SELECT org_unit_id FROM org_unit_placements \
         WHERE workplace_id = $1 AND represents_workplace AND valid_to IS NULL",
    )
    .bind(a_plant)
    .fetch_one(&i.owner)
    .await
    .unwrap();
    let a_sales = department(i, &store, "Sales", a_head).await;
    department(i, &store, "Production", a_plant).await;
    let b_name = format!("{ENTITY} 2");
    let (b_head, store) = entity(i, (&b_name, "000211-0006259", "000-81-00071"), HEAD).await;
    let b_sales = department(i, &store, "Sales", b_head).await;
    let b_plant_team = department(i, &store, PLANT, b_head).await;
    Org {
        a_head,
        a_plant,
        a_plant_site,
        b_head,
        a_sales,
        b_sales,
        b_plant_team,
    }
}

/// Plans the run with each legal entity confirmed by its one candidate.
async fn confirmed(i: &Importer, run: Uuid) -> EmployeeImportDryRunSummary {
    let asked = i.dry_run(run, Decisions::default()).await;
    let mut decisions = Decisions::default();
    for item in asked
        .review
        .items
        .iter()
        .filter(|i| i.reason == "company_unconfirmed")
    {
        let key = item.resolution.as_ref().unwrap().key.clone();
        decisions
            .company_map
            .insert(key, Some(item.candidates[0].id));
    }
    assert_eq!(decisions.company_map.len(), 2, "{:?}", asked.review.items);
    i.dry_run(run, decisions).await
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn every_row_lands_in_its_own_entitys_workplace_and_department(pool: PgPool) {
    let i = importer(pool).await;
    let o = org(&i).await;
    // After go-live: during setup the departments a workplace lacks are created, not offered.
    i.operating().await;
    let b = format!("{ENTITY} 2");
    let people: [(&str, &str, &str); 9] = [
        (ENTITY, HEAD, "Sales"),
        (&b, HEAD, "Sales"),
        (ENTITY, "", "Sales"),
        // A department that shares entity A's workplace name is entity B's department.
        (&b, "", PLANT),
        (ENTITY, PLANT, ""),
        // Entity A has no department of that name, only a workplace: never that workplace.
        (ENTITY, HEAD, PLANT),
        (ENTITY, HEAD, NEW_TEAM),
        (ENTITY, PLANT, NEW_TEAM),
        (&b, HEAD, NEW_TEAM),
    ];
    let names: Vec<String> = (1..=people.len())
        .map(|n| format!("Synthetic Person {n}"))
        .collect();
    let mut rows: Vec<Vec<&str>> = vec![vec![
        "Employee Name",
        "Hire Date",
        "Company name",
        "Workplace",
        "Department",
    ]];
    for ((company, workplace, unit), name) in people.iter().zip(&names) {
        rows.push(vec![name, "2024-03-04", company, workplace, unit]);
    }
    let sheet: Vec<&[&str]> = rows.iter().map(Vec::as_slice).collect();
    let run = i
        .preview(
            "columns.xlsx",
            &[table("Roster", 0, &sheet)],
            &WorkbookMappingRequest::default(),
        )
        .await
        .unwrap()
        .run_id;
    let plan = confirmed(&i, run).await;
    assert_eq!(plan.review.blocking, 0, "{:?}", plan.review.items);
    let at: Vec<_> = plan
        .rows
        .iter()
        .map(|row| {
            let person = row.new_person.as_ref().unwrap();
            (person.org_unit_id, person.workplace_id)
        })
        .collect();
    assert_eq!(
        at,
        [
            (Some(o.a_sales), Some(o.a_head)),
            (Some(o.b_sales), Some(o.b_head)),
            (Some(o.a_sales), Some(o.a_head)),
            (Some(o.b_plant_team), Some(o.b_head)),
            (None, Some(o.a_plant)),
            (None, Some(o.a_head)),
            (None, Some(o.a_head)),
            (None, Some(o.a_plant)),
            (None, Some(o.b_head)),
        ]
    );
    // The workplace's own unit is never offered for a department name.
    assert!(
        plan.review
            .items
            .iter()
            .flat_map(|item| &item.candidates)
            .all(|c| c.id != o.a_plant_site),
        "{:?}",
        plan.review.items
    );
    let unknown = &plan.rows[5];
    assert_eq!(unknown.unit_name.as_deref(), Some(PLANT));
    assert_eq!(
        unknown.new_person.as_ref().unwrap().unplaced_reason,
        Some("unit_unknown")
    );
    // One department to create under each row's own workplace, never another entity's.
    let mut to_create: Vec<_> = plan
        .review
        .items
        .iter()
        .filter(|item| item.reason == "unit_to_create")
        .map(|item| (item.value.as_deref(), item.workplace_id, item.rows))
        .collect();
    to_create.sort_unstable();
    let mut expected = vec![
        (Some(PLANT), Some(o.a_head), 1),
        (Some(NEW_TEAM), Some(o.a_head), 1),
        (Some(NEW_TEAM), Some(o.a_plant), 1),
        (Some(NEW_TEAM), Some(o.b_head), 1),
    ];
    expected.sort_unstable();
    assert_eq!(to_create, expected);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn mixed_import_receipt_counts_only_owned_current_inserts(pool: PgPool) {
    use console_kernel_core::BranchScope;
    use console_platform_authz::access::model::{NodeKind, ScopeGrant};
    use console_platform_authz::{EffectiveFeatureGrant, Feature, PermissionLevel, Role};
    let i = importer(pool).await;
    let o = org(&i).await;
    i.operating().await;
    let b = format!("{ENTITY} 2");
    let rows: &[&[&str]] = &[
        &[
            "Employee Name",
            "Hire Date",
            "Company name",
            "Workplace",
            "Department",
        ],
        &["Synthetic First", "2024-03-04", ENTITY, HEAD, "Sales"],
        &["Synthetic Second", "2024-03-04", &b, HEAD, "Sales"],
    ];
    let run = i
        .preview(
            "other-site.xlsx",
            &[table("Roster", 0, rows)],
            &WorkbookMappingRequest::default(),
        )
        .await
        .unwrap()
        .run_id;
    let plan = confirmed(&i, run).await;
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    let feature = Feature::EmployeeDirectoryManage;
    let reader = |kind, id| {
        let mut member = i.f.principal.clone();
        member.roles = [Role::Member].into();
        member.branch_scope = BranchScope::Branches(Default::default());
        member
            .with_effective_feature_grants(vec![EffectiveFeatureGrant::new(
                feature,
                PermissionLevel::Allow,
                BranchScope::Branches(Default::default()),
            )])
            .with_scope_grants(vec![ScopeGrant { feature, kind, id }])
    };
    let full = i.f.hr.import_run(i.f.principal.clone(), run).await.unwrap();
    assert!(!full.scope_limited);
    assert_eq!(full.apply_summary.unwrap()["inserted"], 2);
    for (kind, id) in [
        (NodeKind::Workplace, o.a_head),
        (NodeKind::Department, o.a_sales),
    ] {
        let principal = reader(kind, id);
        let page =
            i.f.hr
                .import_runs(principal.clone(), Default::default())
                .await
                .unwrap();
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, run);
        let receipt = i.f.hr.import_run(principal, run).await.unwrap();
        assert!(receipt.scope_limited && receipt.allowed.is_empty());
        assert!(receipt.source_filename.is_empty() && receipt.applied_by.is_none());
        assert_eq!(receipt.apply_summary.unwrap()["inserted"], 1);
        assert_eq!(
            receipt.rollback.refusal_code,
            Some("scope_tenant_wide_only")
        );
    }
    let other = reader(NodeKind::Workplace, o.a_plant);
    assert!(
        i.f.hr
            .import_runs(other.clone(), Default::default())
            .await
            .unwrap()
            .items
            .is_empty()
    );
    assert_eq!(
        i.f.hr
            .import_run(other.clone(), run)
            .await
            .unwrap_err()
            .code,
        "import_run_not_found"
    );
    let moved = sqlx::query(
        "WITH prior AS (
           UPDATE employment_assignments SET valid_to=entity_today()
           WHERE workplace_id=$1 AND org_id=$3 AND valid_to IS NULL AND superseded_at IS NULL
           RETURNING org_id, employee_id, legal_entity_id, valid_to, actor_id
         )
         INSERT INTO employment_assignments
         (org_id,employee_id,legal_entity_id,workplace_id,valid_from,cause,actor_id,command_id)
         SELECT org_id,employee_id,legal_entity_id,$2,valid_to,'TRANSFER',actor_id,gen_random_uuid() FROM prior",
    )
    .bind(o.a_head)
    .bind(o.a_plant)
    .bind(i.org())
    .execute(&i.owner)
    .await
    .unwrap();
    assert_eq!(moved.rows_affected(), 1);
    for site in [o.a_head, o.a_plant] {
        assert_eq!(
            i.f.hr
                .import_run(reader(NodeKind::Workplace, site), run)
                .await
                .unwrap_err()
                .code,
            "import_run_not_found"
        );
    }
}
