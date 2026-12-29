// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a setup import created for the organisation goes with its people, and only that is
//! promised: whoever stays keeps the legal entity, workplace and departments around them.
use sqlx::PgPool;
use uuid::Uuid;

use crate::harness::{Importer, importer};
use crate::own_row::link;
use crate::setup_org::{ENTITIES, FIRST, SECOND, SITE, TEAM, TEAMS, WORKPLACES};
use crate::setup_org::{count, dry, roll_back, roster};

/// The legal entities, workplaces and departments the preview says will go.
pub(crate) async fn removed(i: &Importer, run: Uuid) -> [Vec<String>; 3] {
    let preview = (i.f.hr)
        .preview_import_rollback(i.f.principal.clone(), run)
        .await
        .unwrap();
    let removes = preview
        .removes
        .expect("a setup rollback lists what it removes");
    [
        removes.legal_entities,
        removes.workplaces,
        removes.departments,
    ]
    .map(|list| list.into_iter().map(|n| n.name).collect())
}

/// The import registered the own line of whoever undoes it: what that line sits in stays, and
/// the preview names exactly what goes.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_preview_names_only_what_goes_beside_an_own_line(pool: PgPool) {
    for (own, gone, left) in [
        (
            "O-4",
            [vec![FIRST], vec![SITE], vec![TEAM, TEAM]],
            (1, 1, 0),
        ),
        ("O-1", [vec![SECOND], vec![SITE], vec![TEAM]], (1, 1, 1)),
    ] {
        let i = importer(pool.clone()).await;
        let (run, plan) = dry(&i, "two-entities.xlsx", &roster(1)).await;
        i.apply(run, &plan.dry_run_digest).await.unwrap();
        let own: Uuid = sqlx::query_scalar(
            "SELECT id FROM employees WHERE org_id = $1 AND employee_number = $2",
        )
        .bind(i.org())
        .bind(own)
        .fetch_one(&i.owner)
        .await
        .unwrap();
        link(&i, own).await;
        assert_eq!(removed(&i, run).await, gone);
        roll_back(&i, run).await;
        let kept = (
            count(&i, ENTITIES).await,
            count(&i, WORKPLACES).await,
            count(&i, TEAMS).await,
        );
        assert_eq!(kept, left);
    }
}
