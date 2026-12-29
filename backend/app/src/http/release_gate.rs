// SPDX-License-Identifier: LicenseRef-Proprietary
//! Release toggles hide an unreleased screen in the SPA; this gate keeps that
//! screen's new routes closed on the server too. A route listed in
//! [`GATED_ROUTES`], read or write, answers 403 `feature_not_released` to an
//! authenticated caller until one of its toggles is on. An unauthenticated
//! request passes on to the route's own authentication, so it still answers
//! 401. Routes not listed stay open behind their own authorization.

use axum::Router;
use axum::extract::{MatchedPath, Request};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use console_platform_access::AccessService;
use console_platform_authz::access::{Domain, Level};
use console_platform_request_context::RequestContextError as E;
use serde_json::json;

use crate::state::{AppState, DatabaseDependency};

pub const RELEASE_GATE_CODE: &str = "feature_not_released";

/// Deciding leave in the approval inbox, and granting the right to.
pub const LEAVE_APPROVAL: &str = "leave-approval-grants";

/// (method, route template as mounted, toggle): the reads and writes of the
/// unreleased screens. A route with several rows is open while any of its
/// toggles is on.
pub const GATED_ROUTES: &[(&str, &str, &str)] = &[
    (
        "POST",
        "/api/v1/approvals/bulk-decision",
        "approvals-return-bulk-print",
    ),
    ("POST", "/api/v1/approvals/bulk-decision", LEAVE_APPROVAL),
    (
        "POST",
        "/api/v2/leave/requests/{id}/withdraw",
        LEAVE_APPROVAL,
    ),
    (
        "GET",
        "/api/v2/leave/requests/{id}/other-days",
        LEAVE_APPROVAL,
    ),
    (
        "POST",
        "/api/v2/leave/requests/{id}/other-days",
        LEAVE_APPROVAL,
    ),
    (
        "POST",
        "/api/v2/leave/requests/{id}/keep-days",
        LEAVE_APPROVAL,
    ),
    ("POST", "/api/v2/leave/requests/{id}/move", LEAVE_APPROVAL),
    ("GET", "/api/v1/audit/export", "audit-export"),
    (
        "GET",
        "/api/v1/employees/{id}/corrections",
        "hr-corrections",
    ),
    (
        "GET",
        "/api/v1/employees/lifecycle-events/bulk",
        "hr-bulk-history",
    ),
    // Start over ships dark until its job is bound to the counts its dialog showed and scrubs import staging.
    (
        "GET",
        "/api/v1/employees/setup-start-over",
        "setup-start-over",
    ),
    (
        "POST",
        "/api/v1/employees/setup-start-over",
        "setup-start-over",
    ),
    (
        "POST",
        "/api/v1/attendance/batches/import",
        "attendance-punch-import",
    ),
    (
        "PUT",
        "/api/v1/employees/{id}/roster-fields",
        "hr-custom-fields",
    ),
    ("POST", "/api/v1/roster-fields", "hr-custom-fields"),
    ("PATCH", "/api/v1/roster-fields/{id}", "hr-custom-fields"),
    (
        "POST",
        "/api/v1/integrity/findings/{id}/triage",
        "integrity-findings",
    ),
    (
        "POST",
        "/api/v1/me/action-inbox/items/{id}/comments",
        "inbox-comments",
    ),
    (
        "DELETE",
        "/api/v1/me/action-inbox/items/{id}/comments/{comment_id}",
        "inbox-comments",
    ),
    (
        "PUT",
        "/api/v1/me/notification-policies",
        "notification-center",
    ),
    (
        "DELETE",
        "/api/v1/me/notification-policies/{id}",
        "notification-center",
    ),
    (
        "POST",
        "/api/v1/me/notifications/read-all",
        "notification-center",
    ),
    (
        "POST",
        "/api/v1/me/notifications/read-all",
        "notifications-bell",
    ),
    (
        "POST",
        "/api/v1/me/notifications/{id}/read",
        "notification-center",
    ),
    (
        "POST",
        "/api/v1/me/notifications/{id}/read",
        "notifications-bell",
    ),
    (
        "POST",
        "/api/v1/me/notifications/{id}/unread",
        "notification-center",
    ),
    (
        "PUT",
        "/api/v1/onboarding/steps/{key}/owner",
        "setup-step-owners",
    ),
    (
        "POST",
        "/api/v1/org-structure/units/{orgUnitId}/reactivate",
        "org-unit-reactivate",
    ),
    (
        "GET",
        "/api/v1/org-units/{id}/heads",
        "org-head-appointments",
    ),
    (
        "POST",
        "/api/v1/org-units/{id}/heads",
        "org-head-appointments",
    ),
    (
        "GET",
        "/api/v1/workplaces/{workplaceId}/heads",
        "org-head-appointments",
    ),
    (
        "POST",
        "/api/v1/workplaces/{workplaceId}/heads",
        "org-head-appointments",
    ),
    (
        "POST",
        "/api/v1/org-heads/{appointmentId}/end",
        "org-head-appointments",
    ),
];

