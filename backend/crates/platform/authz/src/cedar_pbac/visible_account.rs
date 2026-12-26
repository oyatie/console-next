// SPDX-License-Identifier: LicenseRef-Proprietary
//! What is one account's own among the decision facts, and many accounts asked about one record.
use super::{DecisionFacts, db};
use crate::access::{AccessSnapshot, NodeRef, load_access_subject};
use console_kernel_core::{KernelError, OrgId, Timestamp};
use sqlx::{Postgres, Transaction};
use std::sync::Arc;
use uuid::Uuid;

impl DecisionFacts {
    /// Turns to another account of the tenant over the same nodes, for asking many accounts about one record.
    ///
    /// # Errors
    /// As [`load_facts`](super::load_facts), and then these facts stay the account's they were.
    pub async fn turn_to(
        &mut self,
        tx: &mut Transaction<'_, Postgres>,
        actor: Uuid,
    ) -> Result<(), KernelError> {
        (self.roles, self.employee_id, self.access) =
            account_facts(tx, self.org, actor, None).await?;
        self.actor = actor;
        Ok(())
    }

    /// `resource` and what it lies in, up to the tenant: where a grant must stand to reach it.
    pub fn path(&self, resource: NodeRef) -> &[NodeRef] {
        self.paths.get(&resource).map_or(&[], |path| &path.0)
    }
}

/// What is the account's own among the facts: its live roles, its employee link and what it may do.
pub(super) async fn account_facts(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor: Uuid,
    access: Option<Arc<AccessSnapshot>>,
) -> Result<(Vec<String>, Option<Uuid>, Arc<AccessSnapshot>), KernelError> {
    let account: Option<(Vec<String>, Option<Uuid>)> = sqlx::query_as(
        "SELECT u.roles, e.id FROM users u
         LEFT JOIN employees e ON e.org_id = u.org_id AND e.id = u.employee_id
         WHERE u.org_id = $1 AND u.id = $2 AND u.is_active",
    )
    .bind(org.as_uuid())
    .bind(actor)
    .fetch_optional(tx.as_mut())
    .await
    .map_err(db)?;
    let (roles, employee_id) =
        account.ok_or_else(|| KernelError::forbidden("Cedar facts require an active account"))?;
    let access = match access {
        Some(access) => access,
        None => Arc::new(AccessSnapshot::new(
            load_access_subject(tx, org, actor, Timestamp::now_utc()).await?,
        )),
    };
    access.permissions(org, actor)?;
    Ok((roles, employee_id, access))
}
