// SPDX-License-Identifier: LicenseRef-Proprietary
//! The erasure receipt retains the target identity after the tenant is gone.
use aws_lc_rs::digest::{SHA256, digest};
use serde::{Deserialize, Serialize};
use time::{
    Date, OffsetDateTime,
    macros::{offset, time},
};
use uuid::Uuid;

time::serde::format_description!(iso_date, Date, "[year]-[month]-[day]");

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TenantEraseCommand {
    Open,
    Approve,
    Cancel,
}
impl TenantEraseCommand {
    pub const fn action(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Approve => "approve",
            Self::Cancel => "cancel",
        }
    }
    pub fn payload_hash(self, org: Uuid, id: Uuid) -> String {
        let payload = format!("tenant_erase:{org}:{id}:{}", self.action());
        let bytes = digest(&SHA256, payload.as_bytes());
        bytes
            .as_ref()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct TenantEraseRequest {
    pub id: Uuid,
    pub target_org_id: Uuid,
    pub requested_by: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    pub opened_at: OffsetDateTime,
    pub approved_by: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub cooling_until: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub cancelled_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub erased_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub failed_at: Option<OffsetDateTime>,
    /// Refusal code, or SQLSTATE with the table and constraint that stopped the last run.
    pub failure: Option<String>,
}
#[derive(Debug, sqlx::FromRow)]
pub struct OverdueTenantErase {
    pub target_org_id: Uuid,
    pub failure: Option<String>,
    /// Failed within the last worker tick, so each attempt is logged once.
    pub fresh: bool,
}
#[derive(Debug, Serialize)]
pub struct TenantEraseRead {
    pub request: Option<TenantEraseRequest>,
    pub second_operator_available: bool,
    pub archived: bool,
    pub legal_hold: bool,
    /// What the evidence hold says; a kept support record has no words of its own.
    pub hold_reason: Option<String>,
    #[serde(with = "iso_date::option")]
    pub hold_until: Option<Date>,
    pub cooling_hours: i64,
}

/// The nightly release, 03:00 to 06:00 in Korea, gives up when it waits for a lock, and an erasure holds
/// many of them for up to half an hour: one that would meet it starts after it.
#[must_use]
pub fn erasure_start(at: OffsetDateTime) -> OffsetDateTime {
    let local = at.to_offset(offset!(+9));
    if (time!(2:30)..time!(6:00)).contains(&local.time()) {
        local.replace_time(time!(6:00))
    } else {
        at
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::datetime;

    #[test]
    fn an_erasure_keeps_clear_of_the_nightly_release() {
        for (due, start) in [
            (
                datetime!(2026-12-28 02:29:59 +9),
                datetime!(2026-12-28 02:29:59 +9),
            ),
            (
                datetime!(2026-12-28 02:30 +9),
                datetime!(2026-12-28 06:00 +9),
            ),
            (
                datetime!(2026-12-27 20:59:59 UTC),
                datetime!(2026-12-28 06:00 +9),
            ),
            (
                datetime!(2026-12-28 06:00 +9),
                datetime!(2026-12-28 06:00 +9),
            ),
        ] {
            assert_eq!(erasure_start(due), start);
        }
    }

    #[test]
    fn payload_hash_matches_sha256_vector() {
        assert_eq!(
            TenantEraseCommand::Open.payload_hash(Uuid::nil(), Uuid::nil()),
            "eb0bee879d3a5deae7f15b9236b30b8468b7ae144a28ba63a62c6207e85701c9"
        );
    }
}
