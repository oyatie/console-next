// SPDX-License-Identifier: LicenseRef-Proprietary
//! Contracts recorded without a wage, for whoever may set it.
use console_action_inbox_application::{
    ActionInboxLink, ActionInboxSourceItem, ActionInboxSourcePage, ActionInboxSourceQuery,
    page_source_items,
};
use console_hr_adapter_postgres::HrService;
use console_hr_adapter_postgres::contract::PayStep;
use console_kernel_core::KernelError;
use console_platform_authz::Principal;

pub(crate) async fn page(
    pool: &sqlx::PgPool,
    principal: &Principal,
    query: ActionInboxSourceQuery,
) -> Result<ActionInboxSourcePage, KernelError> {
    let rows = HrService::new(pool.clone())
        .contracts_without_a_wage(principal.clone())
        .await
        .map_err(|error| super::super::source_failure("hr_contract_pay", error.message))?;
    let items: Vec<_> = rows
        .into_iter()
        .filter(|row| row.created_at <= query.as_of)
        .map(|row| ActionInboxSourceItem {
            id: format!("hr_contract_pay:{}", row.contract_id),
            kind: "contract_pay".into(),
            title: row.name,
            created_at: row.created_at,
            links: vec![ActionInboxLink {
                kind: match row.step {
                    PayStep::Contract => "employee",
                    PayStep::Payroll => "payroll_employee",
                    PayStep::GiveRight => "access_grants",
                }
                .into(),
                id: row.employee_id.to_string(),
                label: None,
            }],
            who: None,
            due: None,
            due_basis: None,
            submitted: None,
            context: None,
            ref_code: String::new(),
            site: None,
        })
        .collect();
    let total = items.len();
    let (items, has_more) = page_source_items(items, &query);
    Ok(ActionInboxSourcePage {
        items,
        total,
        total_is_exact: true,
        has_more,
    })
}
