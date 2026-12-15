// SPDX-License-Identifier: LicenseRef-Proprietary
//! While the tenant sets up, a roster builds the organisation it names. On an empty console
//! a file with two legal entities, each with a head office and a sales team of the same
//! names, gives two drafted legal entities, two workplaces and two distinct teams, places
//! everyone, asks nothing and applies without a skip. The same file again creates nothing;
//! the rollback removes what the apply created; after go-live nothing is created unasked.
//! People and companies are synthetic.

use console_hr_adapter_postgres::corrections::SecondPersonContext;
use console_hr_adapter_postgres::import::rollback::RollbackRequest;
use console_hr_adapter_postgres::import::types::EmployeeImportDryRunSummary;
use console_hr_domain::import::detect::WorkbookMappingRequest;
use console_hr_domain::import::plan::Decisions;
use sqlx::PgPool;
use uuid::Uuid;

use crate::harness::synthetic_identity::synthetic_rrn;
use crate::harness::{Importer, importer, table};

const FIRST: &str = "Synthetic One Co.";
const SECOND: &str = "Synthetic Two Co.";
const SITE: &str = "Head office";
const TEAM: &str = "Sales 1";

/// Four people: three in the sales team (two of the first legal entity), one with no team.
fn roster(first_number: usize) -> Vec<Vec<String>> {
    let header = [
        "name",
        "rrn",
        "employee_number",
        "hire_date",
        "company",
        "workplace",
        "org_unit",
    ];
    let people = [(FIRST, TEAM), (FIRST, TEAM), (SECOND, TEAM), (SECOND, "")];
    let mut rows = vec![header.map(str::to_owned).to_vec()];
    for (n, (company, team)) in people.iter().enumerate() {
        let number = format!("O-{}", first_number + n);
        let rrn = synthetic_rrn(&number);
        rows.push(
            [
                format!("Synthetic Person {}", first_number + n),
                rrn,
                number,
                format!("2023-0{}-01", n + 1),
                (*company).into(),
                SITE.into(),
                (*team).into(),
            ]
            .to_vec(),
        );
    }
    rows
}

async fn dry(
    i: &Importer,
    file: &str,
    rows: &[Vec<String>],
) -> (Uuid, EmployeeImportDryRunSummary) {
    let cells: Vec<Vec<&str>> = (rows.iter())
        .map(|r| r.iter().map(String::as_str).collect())
        .collect();
    let sheet: Vec<&[&str]> = cells.iter().map(Vec::as_slice).collect();
    let run = (i
        .preview(
            file,
            &[table("People", 0, &sheet)],
            &WorkbookMappingRequest::default(),
        )
        .await)
        .unwrap()
        .run_id;
    (run, i.dry_run(run, Decisions::default()).await)
}

fn placed(plan: &EmployeeImportDryRunSummary) -> Vec<(Option<Uuid>, Option<Uuid>)> {
    (plan.rows.iter())
        .map(|r| {
            let p = r.new_person.as_ref().unwrap();
            (p.workplace_id, p.org_unit_id)
        })
        .collect()
}

async fn count(i: &Importer, sql: &str) -> i64 {
    i.count(sql).await
}

const ENTITIES: &str =
    "SELECT count(*) FROM legal_entities WHERE org_id = $1 AND voided_at IS NULL";
