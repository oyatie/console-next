// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
pub(super) fn summary_from_row(
    row: &sqlx::postgres::PgRow,
) -> Result<TicketSummary, PgSupportError> {
    let origin_raw: String = row.try_get("origin")?;
    let category_raw: String = row.try_get("category")?;
    let priority_raw: String = row.try_get("priority")?;
    let status_raw: String = row.try_get("status")?;
    let branch_id = row
        .try_get::<Option<uuid::Uuid>, _>("branch_id")?
        .map(BranchId::from_uuid);
    let requester_user_id = row
        .try_get::<Option<uuid::Uuid>, _>("requester_user_id")?
        .map(UserId::from_uuid);
    let assignee_user_id = row
        .try_get::<Option<uuid::Uuid>, _>("assignee_user_id")?
        .map(UserId::from_uuid);
    Ok(TicketSummary {
        routing: console_support_application::TicketRouting {
            branch_id,
            requester_user_id,
            assignee_user_id,
        },
        id: SupportTicketId::from_uuid(row.try_get("id")?),
        branch_id,
        origin: TicketOrigin::from_db_str(&origin_raw)?,
        category: TicketCategory::from_db_str(&category_raw)?,
        priority: TicketPriority::from_db_str(&priority_raw)?,
        status: TicketStatus::from_db_str(&status_raw)?,
        title: row.try_get("title")?,
        requester_user_id,
        requester_name: row.try_get("requester_name")?,
        assignee_user_id,
        assignee_name: row.try_get("assignee_name")?,
        due_at: row.try_get("due_at")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
        resolved_at: row.try_get("resolved_at")?,
        closed_at: row.try_get("closed_at")?,
        site_id: row
            .try_get::<Option<uuid::Uuid>, _>("site_id")?
            .map(SiteId::from_uuid),
        site_name: row.try_get("site_name")?,
        customer_id: row
            .try_get::<Option<uuid::Uuid>, _>("customer_id")?
            .map(CustomerId::from_uuid),
        customer_name: row.try_get("customer_name")?,
        work_order_id: row
            .try_get::<Option<uuid::Uuid>, _>("work_order_id")?
            .map(WorkOrderId::from_uuid),
    })
}
