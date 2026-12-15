// SPDX-License-Identifier: LicenseRef-Proprietary
//! A roster that names its entity and workplace once, above the header (a
//! label and, further right, its value). During setup the file creates what it
//! names and the console lacks; departments are matched in that workplace only.

use console_entity_adapter_postgres::PgEntityStore;
use console_entity_application::Actor;
use console_hr_domain::import::detect::WorkbookMappingRequest;
use console_hr_domain::import::grid::GridSheet;
use console_hr_domain::import::plan::Decisions;
use sqlx::PgPool;
use uuid::Uuid;

use crate::harness::{Importer, grid, importer};

use crate::entity_fixture;

/// A corporation's name is written in Hangul, or the entity is not offered as an employer.
pub(crate) const ENTITY: &str = entity_fixture::ENTITY_NAME;
pub(crate) const SITE: &str = "Synthetic Site";
const TEAM: &str = "Synthetic Team";
const NEW_TEAM: &str = "Synthetic New Team";

/// The label block, a header on the fourth row, and three people: one in a
/// department the workplace has, one with none, one in a department to create.
pub(crate) fn roster(entity: &str, site: &str) -> GridSheet {
    let mut cells = vec![(0, 0, "Company name"), (1, 0, "Workplace")];
    if !entity.is_empty() {
        cells.push((0, 3, entity));
    }
    if !site.is_empty() {
        cells.push((1, 3, site));
    }
    cells.extend([
        (3, 0, "Department"),
        (3, 1, "Employee Name"),
        (3, 2, "Hire Date"),
        (4, 0, TEAM),
        (4, 1, "Avery Stone"),
        (4, 2, "2024-03-04"),
        (5, 1, "Blair Hart"),
        (5, 2, "2023-01-02"),
        (6, 0, NEW_TEAM),
        (6, 1, "Casey Moore"),
        (6, 2, "2022-05-06"),
    ]);
    grid("Roster", &cells)
}

pub(crate) fn actor(i: &Importer) -> Actor {
    Actor {
        org: i.f.principal.org_id,
        user: i.f.principal.user_id,
        trace: console_kernel_core::TraceContext::generate(),
        command_id: None,
        scope: console_entity_application::EntityScope::Tenant,
    }
}

/// The entity, certified, with one workplace named `site`; `(workplace, store)`.
pub(crate) async fn set_up(i: &Importer, site: &str) -> (Uuid, PgEntityStore) {
    entity(i, (ENTITY, "000211-0006241", "000-81-00009"), site).await
}

/// A certified corporation `(name, corporate no., business no.)` with one workplace named
/// `site`; `(workplace, store)`.
pub(crate) async fn entity(
    i: &Importer,
    (name, crn, brn): (&str, &str, &str),
    site: &str,
) -> (Uuid, PgEntityStore) {
    let actor = actor(i);
    let store = PgEntityStore::new(i.f.rt.clone());
    let cmd = || entity_fixture::cmd(&actor);
    let entity = store
        .create_entity(&cmd(), entity_fixture::corporation(name, crn))
        .await
        .unwrap()
        .record
        .id;
    let registration = store
        .create_registration(&cmd(), entity, entity_fixture::certificate(brn))
        .await
        .unwrap()
        .record
        .id;
    let workplace = store
        .create_workplace(
            &cmd(),
            entity,
            entity_fixture::workplace_from(registration, site),
            entity_fixture::port(),
        )
        .await
        .unwrap()
        .record
        .id;
    (workplace, store)
}

pub(crate) async fn department(
    i: &Importer,
    store: &PgEntityStore,
    name: &str,
    workplace: Uuid,
) -> Uuid {
    store
        .apply_org_setup_batch(
            &entity_fixture::cmd(&actor(i)),
            vec![entity_fixture::under_workplace("d", name, workplace)],
            entity_fixture::port(),
        )
        .await
        .unwrap()
        .units[0]
        .org_unit_id
}

/// During setup nothing holds the file: its label's entity and workplace, and the departments
/// the workplace lacks, are created with its people, and everyone is placed there.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn during_setup_the_label_creates_its_entity_workplace_and_departments(pool: PgPool) {
    let i = importer(pool).await;
    let run = i
        .preview(
            "labelled.xlsx",
            &[roster(ENTITY, SITE)],
            &WorkbookMappingRequest::default(),
        )
        .await
        .unwrap()
        .run_id;
    let plan = i.dry_run(run, Decisions::default()).await;
    assert_eq!(plan.review.blocking, 0, "{:?}", plan.review.items);
    let creates = plan.setup_creates.as_ref().unwrap();
    assert_eq!(
        (
            creates.legal_entities,
            creates.workplaces,
            creates.departments
        ),
        (1, 1, 2)
    );
    let at: Vec<Option<Uuid>> = (plan.rows.iter())
        .map(|r| r.new_person.as_ref().unwrap().workplace_id)
        .collect();
    assert!(at.iter().all(|w| w.is_some() && *w == at[0]), "{at:?}");
    let report = i.apply(run, &plan.dry_run_digest).await.unwrap();
    assert_eq!(report.unplaced.unwrap().rows, 0);
    assert_eq!(
        i.count("SELECT count(*) FROM employment_assignments WHERE org_id = $1 AND superseded_at IS NULL")
            .await,
        3
    );
}
