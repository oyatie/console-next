// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

pub(super) async fn lock_ticket_tx(
    tx: &mut Transaction<'_, Postgres>,
    ticket_id: SupportTicketId,
) -> Result<LockedTicket, PgSupportError> {
    let row = sqlx::query(
        r#"
        SELECT branch_id, origin, status, requester_user_id, assignee_user_id,
               resolved_at, closed_at, site_id, customer_id, work_order_id
        FROM support_tickets
        WHERE id = $1
        FOR UPDATE
        "#,
    )
    .bind(*ticket_id.as_uuid())
    .fetch_one(tx.as_mut())
    .await?;

    if sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM support_disposition_receipts WHERE ticket_id=$1 AND disposition='SUPPORT_REDACT_CONTENT')")
        .bind(ticket_id.as_uuid()).fetch_one(tx.as_mut()).await? {
        return Err(KernelError::conflict("the ticket content has been disposed of").into());
    }
    let origin_raw: String = row.try_get("origin")?;
    let status_raw: String = row.try_get("status")?;
    Ok(LockedTicket {
        branch_id: row
            .try_get::<Option<uuid::Uuid>, _>("branch_id")?
            .map(BranchId::from_uuid),
        origin: TicketOrigin::from_db_str(&origin_raw)?,
        status: TicketStatus::from_db_str(&status_raw)?,
        requester_user_id: row
            .try_get::<Option<uuid::Uuid>, _>("requester_user_id")?
            .map(UserId::from_uuid),
        assignee_user_id: row
            .try_get::<Option<uuid::Uuid>, _>("assignee_user_id")?
            .map(UserId::from_uuid),
        resolved_at: row.try_get("resolved_at")?,
        closed_at: row.try_get("closed_at")?,
        site_id: row
            .try_get::<Option<uuid::Uuid>, _>("site_id")?
            .map(SiteId::from_uuid),
        customer_id: row
            .try_get::<Option<uuid::Uuid>, _>("customer_id")?
            .map(CustomerId::from_uuid),
        work_order_id: row
            .try_get::<Option<uuid::Uuid>, _>("work_order_id")?
            .map(WorkOrderId::from_uuid),
    })
}