const DRAFTS: &str = "SELECT count(*) FROM legal_entities WHERE org_id = $1 AND voided_at IS NULL AND needs_confirmation";
const WORKPLACES: &str = "SELECT count(*) FROM workplaces WHERE org_id = $1 AND voided_at IS NULL";
const TEAMS: &str = "SELECT count(*) FROM org_units u WHERE u.org_id = $1 AND (SELECT attributes->>'kind' = 'department' AND attributes->>'status' = 'active' FROM org_unit_revisions r WHERE r.org_unit_id = u.id ORDER BY version DESC LIMIT 1)";
const PLACED: &str = "SELECT count(*) FROM employees e WHERE e.org_id = $1 AND EXISTS (SELECT 1 FROM employment_assignments a WHERE a.employee_id = e.id AND a.superseded_at IS NULL)";

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_empty_console_takes_its_organisation_from_the_roster(pool: PgPool) {
    let i = importer(pool).await;
    let (run, plan) = dry(&i, "two-entities.xlsx", &roster(1)).await;
    assert_eq!(plan.review.count, 0, "{:?}", plan.review.items);
    let creates = plan
        .setup_creates
        .expect("the dry run counts what it creates");
    assert_eq!(
        (
            creates.legal_entities,
            creates.workplaces,
            creates.departments
        ),
        (2, 2, 2)
    );
    let at = placed(&plan);
    assert!(at.iter().all(|(w, _)| w.is_some()), "{at:?}");
    assert_ne!(
        at[0].1, at[2].1,
        "the same team name in two legal entities is two teams"
    );
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    assert_eq!(
        (
            count(&i, ENTITIES).await,
            count(&i, DRAFTS).await,
            count(&i, WORKPLACES).await,
            count(&i, TEAMS).await,
            count(&i, PLACED).await
        ),
        (2, 2, 2, 2, 4)
    );
    // Each person is placed from their own hire date, and sits in their own legal entity's team.
    let starts: Vec<(String, String)> = sqlx::query_as(
        "SELECT e.employee_number, a.valid_from::text FROM employees e JOIN employment_assignments a \
           ON a.employee_id = e.id AND a.superseded_at IS NULL WHERE e.org_id = $1 ORDER BY 1",
    )
    .bind(i.org())
    .fetch_all(&i.owner)
    .await
    .unwrap();
    assert_eq!(starts[0], ("O-1".into(), "2023-01-01".into()));
    let teams: Vec<(String, Option<Uuid>)> = sqlx::query_as(
        "SELECT company, org_unit_id FROM employees WHERE org_id = $1 ORDER BY employee_number",
    )
    .bind(i.org())
    .fetch_all(&i.owner)
    .await
    .unwrap();
    assert_eq!(teams[0], (FIRST.into(), teams[1].1));
    assert_eq!(teams[2].0, SECOND);
    assert_ne!(teams[0].1, teams[2].1);
    assert!(teams[..3].iter().all(|t| t.1.is_some()));

    // The same file again binds everything it created: nothing new, nobody asked about.
    let (_, again) = dry(&i, "two-entities-again.xlsx", &roster(1)).await;
    assert_eq!(again.setup_creates, None);
    assert_eq!(again.review.count, 0, "{:?}", again.review.items);
    // New people in the same teams land where the first file put theirs.
    let (_, more) = dry(&i, "two-entities-more.xlsx", &roster(11)).await;
    assert_eq!(more.setup_creates, None);
    assert_eq!(placed(&more)[..3], at_now(&i).await[..3]);
}

