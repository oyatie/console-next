// SPDX-License-Identifier: LicenseRef-Proprietary
//! One classification for workplace masking and access-record subjects.
use crate::{WorkplaceState, WorkplaceView};
pub use console_kernel_core::personal_data::{WORKPLACE_PERSONAL_FIELDS, WorkplacePersonalField};
use uuid::Uuid;

pub fn workplace_personal_field_is_present(
    field: WorkplacePersonalField,
    state: &WorkplaceState,
) -> bool {
    match field {
        WorkplacePersonalField::RepresentativeName => state.representative_name.is_some(),
        WorkplacePersonalField::Mobile => state.mobile.is_some(),
        WorkplacePersonalField::Email => state.email.is_some(),
    }
}

fn hide(field: WorkplacePersonalField, state: &mut WorkplaceState) {
    match field {
        WorkplacePersonalField::RepresentativeName => state.representative_name = None,
        WorkplacePersonalField::Mobile => state.mobile = None,
        WorkplacePersonalField::Email => state.email = None,
    }
}

/// Whose restricted fields a read shows. A legal entity's own (representatives, executives, joint
/// operators) go by one answer; a workplace's go workplace by workplace, by the check its save
/// asks: a form saves the whole workplace, so what its reader cannot see it would save as empty.
pub struct Personal {
    pub entity: bool,
    workplace: Box<dyn Fn(Uuid, Uuid) -> bool + Send + Sync>,
}

impl Personal {
    /// `workplace` answers for one workplace, given its legal entity and itself.
    pub fn by_workplace(
        entity: bool,
        workplace: impl Fn(Uuid, Uuid) -> bool + Send + Sync + 'static,
    ) -> Self {
        Self {
            entity,
            workplace: Box::new(workplace),
        }
    }

    /// Empties the restricted fields of a workplace whose reader may not change it, in the state
    /// in force and in every scheduled one.
    pub fn mask(&self, view: &mut WorkplaceView) {
        let holds = |state: &WorkplaceState| {
            WORKPLACE_PERSONAL_FIELDS
                .iter()
                .any(|field| workplace_personal_field_is_present(*field, state))
        };
        if !view.current.iter().chain(&view.scheduled).any(holds)
            || (self.workplace)(view.legal_entity_id, view.id)
        {
            return;
        }
        for state in view.current.iter_mut().chain(&mut view.scheduled) {
            for field in WORKPLACE_PERSONAL_FIELDS {
                hide(*field, state);
            }
        }
    }
}

/// One answer for the legal entity and every workplace of it.
impl From<bool> for Personal {
    fn from(all: bool) -> Self {
        Self::by_workplace(all, move |_, _| all)
    }
}
