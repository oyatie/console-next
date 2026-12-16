// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { t } from "@console/i18n";
import { openBrowserTestPage, type Page } from "../../../lib/browser-test";
import { moveDetail } from "../../../../../../e2e/mock/lifecycle-sheets";
import { mockRoute } from "../../../../../../e2e/mock/route";
import { openCardHarness } from "./card-page.browser-harness";

// The card of a person a roster without employment types brought in: no employment profile, the phone kept on the person.
let card: Awaited<ReturnType<typeof openCardHarness>>;
let page: Page;
const sent: unknown[] = [];
beforeAll(async () => {
  card = await openCardHarness("card-phone");
  page = card.page;
  await mockRoute(page, "get", "/api/v1/employees/{id}", { status: 200, json: { ...moveDetail, employment: null, phone_e164: "010-••••-5678" } });
  await mockRoute(page, "patch", "/api/v1/employees/{id}", request => {
    sent.push(request.postDataJSON());
    return { status: 200, json: { employee_id: moveDetail.employee.id, updated_at: moveDetail.employee.updated_at, applied: ["phone"], review_required: false } };
  });
}, 120_000);
afterAll(() => card?.close());

test("a phone kept without an employment profile shows on the card and its quick edit sends the correction", async () => {
  await openBrowserTestPage(page, card.url("baseline"), page.getByRole("heading", { level: 1, name: moveDetail.employee.name }));
  const field = t("empCard.f.phone");
  await element(page.getByText("010-••••-5678", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: t("uiRecord.markOf", { field, mark: t("uiRecord.edit") }), exact: true }).click();
  const box = page.getByRole("textbox", { name: field, exact: true });
  await box.fill("010-1234-0002");
  await box.press("Enter");
  await element.poll(() => sent).toMatchObject([{ changes: { phone: "010-1234-0002" } }]);
  expect(sent).toHaveLength(1);
});