/// (role-line domain, toggle). The release before these domains fails to list
/// roles holding a line it cannot parse, so no role takes one until its screen
/// is released.
pub(crate) const GATED_DOMAINS: &[(Domain, &str)] = &[
    (Domain::Integrity, "integrity-findings"),
    (Domain::Leave, LEAVE_APPROVAL),
];

/// (domain, level, toggle): the lines whose every door waits for the toggle. Until then they open
/// nothing and are not offered; a stored one keeps loading.
const GATED_LINES: &[(Domain, Level, &str)] = &[
    (Domain::Audit, Level::Export, "audit-export"),
    (Domain::Pay, Level::Export, "payroll-exports"),
];

/// The gated routes none of whose toggles is on.
pub(crate) fn closed_routes(released: &[String]) -> Vec<(&'static str, &'static str)> {
    let on = |m: &str, p: &str| {
        GATED_ROUTES
            .iter()
            .any(|(m2, p2, t)| *m2 == m && *p2 == p && released.iter().any(|r| r == t))
    };
    let mut closed = Vec::new();
    for (m, p, _) in GATED_ROUTES {
        if !on(m, p) && !closed.contains(&(*m, *p)) {
            closed.push((*m, *p));
        }
    }
    closed
}

/// The role-line domains whose toggle is off.
pub(crate) fn held_domains(released: &[String]) -> Vec<Domain> {
    GATED_DOMAINS
        .iter()
        .filter(|(_, t)| !released.iter().any(|r| r == t))
        .map(|(d, _)| *d)
        .collect()
}

pub(crate) fn hold_domains(service: AccessService, state: &AppState) -> AccessService {
    let released = &state.config.release_toggles;
    let lines = GATED_LINES
        .iter()
        .filter(|(_, _, t)| !released.iter().any(|r| r == t))
        .map(|(domain, level, _)| (*domain, *level))
        .collect();
    service
        .with_held_domains(held_domains(released))
        .with_held_lines(lines)
}

pub(crate) fn with_release_gate(router: Router, state: &AppState) -> Router {
    let closed = closed_routes(&state.config.release_toggles);
    let (DatabaseDependency::Postgres(pool), Some(verifier)) =
        (&state.database, state.jwt_verifier.clone())
    else {
        return router;
    };
    if closed.is_empty() {
        return router;
    }
    let pool = pool.clone();
    router.layer(axum::middleware::from_fn(
        move |request: Request, next: Next| {
            let (closed, pool, verifier) = (closed.clone(), pool.clone(), verifier.clone());
            async move {
                let gated = request
                    .extensions()
                    .get::<MatchedPath>()
                    .is_some_and(|path| {
                        closed.contains(&(request.method().as_str(), path.as_str()))
                    });
                if !gated {
                    return next.run(request).await;
                }
                let resolved = console_platform_request_context::resolve_principal(
                    &verifier,
                    &pool,
                    request.headers(),
                )
                .await;
                // An unauthenticated caller meets the route's own 401; any other
                // failure stays closed.
                match resolved {
                    Err(
                        E::MissingOrg
                        | E::MissingBearer
                        | E::InvalidToken
                        | E::InvalidClaim(_)
                        | E::WrongTokenTier,
                    ) => next.run(request).await,
                    _ => refusal(),
                }
            }
        },
    ))
}

