// SPDX-License-Identifier: LicenseRef-Proprietary
//! Filtered query handler for `GET /api/v1/payroll/runs`.

use axum::Json;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use console_kernel_core::{AuditAction, AuditEvent, TraceContext};
use console_payroll_adapter_postgres::{
    PayrollRunPage, RunListFilter, list_runs_with_filter_in_tx,
};
use console_platform_authz::Feature;
use console_platform_db::with_audits;
use serde::Deserialize;
use uuid::Uuid;

use crate::{PageParams, PayrollRestState, RestError, access, principal_from_headers};

#[derive(Debug, Default, Deserialize)]
pub(crate) struct RunListParams {
    pub(crate) limit: Option<i64>,
    pub(crate) offset: Option<i64>,
    #[serde(default)]
    pub(crate) pay_group_id: Option<Uuid>,
    #[serde(default)]
    pub(crate) legal_entity_id: Option<Uuid>,
    #[serde(default)]
    pub(crate) workplace_id: Option<Uuid>,
    #[serde(default)]
    pub(crate) attribution_month: Option<String>,
    #[serde(default)]
    pub(crate) sensitive_only: Option<bool>,
}

impl From<PageParams> for RunListParams {
    fn from(value: PageParams) -> Self {
        Self {
            limit: value.limit,
            offset: value.offset,
            pay_group_id: None,
            legal_entity_id: None,
            workplace_id: None,
            attribution_month: None,
            sensitive_only: None,
        }
    }
}

pub(crate) fn validate_attribution_month(raw: Option<String>) -> Result<Option<String>, RestError> {
    let Some(month) = raw else {
        return Ok(None);
    };
    let bytes = month.as_bytes();
    let valid = bytes.len() == 7
        && bytes[0..4].iter().all(u8::is_ascii_digit)
        && &bytes[0..4] != b"0000"
        && bytes[4] == b'-'
        && bytes[5..7].iter().all(u8::is_ascii_digit)
        && matches!((bytes[5] - b'0') * 10 + (bytes[6] - b'0'), 1..=12);
    if !valid {
        return Err(RestError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation",
            "attribution_month must be in YYYY-MM format",
        ));
    }
    Ok(Some(month))
}

pub(crate) async fn list_runs_page(
    state: &PayrollRestState,
    headers: &HeaderMap,
    params: impl Into<RunListParams>,
) -> Result<PayrollRunPage, RestError> {
    let params = params.into();
    let principal = principal_from_headers(state, headers).await?;
    let (org, actor) = (principal.org_id, principal.user_id);
    let pool = state.store.pool().clone();
    with_audits::<_, PayrollRunPage, RestError>(&pool, org, move |tx| {
        Box::pin(async move {
            let read = Feature::PayrollRunRead;
            let facts = access::require_pay_action_in_tx(tx, org, actor, read).await?;
            let attribution_month = validate_attribution_month(params.attribution_month)?;
            let visible = access::visible_pay_groups(tx, &facts, read).await?;
            let filter = RunListFilter {
                pay_group_id: params.pay_group_id,
                legal_entity_id: params.legal_entity_id,
                workplace_id: params.workplace_id,
                attribution_month,
                sensitive_only: params.sensitive_only.unwrap_or(false),
            };
            let page =
                list_runs_with_filter_in_tx(tx, params.limit, params.offset, &filter, &visible)
                    .await
                    .map_err(RestError::from_store)?;
            let event = AuditEvent::new(
                Some(actor),
                AuditAction::new("payroll_run.list_read").map_err(RestError::from_kernel)?,
                "payroll_draft_run",
                "query",
                TraceContext::generate(),
                time::OffsetDateTime::now_utc(),
            )
            .with_org(org);
            Ok((page, vec![event]))
        })
    })
    .await
}

pub(crate) async fn list_runs(
    State(state): State<PayrollRestState>,
    headers: HeaderMap,
    Query(params): Query<RunListParams>,
) -> Result<Response, RestError> {
    let page = list_runs_page(&state, &headers, params).await?;
    Ok(Json(page).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attribution_month_accepts_valid_year_month_and_none() {
        assert_eq!(validate_attribution_month(None).unwrap(), None);
        for valid in ["2026-01", "2026-06", "2026-12", "1999-11", "0001-01"] {
            assert_eq!(
                validate_attribution_month(Some(valid.to_owned())).unwrap(),
                Some(valid.to_owned())
            );
        }
    }

    #[test]
    fn attribution_month_rejects_malformed_values_with_422() {
        for bad in [
            "",
            "2026-00",
            "2026-13",
            "2026-6",
            "2026-06-01",
            "0000-01",
            "2026/06",
            "abcd-06",
            "2026-ab",
        ] {
            let err = validate_attribution_month(Some(bad.to_owned())).unwrap_err();
            assert_eq!(err.status, StatusCode::UNPROCESSABLE_ENTITY, "{bad}");
        }
    }

    #[test]
    fn run_list_params_defaults_all_optional_filters() {
        let parsed: RunListParams = serde_json::from_str("{}").unwrap();
        assert!(parsed.pay_group_id.is_none());
        assert!(parsed.legal_entity_id.is_none());
        assert!(parsed.workplace_id.is_none());
        assert!(parsed.attribution_month.is_none());
        assert!(parsed.sensitive_only.is_none());

        let wp = Uuid::new_v4();
        let raw = format!(
            r#"{{"workplace_id":"{wp}","attribution_month":"2026-10","sensitive_only":true}}"#
        );
        let parsed: RunListParams = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed.workplace_id, Some(wp));
        assert_eq!(parsed.attribution_month.as_deref(), Some("2026-10"));
        assert_eq!(parsed.sensitive_only, Some(true));
    }
}
