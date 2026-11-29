// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

pub(super) async fn list_polls(
    State(state): State<CollaborationState>,
    Extension(principal): Extension<Principal>,
    Query(query): Query<PollQuery>,
) -> Result<Json<PollListResponse>, CollaborationError> {
    authorize_collaboration_member(&principal)?;
    let status = query.status.unwrap_or(PollStatus::Open);
    let limit = normalize_limit(query.limit);
    let offset = query.offset.unwrap_or(0);
    if offset < 0 {
        return Err(CollaborationError::validation("offset must be nonnegative"));
    }
    let org = principal.org_id;
    let user_ref = principal.user_id.as_uuid().to_string();
    let user_id = *principal.user_id.as_uuid();
    let (branch_all, branch_refs) = audience_branch_binds(&principal);
    let audience = scope_visibility_sql(
        "p.target_scope_type",
        "p.target_scope_ref",
        "p.created_by",
        "$2",
        "$3",
        "$5",
        "$6",
    );
    let sql = format!(
        "SELECT p.id, p.target_scope_type, p.target_scope_ref, p.title, p.question, \
                p.status, p.anonymity, p.allow_multiple, p.closes_at, \
                p.object_type, p.object_id, p.created_by, p.created_at, p.updated_at, \
                COALESCE(( \
                    SELECT jsonb_agg( \
                        jsonb_build_object( \
                            'id', o.id, \
                            'label', o.label, \
                            'position', o.position, \
                            'vote_count', COALESCE(( \
                                SELECT COUNT(*) \
                                FROM collaboration_poll_votes v \
                                WHERE v.poll_id = p.id \
                                  AND v.org_id = p.org_id \
                                  AND o.id = ANY(v.selected_option_ids) \
                            ), 0) \
                        ) \
                        ORDER BY o.position \
                    ) \
                    FROM collaboration_poll_options o \
                    WHERE o.poll_id = p.id \
                      AND o.org_id = p.org_id AND o.revision = p.option_revision \
                ), '[]'::jsonb) AS options, \
                COALESCE(( \
                    SELECT COUNT(*) \
                    FROM collaboration_poll_votes v \
                    WHERE v.poll_id = p.id \
                      AND v.org_id = p.org_id \
                ), 0) AS vote_count, \
                ( \
                    SELECT v.selected_option_ids \
                    FROM collaboration_poll_votes v \
                    WHERE v.poll_id = p.id \
                      AND v.org_id = p.org_id \
                      AND v.voter_id = $3 \
                ) AS my_selected_option_ids \
         FROM collaboration_polls p \
         WHERE p.status = $1 \
           AND (p.status <> 'DRAFT' OR p.created_by = $3) AND {audience} \
         ORDER BY p.created_at DESC, p.id DESC \
         LIMIT $4 OFFSET $7"
    );
    let mut items: Vec<PollResponse> =
        with_org_conn::<_, _, CollaborationError>(&state.pool, org, move |tx| {
            Box::pin(async move {
                let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
                    .bind(status.as_db())
                    .bind(user_ref)
                    .bind(user_id)
                    .bind(limit + 1)
                    .bind(branch_all)
                    .bind(&branch_refs)
                    .bind(offset)
                    .fetch_all(tx.as_mut())
                    .await?;
                rows.into_iter().map(poll_from_row).collect()
            })
        })
        .await?;
    record_collaboration_request("poll_list", "success");
    let next_offset = if i64::try_from(items.len()).unwrap_or(i64::MAX) > limit {
        items.pop();
        Some(offset.saturating_add(limit))
    } else {
        None
    };
    Ok(Json(PollListResponse { items, next_offset }))
}
