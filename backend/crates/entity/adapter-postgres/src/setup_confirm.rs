// SPDX-License-Identifier: LicenseRef-Proprietary
//! During setup a business registration confirms the draft legal entity it is entered for.

use console_entity_domain::codes::BizKind;
use console_entity_domain::registration_classification::classification;
use console_kernel_core::ChangeMode;
use uuid::Uuid;

use crate::{PgEntityError, Tx};

/// During setup, a draft legal entity of unknown kind takes the one kind its registration
/// number's middle code names (none when the code allows several), and a draft with a kind is
/// confirmed. Returns the kind the registration is checked against.
pub(crate) async fn confirm_entity(
    tx: &mut Tx<'_>,
    (entity, kind): (Uuid, Option<BizKind>),
    mode: ChangeMode,
    brn: Option<&str>,
) -> Result<Option<BizKind>, PgEntityError> {
    if mode != ChangeMode::Setup {
        return Ok(kind);
    }
    let kind = kind.or_else(
        || match brn.and_then(classification)?.biz_kinds.as_slice() {
            [one] => BizKind::parse(one),
            _ => None,
        },
    );
    if let Some(kind) = kind {
        sqlx::query(
            "UPDATE legal_entities SET biz_kind = COALESCE(biz_kind, $2), needs_confirmation = false \
             WHERE id = $1 AND needs_confirmation",
        )
        .bind(entity)
        .bind(kind.as_str())
        .execute(tx.as_mut())
        .await?;
    }
    Ok(kind)
}
