// SPDX-License-Identifier: LicenseRef-Proprietary
use std::sync::{Arc, Mutex, PoisonError};

use axum::Router;
use axum::body::{Body, HttpBody};
use axum::extract::{Request, State};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::Response;
use futures::StreamExt;
use futures::future::{Either, ready};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, watch};

use super::{MAX_REQUEST_BODY_BYTES, overload::unavailable};

// A 2 MiB array of one-key objects retains 107 MiB with the application's JSON
// features. Reserve for both the decoded value and a command's canonical copy.
const JSON_MEMORY_PER_BYTE: usize = 128;
// Only multipart uploads can exceed the JSON cap. Account for capture, fingerprint
// and multipart buffers while the command is in flight.
const UPLOAD_MEMORY_PER_BYTE: usize = 4;

fn memory_charge(bytes: usize) -> usize {
    let json = bytes.min(MAX_REQUEST_BODY_BYTES) * JSON_MEMORY_PER_BYTE;
    json.max(bytes.saturating_mul(UPLOAD_MEMORY_PER_BYTE))
}

/// Apply the individual extraction limit and one admission pool shared by all routes.
pub(crate) fn with_body_budget(router: Router, budget: usize) -> Router {
    router
        .layer(axum::extract::DefaultBodyLimit::max(MAX_REQUEST_BODY_BYTES))
        .layer(from_fn_with_state(
            Arc::new(Semaphore::new(budget)),
            admit_body,
        ))
}

async fn admit_body(
    State(budget): State<Arc<Semaphore>>,
    request: Request,
    next: Next,
) -> Response {
    if request.body().is_end_stream() {
        return next.run(request).await;
    }
    let (parts, body) = request.into_parts();
    let mut bytes_read = 0usize;
    let (exhausted, mut refusal) = watch::channel(());
    let reservation = Arc::new(Mutex::new(None::<OwnedSemaphorePermit>));
    let streaming = Arc::clone(&reservation);
    let stream = body.into_data_stream().then(move |chunk| {
        if let Ok(data) = &chunk {
            let total = bytes_read.saturating_add(data.len());
            let additional = memory_charge(total) - memory_charge(bytes_read);
            let charge = u32::try_from(additional).unwrap_or(u32::MAX);
            let Ok(permit) = Arc::clone(&budget).try_acquire_many_owned(charge) else {
                let exhausted = exhausted.clone();
                return Either::Left(async move {
                    // Cancel the handler before an extractor can persist a body error.
                    // A body consumed after the response has started gets a stream error.
                    exhausted.send_replace(());
                    exhausted.closed().await;
                    Err(axum::Error::new("request body memory budget exhausted"))
                });
            };
            let mut held = streaming.lock().unwrap_or_else(PoisonError::into_inner);
            match held.as_mut() {
                Some(held) => held.merge(permit),
                None => *held = Some(permit),
            }
            bytes_read = total;
        }
        Either::Right(ready(chunk))
    });
    let request = Request::from_parts(parts, Body::from_stream(stream));
    // The handler can retain its parsed value after it has dropped the body.
    tokio::select! {
        Ok(()) = refusal.changed() => unavailable(),
        response = next.run(request) => response,
    }
}

#[cfg(test)]
#[path = "body_budget_tests.rs"]
mod tests;
