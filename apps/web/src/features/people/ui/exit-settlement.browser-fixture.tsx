// SPDX-License-Identifier: LicenseRef-Proprietary
import type { Page } from "@playwright/test";
import { dropRoutes } from "../../../lib/browser-test";

export const settled = { insurance_loss_payload: {}, approval_payload: {}, generated_at: "2026-10-14T00:00:00Z", certification_status: "UNCERTIFIED_DRAFT" };
export const wages = { average_wage_period_start: "2026-07-13", average_wage_period_end: "2026-10-12", average_wage_calendar_days: 92, average_wage_total_won: 9_200_000, monthly_ordinary_wage_won: 3_000_000 };
export const exitCase = (status: string, settlement_package: object) => ({
  id: "settle-case", employee_id: "settle-person", employee_name: "Synthetic Person", effective_exit_date: "2026-10-13", exit_event_state: "APPLIED", status, settlement_package,
  next_actions: [{ key: "prepare_settlement" }],
});

export const theirs = { ...wages, average_wage_total_won: 11_000_000, monthly_ordinary_wage_won: 3_300_000 };
export const later = { generated_at: "2026-10-14T00:05:00Z", generated_by: "colleague", generated_by_name: "Colleague" };
export const drafted = (more: object = {}) => exitCase("APPROVAL_DRAFTED", { id: "package", status: "APPROVAL_DRAFTED", ...settled, missing_source_fields: [], service_days: 731, statutory_basis: {}, severance_pay_won: 4_567_890, ...wages, ...more });
export const corrected = drafted({ ...theirs, ...later, severance_pay_won: 5_678_901 });
export const conflict = { status: 409, json: { error: { code: "settlement_changed", message: "server words" } } };

/** Serves the case read from `now()` and answers each draft or submit with `answer`, recording what was sent. */
export async function serve(page: Page, now: () => object | Promise<object>, answer: (body: { submit: boolean; settlement_input?: object }) => { status?: number; json: object }) {
  await dropRoutes(page);
  const sent: object[] = [];
  await page.route("**/api/v1/hr/exit-cases/settle-case", async route => route.fulfill({ json: await now() }));
  await page.route("**/api/v1/hr/exit-cases/settle-case/approval-draft", route => {
    const body = route.request().postDataJSON();
    sent.push(body);
    return route.fulfill(answer(body));
  });
  return sent;
}
