// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! A department name is one level. A name holding a path (the org sheet's download writes
//! "Sales HQ > Sales 3") is refused before anything is written, whether the screens, an
//! import or a direct call sends it, so no department is ever named after a path.

mod common;

use common::*;
use console_entity_application::OrgSetupOp;
use sqlx::PgPool;
use uuid::Uuid;

const ORG: Uuid = Uuid::from_u128(0xA000_0000_0000_0000_0000_0000_0000_0B13);
const UNITS: &str = "SELECT count(*) FROM org_units WHERE org_id = $1";

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_department_name_holding_a_path_is_refused_and_nothing_is_written(owner: PgPool) {
    let (store, actor) = tenant(&owner, ORG, "A").await;
    let (_, [(hq, _), _]) = two_workplaces(&store, &actor).await;
    let sales = store
        .apply_org_setup_batch(
            &cmd(&actor),
            vec![under_workplace("a", "Sales HQ", hq)],
            port(),
        )
        .await
        .unwrap()
        .units[0]
        .org_unit_id;
    let units = || async {
        sqlx::query_scalar::<_, i64>(UNITS)
            .bind(ORG)
            .fetch_one(&owner)
            .await
            .unwrap()
    };
    let before = units().await;
    for name in [
        "Sales HQ > Sales 3",
        "Sales HQ>Sales 3",
        "Sales HQ \u{203a} Sales 3",
    ] {
        let created = vec![
            under_workplace("b", "Sales 9", hq),
            under_workplace("c", name, hq),
        ];
        let refused = store
            .apply_org_setup_batch(&cmd(&actor), created, port())
            .await
            .unwrap_err();
        assert_eq!(
            code(refused).1,
            vec![("ops[1].name".into(), "name_is_a_path")],
            "{name}"
        );
        let renamed = OrgSetupOp::Rename {
            org_unit_id: Some(sales),
            expected_version: Some(1),
            name: Some(name.into()),
        };
        let refused = store
            .apply_org_setup_batch(&cmd(&actor), vec![renamed], port())
            .await
            .unwrap_err();
        assert_eq!(
            code(refused).1,
            vec![("ops[0].name".into(), "name_is_a_path")],
            "{name}"
        );
    }
    // Nothing of a refused batch was written, its plain first department included.
    assert_eq!(units().await, before);
}