/// The workplace and team of the first file's people, in file order.
async fn at_now(i: &Importer) -> Vec<(Option<Uuid>, Option<Uuid>)> {
    sqlx::query_as(
        "SELECT a.workplace_id, e.org_unit_id FROM employees e LEFT JOIN employment_assignments a \
           ON a.employee_id = e.id AND a.superseded_at IS NULL WHERE e.org_id = $1 ORDER BY e.employee_number",
    )
    .bind(i.org())
    .fetch_all(&i.owner)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_rollback_removes_what_the_apply_created(pool: PgPool) {
    let i = importer(pool).await;
    let (run, plan) = dry(&i, "two-entities.xlsx", &roster(1)).await;
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    roll_back(&i, run).await;
    assert_eq!(
        (
            count(&i, ENTITIES).await,
            count(&i, WORKPLACES).await,
            count(&i, TEAMS).await
        ),
        (0, 0, 0)
    );
}

/// Rolls `run` back, as its only operator during setup.
async fn roll_back(i: &Importer, run: Uuid) {
    let preview = (i.f.hr)
        .preview_import_rollback(i.f.principal.clone(), run)
        .await
        .unwrap();
    assert!(preview.blockers.is_empty(), "{:?}", preview.blockers);
    let request = RollbackRequest {
        preview_digest: preview.preview_digest,
        acknowledged: true,
        reason_code: None,
        note: None,
        step_up: None,
    };
    let solo = SecondPersonContext {
        other_eligible_holders: 0,
        sole_holder_refuse: false,
        routed: false,
    };
    let done = (i.f.hr)
        .rollback_import(i.f.principal.clone(), run, request, None, solo)
        .await
        .unwrap();
    assert_eq!(done.status, "ROLLED_BACK");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_rollback_keeps_what_a_later_run_placed_people_in(pool: PgPool) {
    let i = importer(pool).await;
    let (run, plan) = dry(&i, "two-entities.xlsx", &roster(1)).await;
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    let (later, more) = dry(&i, "two-entities-more.xlsx", &roster(11)).await;
    i.apply(later, &more.dry_run_digest).await.unwrap();
    roll_back(&i, run).await;
    let kept = (
        count(&i, ENTITIES).await,
        count(&i, WORKPLACES).await,
        count(&i, TEAMS).await,
    );
    assert_eq!(kept, (2, 2, 2));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn after_go_live_nothing_is_created_unasked(pool: PgPool) {
    let i = importer(pool).await;
    sqlx::query("UPDATE tenant_phase SET phase = 'OPERATING' WHERE org_id = $1")
        .bind(i.org())
        .execute(&i.owner)
        .await
        .unwrap();
    let (_, plan) = dry(&i, "two-entities.xlsx", &roster(1)).await;
    assert_eq!(plan.setup_creates, None);
    assert!(placed(&plan).iter().all(|(w, _)| w.is_none()));
}

/// The first legal entity's two people of [`roster`].
fn first_only() -> Vec<Vec<String>> {
    roster(1)[..3].to_vec()
}

async fn binds_silently(i: &Importer, site: Uuid, team: Uuid) {
    let (_, plan) = dry(i, "first-only.xlsx", &first_only()).await;
    assert_eq!(plan.review.count, 0, "{:?}", plan.review.items);
    assert_eq!(plan.setup_creates, None);
    assert_eq!(placed(&plan), [(Some(site), Some(team)); 2]);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_legal_entity_without_a_certificate_binds_by_its_name(pool: PgPool) {
    use console_entity_adapter_postgres::{
        Draft, PgEntityError, PgEntityStore, create_drafts_in_tx,
    };
    let i = importer(pool).await;
    let mut actor = crate::file_place::actor(&i);
    actor.command_id = Some(Uuid::new_v4());
    let (entity, site) = (Uuid::new_v4(), Uuid::new_v4());
    let draft = |id, name: &str| Draft {
        id,
        name: name.into(),
        opened: None,
    };
    let (entities, workplaces) = (
        vec![draft(entity, FIRST)],
        vec![(entity, draft(site, SITE))],
    );
    let (port, by) = (crate::entity_fixture::port(), actor.clone());
    console_platform_db::with_audits::<_, _, PgEntityError>(&i.f.rt, actor.org, move |tx| {
        Box::pin(async move {
            let events =
                create_drafts_in_tx(tx, &by, (&entities, &workplaces), port.as_ref()).await?;
            Ok(((), events))
        })
    })
    .await
    .unwrap();
    let store = PgEntityStore::new(i.f.rt.clone());
    let team = crate::file_place::department(&i, &store, TEAM, site).await;
    binds_silently(&i, site, team).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_certified_legal_entity_named_exactly_binds_without_a_click(pool: PgPool) {
    let i = importer(pool).await;
    let (site, store) =
        crate::file_place::entity(&i, (FIRST, "000211-0006241", "000-81-00009"), SITE).await;
    let team = crate::file_place::department(&i, &store, TEAM, site).await;
    binds_silently(&i, site, team).await;
}

/// The second person's legal entity, written in full-width letters.
fn two_spellings() -> Vec<Vec<String>> {
    let mut rows = roster(1)[..3].to_vec();
    rows[2][4] = "\u{ff33}ynthetic One Co.".into();
    rows
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn spellings_of_one_registered_name_create_one_legal_entity(pool: PgPool) {
    let i = importer(pool).await;
    let (_, plan) = dry(&i, "two-spellings.xlsx", &two_spellings()).await;
    let creates = plan
        .setup_creates
        .expect("the dry run counts what it creates");
    assert_eq!((creates.legal_entities, creates.workplaces), (1, 1));
    let at = placed(&plan);
    assert_eq!(at[0], at[1]);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn creating_the_organisation_takes_the_grants_to_write_it(pool: PgPool) {
    use console_hr_adapter_postgres::import::types::EmployeeImportApplyRequest;
    let i = importer(pool).await;
    let (run, plan) = dry(&i, "two-entities.xlsx", &roster(1)).await;
    let mut member = i.f.principal.clone();
    member.roles = [console_platform_authz::Role::Member].into();
    let body = EmployeeImportApplyRequest {
        dry_run_digest: plan.dry_run_digest.clone(),
        skip_unresolved: false,
    };
    let apply = (i.f.hr).apply_import(member, i.store.clone(), run, body);
    let refused = crate::harness::with_driver_slot(apply).await.unwrap_err();
    assert_eq!(refused.status.as_u16(), 403, "{refused:?}");
    assert_eq!((count(&i, ENTITIES).await, count(&i, PLACED).await), (0, 0));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_dry_run_made_during_setup_creates_nothing_once_the_tenant_is_live(pool: PgPool) {
    let i = importer(pool).await;
    let (run, plan) = dry(&i, "two-entities.xlsx", &roster(1)).await;
    assert!(plan.setup_creates.is_some());
    sqlx::query("UPDATE tenant_phase SET phase = 'OPERATING' WHERE org_id = $1")
        .bind(i.org())
        .execute(&i.owner)
        .await
        .unwrap();
    assert!(i.apply(run, &plan.dry_run_digest).await.is_err());
    assert_eq!((count(&i, ENTITIES).await, count(&i, PLACED).await), (0, 0));
}
