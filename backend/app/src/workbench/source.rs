// SPDX-License-Identifier: LicenseRef-Proprietary
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use console_kernel_core::BranchScope;

use super::{ScopeFailure, ScopeFuture};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceFailure {
    /// Ordinary source-read denial: the aggregate remains a partial 200 when
    /// another source succeeds. It is intentionally distinct from preflight
    /// explicit-branch scope denial.
    Denied {
        code: &'static str,
    },
    Unavailable {
        code: &'static str,
    },
}

pub type SourceFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, SourceFailure>> + Send + 'a>>;

pub(super) async fn bounded_source<T>(
    future: SourceFuture<'_, T>,
    deadline: Duration,
) -> Result<T, SourceFailure> {
    match tokio::time::timeout(deadline, future).await {
        Ok(result) => result,
        Err(_) => Err(SourceFailure::Unavailable {
            code: "source_timeout",
        }),
    }
}

pub(super) async fn bounded_scope(
    future: ScopeFuture<'_>,
    deadline: Duration,
) -> Result<BranchScope, ScopeFailure> {
    match tokio::time::timeout(deadline, future).await {
        Ok(result) => result,
        Err(_) => Err(ScopeFailure::Unavailable {
            code: "source_scope_timeout",
        }),
    }
}