fn refusal() -> Response {
    let body = json!({ "error": { "code": RELEASE_GATE_CODE, "message": "this feature is not released on this deployment" } });
    (StatusCode::FORBIDDEN, axum::Json(body)).into_response()
}

#[cfg(test)]
mod tests {
    use super::{LEAVE_APPROVAL, closed_routes, held_domains};
    use console_platform_authz::access::Domain;

    #[test]
    fn a_write_with_two_toggles_stays_open_while_either_is_on() {
        let read_all = ("POST", "/api/v1/me/notifications/read-all");
        let unread = ("POST", "/api/v1/me/notifications/{id}/unread");
        assert!(closed_routes(&[]).contains(&read_all));
        let bell = ["notifications-bell".to_owned()];
        assert!(!closed_routes(&bell).contains(&read_all));
        assert!(
            closed_routes(&bell).contains(&unread),
            "unread is the center's alone"
        );
        assert!(
            closed_routes(&["notification-center".to_owned()])
                .iter()
                .all(|(_, p)| !p.starts_with("/api/v1/me/notification"))
        );
        let closed = closed_routes(&[]);
        assert_eq!(
            closed.len(),
            closed
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            "one entry per route"
        );
    }

    #[test]
    fn an_unreleased_screen_keeps_its_reads_closed_too() {
        for (read, toggle) in [
            ("/api/v1/audit/export", "audit-export"),
            ("/api/v1/employees/{id}/corrections", "hr-corrections"),
            ("/api/v1/employees/lifecycle-events/bulk", "hr-bulk-history"),
        ] {
            assert!(closed_routes(&[]).contains(&("GET", read)), "{read}");
            assert!(
                !closed_routes(&[toggle.to_owned()]).contains(&("GET", read)),
                "{read} opens with {toggle}"
            );
        }
    }

    #[test]
    fn head_appointments_stay_closed_until_their_screen_is_released() {
        let routes = [
            ("GET", "/api/v1/org-units/{id}/heads"),
            ("POST", "/api/v1/org-units/{id}/heads"),
            ("GET", "/api/v1/workplaces/{workplaceId}/heads"),
            ("POST", "/api/v1/workplaces/{workplaceId}/heads"),
            ("POST", "/api/v1/org-heads/{appointmentId}/end"),
        ];
        let released = closed_routes(&["org-head-appointments".to_owned()]);
        for route in routes {
            assert!(closed_routes(&[]).contains(&route), "{route:?}");
            assert!(!released.contains(&route), "{route:?} opens");
        }
    }

    #[test]
    fn a_personnel_card_field_is_neither_defined_nor_filled_until_released() {
        let routes = [
            ("POST", "/api/v1/roster-fields"),
            ("PATCH", "/api/v1/roster-fields/{id}"),
            ("PUT", "/api/v1/employees/{id}/roster-fields"),
        ];
        let released = closed_routes(&["hr-custom-fields".to_owned()]);
        for route in routes {
            assert!(closed_routes(&[]).contains(&route), "{route:?}");
            assert!(!released.contains(&route), "{route:?} opens");
        }
    }

    #[test]
    fn bulk_decisions_wait_for_the_returns_release() {
        let bulk = ("POST", "/api/v1/approvals/bulk-decision");
        assert!(closed_routes(&["approvals".to_owned()]).contains(&bulk));
        assert!(!closed_routes(&["approvals-return-bulk-print".to_owned()]).contains(&bulk));
        assert!(!closed_routes(&[LEAVE_APPROVAL.to_owned()]).contains(&bulk));
    }

    #[test]
    fn a_domain_is_held_until_its_toggle_is_on() {
        assert_eq!(held_domains(&[]), [Domain::Integrity, Domain::Leave]);
        assert_eq!(
            held_domains(&["leave-approval-grants".to_owned()]),
            [Domain::Integrity]
        );
    }
}
