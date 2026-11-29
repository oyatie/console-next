// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

pub(super) async fn check(
    rt_pool: &PgPool,
    sae: OrgId,
    sae_branch: BranchId,
    t2_branch: BranchId,
    sae_mechanic: UserId,
    sae_equipment: EquipmentId,
) {
    console_platform_request_context::scope_org(sae, async {
        use console_inspection_application::ScheduleOptionKind::{Equipment, Mechanic};
        let store = PgInspectionStore::new(rt_pool.clone());
        let matches = store
            .schedule_options(
                Equipment,
                console_kernel_core::BranchAudience::all(),
                None,
                "TEST-25".into(),
                0,
            )
            .await
            .unwrap();
        assert_eq!(matches.items.len(), 1);
        assert_eq!(matches.items[0].id, *sae_equipment.as_uuid());
        assert!(matches.next_offset.is_none());
        assert!(
            store
                .schedule_options(
                    Equipment,
                    console_kernel_core::BranchAudience::single(t2_branch),
                    None,
                    String::new(),
                    0
                )
                .await
                .unwrap()
                .items
                .is_empty()
        );
        let people = store
            .schedule_options(
                Mechanic,
                console_kernel_core::BranchAudience::all(),
                Some(sae_branch),
                String::new(),
                0,
            )
            .await
            .unwrap();
        assert_eq!(people.items.len(), 1);
        assert_eq!(people.items[0].id, *sae_mechanic.as_uuid());
        assert!(
            store
                .schedule_options(
                    Mechanic,
                    console_kernel_core::BranchAudience::all(),
                    Some(t2_branch),
                    String::new(),
                    0
                )
                .await
                .unwrap()
                .items
                .is_empty()
        );
        assert!(
            store
                .schedule_options(
                    Mechanic,
                    console_kernel_core::BranchAudience::all(),
                    None,
                    String::new(),
                    0
                )
                .await
                .is_err()
        );
    })
    .await;
}
