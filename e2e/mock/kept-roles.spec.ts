// SPDX-License-Identifier: LicenseRef-Proprietary
// Somebody left one job and works on in another: whoever administers access goes from their inbox to that person and
// keeps the roles from before with one press.
import { expect, test } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { AT, inbox } from "./fixtures";
import { mockRoute } from "./route";
import { accessScreens, mockAccessScreen } from "../states/access";
import { expectAxe, fits } from "../a11y";

test.beforeAll(() => loadCatalog("ko"));

for (const width of [1440, 390]) test(`the roles from before a job ended are kept from the inbox line, at ${width}px`, async ({ page }) => {
  await page.setViewportSize({ width, height: 900 });
  const { accounts } = await mockAccessScreen(page, accessScreens[0], "populated");
  const person = accounts[0]!;
  const job = { company: "First Co", last_day: "2026-11-30" };
  let kept = 0;
  const line = { ...inbox(1).items[0]!, id: `former_job_roles:${person.id}`, kind: "former_job_roles" as const, title: person.display_name, site: job.company,
    links: [{ kind: "account_access", id: person.id }] };
  await mockRoute(page, "get", "/api/v1/me/action-inbox", () => ({ status: 200, json: kept ? inbox(0) : { ...inbox(1), items: [line] } }));
  await mockRoute(page, "get", "/api/v1/access/accounts/{accountId}/effective", () => ({ status: 200, json: {
    account_id: person.id, is_ops: false, phase: "OPERATING" as const, as_of: AT, entries: [], ...(!kept && { former_job: job }),
  } }));
  await mockRoute(page, "post", "/api/v1/access/accounts/{accountId}/keep-roles", () => (kept++, { status: 200, json: { account_id: person.id, as_of: AT } }));

  await page.goto(`/inbox?sel=${encodeURIComponent(line.id)}`);
  await expect(page.getByText(t("home.inbox.formerJobRoles"), { exact: true }).filter({ visible: true }).first()).toBeVisible();
  await page.locator(`a[href="/access/people/${person.id}"]`).last().click();
  const main = page.getByRole("main");
  const question = main.getByText(t("access.former.check", { company: job.company, date: fmtDate(job.last_day, { style: "iso" }) }), { exact: true });
  await expect(question).toBeVisible();
  await fits(page, "person access");
  await expectAxe(page, `person access ${width}`);
  await main.getByRole("button", { name: t("access.former.keep"), exact: true }).click();
  await expect(main.getByText(t("access.former.kept"), { exact: true })).toBeVisible();
  await expect(question).toHaveCount(0);
  expect(kept).toBe(1);
});
