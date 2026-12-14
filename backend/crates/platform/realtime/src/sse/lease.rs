//! Per-user and process-wide open-stream counts behind the 429.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use crate::ChangeReader;
use axum::http::StatusCode;
use console_kernel_core::{OrgId, UserId};

use super::SseState;
use crate::PgRealtimeHub;
use crate::auth::RealtimeApiError;

#[derive(Debug, Default)]
pub(super) struct StreamState {
    per_user: HashMap<(OrgId, UserId), usize>,
    total: usize,
}

pub(super) type StreamCounts = Arc<Mutex<StreamState>>;

pub(super) struct Lease {
    streams: StreamCounts,
    key: (OrgId, UserId),
    hub: Arc<PgRealtimeHub>,
    pub(super) connection: Option<uuid::Uuid>,
}

impl Lease {
    /// Refuses one stream over either the per-user or global cap. Never evicts
    /// the oldest: two visible tabs would evict each other in a loop.
    pub(super) fn acquire(
        state: &SseState,
        reader: &ChangeReader,
    ) -> Result<Self, RealtimeApiError> {
        let key = (reader.org_id(), reader.user_id());
        let mut streams = state.streams.lock().unwrap_or_else(PoisonError::into_inner);
        let open = streams.per_user.get(&key).copied().unwrap_or(0);
        if open >= state.config.max_streams_per_user {
            return Err(RealtimeApiError::new(
                StatusCode::TOO_MANY_REQUESTS,
                "too_many_requests",
                "too many open event streams",
            ));
        }
        if streams.total >= state.config.max_streams_total {
            tracing::warn!(
                support_ref = %uuid::Uuid::new_v4(),
                code = "sse_global_limit",
                "realtime SSE global capacity reached"
            );
            return Err(RealtimeApiError::new(
                StatusCode::TOO_MANY_REQUESTS,
                "too_many_requests",
                "too many open event streams",
            ));
        }
        streams.per_user.insert(key, open + 1);
        streams.total += 1;
        Ok(Self {
            streams: Arc::clone(&state.streams),
            key,
            hub: Arc::clone(&state.rest.hub),
            connection: None,
        })
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        let mut streams = self.streams.lock().unwrap_or_else(PoisonError::into_inner);
        match streams.per_user.get(&self.key).copied() {
            Some(open) if open > 1 => {
                streams.per_user.insert(self.key, open - 1);
            }
            _ => {
                streams.per_user.remove(&self.key);
            }
        }
        streams.total = streams.total.saturating_sub(1);
        drop(streams);
        // A body dropped by a gone client has no async tail to clean up in.
        if let (Some(id), Ok(runtime)) = (
            self.connection.take(),
            tokio::runtime::Handle::try_current(),
        ) {
            let hub = Arc::clone(&self.hub);
            runtime.spawn(async move { hub.remove_connection(id).await });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sse::SseConfig;
    use crate::{RealtimeHubConfig, RealtimeRestState};
    use console_kernel_core::BranchScope;
    use console_platform_authz::Principal;

    fn reader(org: OrgId, user: UserId) -> ChangeReader {
        Principal::new(user, org, Default::default(), BranchScope::All).into()
    }

    fn sse_state(max_streams_per_user: usize, max_streams_total: usize) -> SseState {
        let hub = Arc::new(PgRealtimeHub::for_tests(RealtimeHubConfig::default()));
        SseState::new(
            RealtimeRestState::new(hub, None),
            SseConfig {
                max_streams_per_user,
                max_streams_total,
            },
        )
    }

    #[test]
    fn default_sse_config_sets_global_stream_cap() {
        let config = SseConfig::default();
        assert_eq!(config.max_streams_per_user, 10);
        assert_eq!(config.max_streams_total, 1024);
    }

    #[tokio::test]
    async fn global_cap_rejects_distinct_users_with_429_and_releases_on_drop() {
        let state = sse_state(10, 2);
        let first = Lease::acquire(&state, &reader(OrgId::one(), UserId::new())).unwrap();
        let second = Lease::acquire(&state, &reader(OrgId::new(), UserId::new())).unwrap();

        let err = Lease::acquire(&state, &reader(OrgId::new(), UserId::new()))
            .err()
            .expect("third stream across distinct users must hit global cap");
        assert_eq!(err.status, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(err.code, "too_many_requests");

        drop(first);
        let third = Lease::acquire(&state, &reader(OrgId::new(), UserId::new())).unwrap();
        assert!(Lease::acquire(&state, &reader(OrgId::new(), UserId::new())).is_err());

        drop(second);
        drop(third);
        assert!(Lease::acquire(&state, &reader(OrgId::one(), UserId::new())).is_ok());
    }

    #[tokio::test]
    async fn global_cap_is_atomic_under_concurrent_acquires() {
        let state = sse_state(10, 3);
        let mut tasks = tokio::task::JoinSet::new();
        for _ in 0..16 {
            let state = state.clone();
            tasks
                .spawn(async move { Lease::acquire(&state, &reader(OrgId::one(), UserId::new())) });
        }
        let mut leases = Vec::new();
        let mut rejected = 0usize;
        while let Some(result) = tasks.join_next().await {
            match result.unwrap() {
                Ok(lease) => leases.push(lease),
                Err(err) => {
                    assert_eq!(err.status, StatusCode::TOO_MANY_REQUESTS);
                    rejected += 1;
                }
            }
        }
        assert_eq!(leases.len(), 3);
        assert_eq!(rejected, 13);
        drop(leases);
        assert!(Lease::acquire(&state, &reader(OrgId::one(), UserId::new())).is_ok());
    }
}
