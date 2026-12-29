// SPDX-License-Identifier: LicenseRef-Proprietary
//! A workplace created in setup from its name alone is drafted, as a roster import drafts one.

use console_entity_application::{Actor, CreateWorkplace};
use console_kernel_core::{AuditEvent, TenantPhase};
use serde_json::json;
use uuid::Uuid;

use crate::org_units::OrgUnitSetupWritePort;
use crate::setup_draft::{Draft, create_drafts_in_tx};
use crate::workplace_tx::create_workplace_in_tx;
use crate::{Admitted, PgEntityError, Tx};

/// Creates the workplace: drafted when setup gives its name alone, else validated in full.
pub(crate) async fn create_in_tx(
    tx: &mut Tx<'_>,
    actor: &Actor,
    admitted: Admitted,
    entity: Uuid,
    cmd: &CreateWorkplace,
    port: &dyn OrgUnitSetupWritePort,
    references: Option<console_entity_application::WorkplaceReferenceResolver>,
) -> Result<(Uuid, Vec<AuditEvent>), PgEntityError> {
    // In setup a workplace given its name alone is drafted, as a roster import drafts one.
    let named = named_only(cmd).filter(|_| admitted.phase == TenantPhase::Setup);
    Ok(match named {
        Some(draft) => (
            draft.id,
            create_drafts_in_tx(tx, actor, (&[], &[(entity, draft)]), port).await?,
        ),
        None => create_workplace_in_tx(tx, actor, admitted, entity, cmd, port, references).await?,
    })
}

/// A create that gives the workplace's name (and the day it opens) and nothing else: in setup it
/// is drafted, its other details asked before go-live. `None` for any other body.
fn named_only(cmd: &CreateWorkplace) -> Option<Draft> {
    let body = serde_json::to_value(cmd).ok()?;
    let bare = body.as_object()?.iter().all(|(k, v)| {
        matches!(k.as_str(), "name" | "opened_on") || v.is_null() || *v == json!(false)
    });
    let name = cmd.input.name.as_deref().map(str::trim);
    let name = name.filter(|n| !n.is_empty() && n.chars().count() <= 200)?;
    let opened_on = match cmd.input.opened_on.as_deref() {
        Some(d) => {
            Some(time::Date::parse(d, &time::format_description::well_known::Iso8601::DATE).ok()?)
        }
        None => None,
    };
    bare.then(|| Draft {
        id: Uuid::new_v4(),
        name: name.to_owned(),
        opened: None,
        opened_on,
    })
}
