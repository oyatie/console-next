// SPDX-License-Identifier: LicenseRef-Proprietary
//! Whether a class of changes goes through its approval route.

use crate::read::{db_error, load_rows_in_tx};
use console_kernel_core::{KernelError, OrgId, Resolved, Timestamp};
use console_settings_domain::{OverrideRow, SettingKey, SettingValue, resolve};
use sqlx::PgConnection;

/// The route of one class of changes, an `approval.policy.<class>` key, tenant-wide. Nothing routes
/// while the tenant is in SETUP (owner: policy is not a blocker before go-live). Fail closed: any
/// value but `none`, and an unresolved key, reads as `route`.
#[derive(Debug)]
pub struct ApprovalRoute {
    key: SettingKey,
    rows: Vec<OverrideRow>,
    setup: bool,
    now: Timestamp,
}

impl ApprovalRoute {
    /// For a write: the phase is read under a share lock, so a go-live racing the write waits for it
    /// to commit; call it inside that write's transaction, never a read-only one.
    ///
    /// # Errors
    /// As [`load_rows_in_tx`].
    pub async fn load(
        conn: &mut PgConnection,
        org: OrgId,
        key: SettingKey,
    ) -> Result<Self, KernelError> {
        let phase = "SELECT phase FROM tenant_phase WHERE org_id = $1 FOR SHARE";
        Self::load_with(conn, org, key, phase).await
    }

    /// For a read, such as a list or a preview: the phase without a row lock, since a lock would give
    /// every read a transaction id and a commit flush.
    ///
    /// # Errors
    /// As [`load_rows_in_tx`].
    pub async fn load_for_read(
        conn: &mut PgConnection,
        org: OrgId,
        key: SettingKey,
    ) -> Result<Self, KernelError> {
        let phase = "SELECT phase FROM tenant_phase WHERE org_id = $1";
        Self::load_with(conn, org, key, phase).await
    }

    async fn load_with(
        conn: &mut PgConnection,
        org: OrgId,
        key: SettingKey,
        phase_sql: &'static str,
    ) -> Result<Self, KernelError> {
        let phase: Option<String> = sqlx::query_scalar(phase_sql)
            .bind(org.as_uuid())
            .fetch_optional(&mut *conn)
            .await
            .map_err(db_error)?;
        // The clock `effective_from` is stamped with.
        let now = sqlx::query_scalar("SELECT now()")
            .fetch_one(&mut *conn)
            .await
            .map_err(db_error)?;
        let (_, mut rows) = load_rows_in_tx(conn, org, &[key], None).await?;
        Ok(Self {
            key,
            rows: rows.remove(&key).unwrap_or_default(),
            setup: phase.as_deref() == Some("SETUP"),
            now,
        })
    }

    /// Whether a change made now goes through the route.
    #[must_use]
    pub fn routes(&self) -> bool {
        self.routes_since(None)
    }

    /// Whether a change under way goes through the route: one that began at `since` keeps the rule of
    /// that moment, whatever the tenant decided afterwards.
    #[must_use]
    pub fn routes_since(&self, since: Option<Timestamp>) -> bool {
        !self.setup && self.configured(since.unwrap_or(self.now))
    }

    fn configured(&self, at: Timestamp) -> bool {
        !matches!(
            resolve(self.key, &self.rows, None, at),
            Ok(Resolved {
                value: SettingValue::Code("none"),
                ..
            })
        )
    }
}

/// [`ApprovalRoute::load`], asked for a change made now.
///
/// # Errors
/// As [`load_rows_in_tx`].
pub async fn approval_routes_in_tx(
    conn: &mut PgConnection,
    org: OrgId,
    key: SettingKey,
) -> Result<bool, KernelError> {
    Ok(ApprovalRoute::load(conn, org, key).await?.routes())
}

/// [`ApprovalRoute::load_for_read`], asked for a change made now.
///
/// # Errors
/// As [`load_rows_in_tx`].
pub async fn approval_routes_for_read_in_tx(
    conn: &mut PgConnection,
    org: OrgId,
    key: SettingKey,
) -> Result<bool, KernelError> {
    Ok(ApprovalRoute::load_for_read(conn, org, key).await?.routes())
}

/// What is configured now whatever the phase: what holds from go-live.
///
/// # Errors
/// As [`load_rows_in_tx`].
pub async fn approval_route_configured_in_tx(
    conn: &mut PgConnection,
    org: OrgId,
    key: SettingKey,
) -> Result<bool, KernelError> {
    let route = ApprovalRoute::load_for_read(conn, org, key).await?;
    Ok(route.configured(route.now))
}
