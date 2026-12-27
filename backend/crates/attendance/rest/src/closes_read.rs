// SPDX-License-Identifier: LicenseRef-Proprietary
//! Month close board, what a close would check, and their batched access records.
use crate::*;
use console_attendance_application::DaysBeforeStart;
use console_platform_request_context::audit_context::access_log::AccessRecord;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CloseListQuery {
    month: String,
    branch_id: Option<Uuid>,
}
pub(crate) async fn list_closes(
    State(state): State<AttendanceRestState>,
    headers: HeaderMap,
    AttendanceQuery(q): AttendanceQuery<CloseListQuery>,
) -> Result<Json<MonthCloseBoardDto>, RestError> {
    let p = principal(&state, &headers).await?;
    require_for_branch(&p, READ, q.branch_id)?;
    record_read("closes");
    let month = AttendanceDateRange::selected_month_with_buffer(&q.month)
        .map_err(|error| {
            RestError::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "validation",
                error.to_string(),
            )
        })?
        .from;
    let closes = state
        .store
        .list_closes(&scope(&p), q.branch_id, month)
        .await
        .map_err(RestError::store)?;
    let preflight = if closes.is_empty() {
        let preflight = state
            .store
            .close_checks(
                &scope(&p),
                &CloseMonth {
                    month: q.month.clone(),
                    branch_scope: q.branch_id,
                    attest: false,
                },
            )
            .await
            .map_err(RestError::store)?;
        Some(preflight)
    } else {
        None
    };
    let mut subjects: Vec<_> = closes
        .iter()
        .flat_map(|close| {
            std::iter::once(close.attested_by).chain(close.amendments.iter().map(|a| a.actor))
        })
        .collect();
    subjects.sort_unstable();
    subjects.dedup();
    audit::read_record(
        &state,
        &p,
        AccessRecord {
            action: "attendance.closes_read",
            target_type: "attendance_month_close",
            target_id: q.month.clone(),
            subject_ids: &[],
            reader_subject: None,
            details: serde_json::json!({}),
        },
        &subjects,
    )
    .await?;
    let open = |checks: &[console_attendance_application::CloseCheckRead],
                key: &str|
     -> Result<i64, RestError> {
        checks
            .iter()
            .find(|check| check.key == key)
            .and_then(|check| check.note.as_deref())
            .and_then(|note| note.parse().ok())
            .ok_or_else(|| {
                RestError::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal",
                    "close checks are invalid",
                )
            })
    };
    // A covering organization close locks this branch but its receipt belongs to
    // the wider scope. A local reader sees only the branch's own counts.
    let checks = || preflight.iter().flat_map(|p| &p.checks);
    let closed = checks().any(|c| c.key == "not_already_closed" && !c.ok);
    // A month before the company started is not offered: it has nothing to close.
    let nothing = !closed && preflight.as_ref().is_some_and(|p| p.nothing_recorded);
    let items = if nothing {
        Vec::new()
    } else if let Some(preflight) = preflight {
        vec![MonthCloseItemDto {
            branch_scope: q
                .branch_id
                .map(|id| id.to_string())
                .unwrap_or_else(|| "org".into()),
            closed,
            close: None,
            open_exceptions: open(&preflight.checks, "open_exceptions")?,
            pending_leave: open(&preflight.checks, "pending_leave")?,
        }]
    } else {
        closes
            .into_iter()
            .map(|close| {
                let open_exceptions = open(&close.checks, "open_exceptions")?;
                let pending_leave = open(&close.checks, "pending_leave")?;
                Ok(MonthCloseItemDto {
                    branch_scope: close
                        .branch_id
                        .map(|id| id.to_string())
                        .unwrap_or_else(|| "org".into()),
                    closed: true,
                    close: Some(MonthCloseDto::from(close)),
                    open_exceptions,
                    pending_leave,
                })
            })
            .collect::<Result<Vec<_>, RestError>>()?
    };
    Ok(Json(MonthCloseBoardDto {
        month: q.month,
        items,
    }))
}

#[derive(Serialize)]
pub(crate) struct ClosePreflightDto {
    month: String,
    branch_scope: String,
    checks: Vec<CloseCheckDto>,
    can_close: bool,
    before_start: Vec<DaysBeforeStart>,
}
pub(crate) async fn close_preflight(
    State(state): State<AttendanceRestState>,
    headers: HeaderMap,
    Json(body): Json<CloseBody>,
) -> Result<Json<ClosePreflightDto>, RestError> {
    let p = principal(&state, &headers).await?;
    require_for_branch(&p, CLOSE, body.branch_scope)?;
    let input = CloseMonth {
        month: body.month,
        branch_scope: body.branch_scope,
        attest: false,
    };
    let v = state.store.close_checks(&scope(&p), &input).await;
    let v = v.map_err(RestError::store)?;
    let named: Vec<Uuid> = v
        .before_start
        .iter()
        .flat_map(|s| s.named.iter().map(|n| n.employee_id))
        .collect();
    if !named.is_empty() {
        audit::read_record(
            &state,
            &p,
            AccessRecord {
                action: "attendance.closes_read",
                target_type: "attendance_month_close",
                target_id: input.month,
                subject_ids: &named,
                reader_subject: None,
                details: serde_json::json!({}),
            },
            &[],
        )
        .await?;
    }
    let branch = v.branch_id.map(|id| id.to_string());
    Ok(Json(ClosePreflightDto {
        month: v.month.to_string(),
        branch_scope: branch.unwrap_or_else(|| "org".into()),
        checks: v.checks.into_iter().map(CloseCheckDto::from).collect(),
        can_close: v.can_close,
        before_start: v.before_start,
    }))
}
