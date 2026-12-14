//! Cross-cutting HTTP concerns: request limits, errors, metrics, tracing, ops endpoints.

pub(crate) mod cache_control;
pub(crate) mod client_errors;
pub(crate) mod error;
pub(crate) mod metrics;
pub(crate) mod ops;
pub(crate) mod overload;
pub(crate) mod redact;
pub(crate) mod release_gate;
pub(crate) mod release_toggles;
pub(crate) mod security_headers;
pub(crate) mod status;
pub(crate) mod support_reference;
pub(crate) mod trace;

/// Global request-body cap. Modest by design: the JSON APIs here carry small
/// payloads, and large evidence uploads go straight to object storage via
/// presigned URLs rather than through this process. Bounds memory per request.
pub(crate) use console_platform_request_context::DEFAULT_REQUEST_BODY_BYTES as MAX_REQUEST_BODY_BYTES;
