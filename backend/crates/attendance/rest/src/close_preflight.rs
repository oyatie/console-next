// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a month close would find, read before anyone closes it.
use crate::*;
use console_attendance_application::ClosePreflightRead;

#[derive(Serialize)]
pub(crate) struct ClosePreflightDto {
    month: String,
    branch_scope: String,
    checks: Vec<CloseCheckDto>,
    can_close: bool,
    undecided_leave: Vec<UndecidedLeaveDto>,
}
#[derive(Serialize)]
struct UndecidedLeaveDto {
    name: String,
    start_date: String,
    end_date: String,
}
impl From<ClosePreflightRead> for ClosePreflightDto {
    fn from(v: ClosePreflightRead) -> Self {
        Self {
            month: v.month.to_string(),
            branch_scope: v
                .branch_id
                .map(|i| i.to_string())
                .unwrap_or_else(|| "org".into()),
            checks: v.checks.into_iter().map(CloseCheckDto::from).collect(),
            can_close: v.can_close,
            undecided_leave: v
                .undecided_leave
                .into_iter()
                .map(|leave| UndecidedLeaveDto {
                    name: leave.name,
                    start_date: leave.start_date.to_string(),
                    end_date: leave.end_date.to_string(),
                })
                .collect(),
        }
    }
}
pub(crate) async fn close_preflight(
    State(state): State<AttendanceRestState>,
    headers: HeaderMap,
    Json(body): Json<CloseBody>,
) -> Result<Json<ClosePreflightDto>, RestError> {
    let p = principal(&state, &headers).await?;
    require_for_branch(&p, CLOSE, body.branch_scope)?;
    let checks = state
        .store
        .close_checks(
            &scope(&p),
            &CloseMonth {
                month: body.month.clone(),
                branch_scope: body.branch_scope,
                attest: false,
            },
        )
        .await
        .map_err(RestError::store)?;
    let named: Vec<_> = checks
        .undecided_leave
        .iter()
        .map(|leave| leave.employee_id)
        .collect();
    if !named.is_empty() {
        audit::read(
            &state,
            &p,
            "attendance.closes_read",
            body.month,
            &named,
            None,
        )
        .await?;
    }
    Ok(Json(ClosePreflightDto::from(checks)))
}
