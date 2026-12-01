use crate::directory::dto::VisibleDirectoryPerson;
use crate::directory::routes::list_visible_directory_people;
use axum::http::HeaderMap;
use console_identity_adapter_postgres::PgOrgStore;
use console_identity_application::TenantFactsRead;
use console_platform_auth::JwtVerifier;
use console_platform_auth::PasskeyService;
use sqlx::PgPool;
use std::sync::Arc;

/// Whether an enrollment names the account for review work, asked only in a
/// tenant using evaluation and of a caller its review door admits.
pub type EnrollmentProbe = fn(
    PgPool,
    console_kernel_core::OrgId,
    console_kernel_core::UserId,
) -> std::pin::Pin<
    Box<dyn std::future::Future<Output = Result<bool, console_kernel_core::KernelError>> + Send>,
>;

#[derive(Clone)]
pub struct IdentityRestState {
    pub(crate) evidence_access: fn(&console_platform_authz::Principal) -> (bool, bool, bool),
    pub(crate) compliance_access: fn(&console_platform_authz::Principal) -> (bool, bool),
    pub(crate) integrity_access: fn(&console_platform_authz::Principal) -> (bool, bool),
    pub(crate) evaluation_tasks: fn(&console_platform_authz::Principal) -> bool,
    pub(crate) evaluation_enrolled: EnrollmentProbe,
    pub(crate) evaluation_cycles: fn(&console_platform_authz::Principal) -> (bool, bool),
    pub(crate) calendar_access: fn(&console_platform_authz::Principal) -> bool,
    pub(crate) consulting_access: fn(&console_platform_authz::Principal) -> (bool, bool),
    pub(crate) benefit_access: fn(&console_platform_authz::Principal) -> (bool, bool),
    pub(crate) ledger_access: fn(&console_platform_authz::Principal) -> bool,
    pub(crate) mail_served: bool,
    pub(crate) notification_center_served: bool,
    pub(crate) documents_served: bool,
    pub(crate) reporting_served: bool,
    pub(crate) work_orders_served: bool,
    pub(crate) equipment_served: (bool, bool),
    pub(crate) sales_served: bool,
    pub(crate) inspections_served: bool,
    pub(crate) support_desk_served: bool,
    pub(crate) support_staff: fn(&console_platform_authz::Principal) -> bool,
    pub(crate) polls_served: bool,
    pub(crate) notices_served: bool,
    pub(crate) projection_available: fn(&console_platform_authz::Principal) -> bool,
    pub(crate) store: PgOrgStore,
    pub(crate) tenant_facts: Arc<dyn TenantFactsRead>,
    pub(crate) jwt_verifier: Option<JwtVerifier>,
    pub(crate) passkey_step_up: Option<PasskeyService>,
}

impl IdentityRestState {
    #[must_use]
    pub fn with_reporting_served(mut self, served: bool) -> Self {
        self.reporting_served = served;
        self
    }

    #[must_use]
    pub fn new(
        store: PgOrgStore,
        jwt_verifier: Option<JwtVerifier>,
        tenant_facts: impl TenantFactsRead + 'static,
    ) -> Self {
        Self {
            evaluation_tasks: |_| false,
            evaluation_enrolled: |_, _, _| Box::pin(async { Ok(false) }),
            evaluation_cycles: |_| (false, false),
            calendar_access: |_| false,
            consulting_access: |_| (false, false),
            benefit_access: |_| (false, false),
            ledger_access: |_| false,
            mail_served: false,
            notification_center_served: false,
            documents_served: false,
            reporting_served: false,
            work_orders_served: false,
            equipment_served: (false, false),
            sales_served: false,
            inspections_served: false,
            support_desk_served: false,
            support_staff: |_| false,
            polls_served: false,
            notices_served: false,
            projection_available: |_| false,
            evidence_access: |_| (false, false, false),
            compliance_access: |_| (false, false),
            integrity_access: |_| (false, false),
            store,
            tenant_facts: Arc::new(tenant_facts),
            jwt_verifier,
            passkey_step_up: None,
        }
    }

    #[must_use]
    pub fn with_passkey_step_up(mut self, passkey_step_up: Option<PasskeyService>) -> Self {
        self.passkey_step_up = passkey_step_up;
        self
    }

