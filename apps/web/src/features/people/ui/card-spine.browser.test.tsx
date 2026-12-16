// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { t } from "@console/i18n";
import { openBrowserTestPage, type Page } from "../../../lib/browser-test";
import { id } from "../../../../../../e2e/mock/fixtures";
import { moveDetail } from "../../../../../../e2e/mock/lifecycle-sheets";
import { mockRoute } from "../../../../../../e2e/mock/route";
import { openCardHarness } from "./card-page.browser-harness";

// The card of a person with no dated acts and one field correction, read with corrections released.
let card: Awaited<ReturnType<typeof openCardHarness>>;
let page: Page;
beforeAll(async () => {
  card = await openCardHarness("card-spine");
  page = card.page;
  await mockRoute(page, "get", "/api/v1/employees/{id}", { status: 200, json: moveDetail });
  await mockRoute(page, "get", "/api/v1/release-toggles", { status: 200, json: { enabled: ["hr-corrections"] } });
  // The corrections read answers well after the person's other reads, as an import's ledger can on a loaded server.
  await mockRoute(page, "get", "/api/v1/employees/{id}/corrections", async () => {
    await new Promise(done => setTimeout(done, 1_500));
    return { status: 200, json: { items: [{ id: id(9101), employee_id: moveDetail.employee.id, field: "phone", before: "010-1111-2222", after: "010-3333-4444", reason_code: "TYPO", actor_id: id(9102), review_required: false, recorded_at: "2026-03-02T01:00:00Z" }], next_cursor: null } };
  });
}, 120_000);
// The card's own re-read of the corrections may still be in its delay: close drops it rather than wait it out.
afterAll(() => card?.close());

test("a correction answered after the action history never moves the spine's foot: the card waits for both", async () => {
  await openBrowserTestPage(page, card.url("console"), page.getByRole("heading", { level: 1, name: moveDetail.employee.name }));
  const spine = page.getByRole("complementary", { name: t("empCard.spine.title"), exact: true });
  const foot = spine.getByRole("button", { name: t("empCard.spine.ledger"), exact: true });
  await element(foot).toBeVisible();
  const first = await foot.boundingBox();
  // The correction is drawn on the spine, above the foot.
  await element(spine.getByText("010-3333-4444")).toBeVisible({ timeout: 10_000 });
  expect(await foot.boundingBox()).toEqual(first);
});
