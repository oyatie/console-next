// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use console_kernel_core::{NoticeId, OrgId};

pub use console_notifications_domain::NOTICE_CATEGORY;

pub struct PublicationAlerts<'a> {
    pub org: OrgId,
    pub notice: NoticeId,
    pub publisher: UserId,
    pub title: &'a str,
    pub recipients: &'a [uuid::Uuid],
    pub trace: TraceContext,
    pub occurred_at: Timestamp,
}

pub type PublicationResult = (Vec<NotificationCreatedNotification>, Vec<AuditEvent>);
pub type PublicationFuture<'a> =
    Pin<Box<dyn Future<Output = Result<PublicationResult, KernelError>> + Send + 'a>>;

/// Persists the snapshotted recipients' alerts inside the caller's unit of work.
pub trait PublicationSink<Transaction>: NotificationSink {
    fn insert_publication_alerts<'a>(
        &self,
        transaction: &'a mut Transaction,
        publication: PublicationAlerts<'a>,
    ) -> PublicationFuture<'a>;
}
