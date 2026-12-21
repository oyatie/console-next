//! The per-request audit metadata captured at the authenticated boundary
//! (INF-02 access log: access location, and the session the personal-data handler acted in).

pub mod access_log;

use std::net::{IpAddr, SocketAddr};

use axum::extract::{ConnectInfo, Request};
use console_kernel_core::{AuditRequestContext, TraceContext};
use http::HeaderMap;
use uuid::Uuid;

use super::{RequestAuditContext, TrustedClientIp};

pub(crate) fn request_audit_context(
    request: &Request,
    session_id: Option<Uuid>,
) -> RequestAuditContext {
    let headers = request.headers();
    RequestAuditContext {
        trace: trace_context(headers),
        request: AuditRequestContext {
            ip: trusted_or_direct_client_ip(request).map(|ip| ip.to_string()),
            user_agent: header_text(headers, http::header::USER_AGENT.as_str()).map(str::to_owned),
            auth_method: Some("bearer".to_owned()),
            device: header_text(headers, "x-device-id").map(str::to_owned),
        },
        session_id,
    }
}

pub(crate) fn trusted_or_direct_client_ip(request: &Request) -> Option<IpAddr> {
    request
        .extensions()
        .get::<TrustedClientIp>()
        .copied()
        .map(TrustedClientIp::get)
        .or_else(|| {
            request
                .extensions()
                .get::<ConnectInfo<SocketAddr>>()
                .map(|ConnectInfo(peer)| peer.ip())
        })
}

pub(crate) fn header_text<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get(name)?
        .to_str()
        .ok()
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

pub(crate) fn trace_context(headers: &HeaderMap) -> TraceContext {
    header_text(headers, "traceparent")
        .and_then(parse_traceparent)
        .unwrap_or_else(TraceContext::generate)
}

pub(crate) fn parse_traceparent(value: &str) -> Option<TraceContext> {
    let mut fields = value.split('-');
    let version = fields.next()?;
    let trace_id = fields.next()?;
    let span_id = fields.next()?;
    let flags = fields.next()?;
    if fields.next().is_some()
        || version == "ff"
        || !is_lower_hex(version, 2)
        || !is_lower_hex(flags, 2)
        || trace_id.bytes().all(|byte| byte == b'0')
        || span_id.bytes().all(|byte| byte == b'0')
    {
        return None;
    }
    TraceContext::new(trace_id, span_id).ok()
}

fn is_lower_hex(value: &str, len: usize) -> bool {
    value.len() == len
        && value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}
