// SPDX-License-Identifier: LicenseRef-Proprietary
//! Both listeners reserve memory as body chunks arrive and retain it until the
//! handler returns. Exhaustion wakes the middleware to send 503 with Retry-After
//! before a downstream extractor can turn an admission refusal into a parse error.
use std::sync::{Arc, Mutex, PoisonError};

use axum::Router;
use axum::body::{Body, HttpBody};
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use console_platform_request_context::body_media::BodyMedia;
use futures::StreamExt;
use futures::future::{Either, ready};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, watch};

use super::{MAX_REQUEST_BODY_BYTES, overload::unavailable};

/// Half the shipped API container's 512 MiB remains available to other work.
pub(crate) const DEFAULT_BODY_MEMORY_BYTES: usize = 256 * 1024 * 1024;

// A 2 MiB array of one-key objects retains 107 MiB with the application's JSON
// features. Reserve for both the decoded value and a command's canonical copy.
const JSON_MEMORY_PER_BYTE: usize = 128;
// Captured wire bytes plus up to two wire lengths for a growing upload buffer.
// Command reservation hashes the fingerprint before binding it to a query.
const UPLOAD_MEMORY_PER_BYTE: usize = 3;

#[derive(Clone)]
struct BodyBudget {
    pool: Arc<Semaphore>,
    max_request_charge: usize,
}

impl BodyBudget {
    fn new(bytes: usize) -> Self {
        Self {
            pool: Arc::new(Semaphore::new(bytes)),
            // Leave capacity for three other equally sized requests on this listener.
            max_request_charge: bytes / 4,
        }
    }

    fn reserve(&self, charge: usize) -> Result<OwnedSemaphorePermit, StatusCode> {
        let permits = u32::try_from(charge).map_err(|_| StatusCode::PAYLOAD_TOO_LARGE)?;
        Arc::clone(&self.pool)
            .try_acquire_many_owned(permits)
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)
    }
}

/// Apply the individual extraction limit and one admission pool shared by all routes.
pub(crate) fn with_body_budget(router: Router, budget: usize) -> Router {
    // A route-owned extractor limit runs inside this default and takes precedence.
    router
        .layer(axum::extract::DefaultBodyLimit::max(MAX_REQUEST_BODY_BYTES))
        .layer(from_fn_with_state(
            BodyBudget::new(budget),
            charge_body_memory,
        ))
}

async fn charge_body_memory(
    State(budget): State<BodyBudget>,
    request: Request,
    next: Next,
) -> Response {
    if request.body().is_end_stream() {
        return next.run(request).await;
    }
    let (rate, max_charge) = match BodyMedia::from_headers(request.headers()) {
        BodyMedia::Other => (UPLOAD_MEMORY_PER_BYTE, budget.max_request_charge),
        _ => (
            JSON_MEMORY_PER_BYTE,
            budget
                .max_request_charge
                .min(MAX_REQUEST_BODY_BYTES * JSON_MEMORY_PER_BYTE),
        ),
    };
    let (parts, body) = request.into_parts();
    let mut charged_bytes = 0usize;
    let (refuse_tx, mut refuse_rx) = watch::channel(StatusCode::SERVICE_UNAVAILABLE);
    let handler_charge = Arc::new(Mutex::new(None::<OwnedSemaphorePermit>));
    let body_charge = Arc::clone(&handler_charge);
    let stream = body.into_data_stream().then(move |chunk| {
        if let Ok(data) = &chunk {
            let chunk_charge = data.len().saturating_mul(rate);
            let total = charged_bytes.saturating_add(chunk_charge);
            let result = if total > max_charge {
                Err(StatusCode::PAYLOAD_TOO_LARGE)
            } else {
                budget.reserve(chunk_charge)
            };
            let permit = match result {
                Ok(permit) => permit,
                Err(status) => {
                    let refuse_tx = refuse_tx.clone();
                    return Either::Left(async move {
                        refuse_tx.send_replace(status);
                        refuse_tx.closed().await;
                        Err(axum::Error::new("request body admission refused"))
                    });
                }
            };
            let mut held = body_charge.lock().unwrap_or_else(PoisonError::into_inner);
            match held.as_mut() {
                Some(held) => held.merge(permit),
                None => *held = Some(permit),
            }
            charged_bytes = total;
        }
        Either::Right(ready(chunk))
    });
    let request = Request::from_parts(parts, Body::from_stream(stream));
    // The handler can retain its parsed value after it has dropped the body.
    let response = tokio::select! {
        Ok(()) = refuse_rx.changed() => match *refuse_rx.borrow() {
            StatusCode::SERVICE_UNAVAILABLE => {
                metrics::counter!("request_body_budget_refusals_total").increment(1);
                tracing::debug!("request body memory budget exhausted");
                unavailable()
            }
            status => (status, "request body too large").into_response(),
        },
        response = next.run(request) => response,
    };
    drop(handler_charge);
    response
}

#[cfg(test)]
#[path = "body_budget_tests.rs"]
mod tests;