    #[must_use]
    pub fn with_support_desk(
        mut self,
        staff: fn(&console_platform_authz::Principal) -> bool,
    ) -> Self {
        self.support_desk_served = true;
        self.support_staff = staff;
        self
    }

    #[must_use]
    pub fn with_polls_served(mut self, served: bool) -> Self {
        self.polls_served = served;
        self
    }

    #[must_use]
    pub fn with_notices_served(mut self, served: bool) -> Self {
        self.notices_served = served;
        self
    }

    #[must_use]
    pub fn with_inspections_served(mut self, served: bool) -> Self {
        self.inspections_served = served;
        self
    }

    #[must_use]
    pub fn with_work_orders_served(mut self, served: bool) -> Self {
        self.work_orders_served = served;
        self
    }
    #[must_use]
    pub fn with_equipment_served(mut self, registry: bool, rentals: bool) -> Self {
        self.equipment_served = (registry, rentals);
        self
    }

    #[must_use]
    pub fn with_sales_served(mut self, served: bool) -> Self {
        self.sales_served = served;
        self
    }

    #[must_use]
    pub fn with_mail_served(mut self, served: bool) -> Self {
        self.mail_served = served;
        self
    }

    #[must_use]
    pub fn with_notification_center_served(mut self, served: bool) -> Self {
        self.notification_center_served = served;
        self
    }

    #[must_use]
    pub fn with_documents_served(mut self, served: bool) -> Self {
        self.documents_served = served;
        self
    }

    #[must_use]
    pub fn with_projection_access(
        mut self,
        projection_available: fn(&console_platform_authz::Principal) -> bool,
    ) -> Self {
        self.projection_available = projection_available;
        self
    }

    #[must_use]
    pub fn with_integrity_access(
        mut self,
        access: fn(&console_platform_authz::Principal) -> (bool, bool),
    ) -> Self {
        self.integrity_access = access;
        self
    }

    #[must_use]
    pub fn with_evaluation_tasks(
        mut self,
        access: fn(&console_platform_authz::Principal) -> bool,
        enrolled: EnrollmentProbe,
    ) -> Self {
        self.evaluation_tasks = access;
        self.evaluation_enrolled = enrolled;
        self
    }

    #[must_use]
    pub fn with_evidence_access(
        mut self,
        access: fn(&console_platform_authz::Principal) -> (bool, bool, bool),
    ) -> Self {
        self.evidence_access = access;
        self
    }

    #[must_use]
    pub fn with_compliance_access(
        mut self,
        access: fn(&console_platform_authz::Principal) -> (bool, bool),
    ) -> Self {
        self.compliance_access = access;
        self
    }

    pub fn with_calendar_access(
        mut self,
        access: fn(&console_platform_authz::Principal) -> bool,
    ) -> Self {
        self.calendar_access = access;
        self
    }

    #[must_use]
    pub fn with_evaluation_cycles(
        mut self,
        access: fn(&console_platform_authz::Principal) -> (bool, bool),
    ) -> Self {
        self.evaluation_cycles = access;
        self
    }

    #[must_use]
    pub fn with_consulting_access(
        mut self,
        access: fn(&console_platform_authz::Principal) -> (bool, bool),
    ) -> Self {
        self.consulting_access = access;
        self
    }

    pub fn with_benefit_access(
        mut self,
        access: fn(&console_platform_authz::Principal) -> (bool, bool),
    ) -> Self {
        self.benefit_access = access;
        self
    }

    #[must_use]
    pub fn with_ledger_access(
        mut self,
        access: fn(&console_platform_authz::Principal) -> bool,
    ) -> Self {
        self.ledger_access = access;
        self
    }

    pub(crate) fn pool(&self) -> &PgPool {
        self.store.pool()
    }

    /// SSR composition helper: the same `EmployeeDirectoryRead` listing as
    /// GET `/directory/people`, or an empty vec (omit) when the caller is
    /// unauthenticated, unauthorized, or the listing fails.
    pub async fn visible_directory_people(
        &self,
        headers: &HeaderMap,
    ) -> Vec<VisibleDirectoryPerson> {
        list_visible_directory_people(self, headers)
            .await
            .unwrap_or_default()
    }
}
