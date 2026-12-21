// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { commitLabel } from "../apps/web/src/ui/composer/actions";
import { expectAccessible } from "./a11y";
import { clearShifts } from "./stability";
import { bearerOf } from "./helpers/api";
import { importRows } from "./helpers/roster-import";
import { go, registerEmployee } from "./flows";
import { SETUP_DEPARTMENT, tenantInSetup } from "./setup-flows";

test.beforeAll(() => loadCatalog("ko"));

// Cleaning a roster during migration: in setup, picked people's registrations go at once. After the picks it is two
// clicks, the action and the dialog's one destructive button (it destroys personal data, so it is confirmed once).
test("in setup, three picked people have their registrations cancelled at once and the roster's receipt says so", { tag: ["@first-run", "@hr"] }, async ({ browser }) => {
  const { admin } = await tenantInSetup(browser, "bulkcancel", "Bulk Cancel Example", false, "Bulk Cancel Workplace", "none");
  const picked = ["Cancel First", "Cancel Second", "Cancel Third"];
  for (const [i, name] of [...picked, "Stays Here"].entries()) await registerEmployee(admin, { name, number: `BK-00${i + 1}`, hired: "2024-03-04", unit: SETUP_DEPARTMENT });
  await go(admin, "/people");

  for (const name of picked) await admin.getByRole("row", { name: new RegExp(name) }).locator("label", { has: admin.getByRole("checkbox") }).click();
  await admin.getByRole("button", { name: t("crud.bulkCancel.open", { count: 3 }), exact: true }).click();
  const dialog = admin.getByRole("dialog", { name: t("crud.bulkCancel.title", { count: 3 }), exact: true });
  await expect(dialog).toContainText(t("crud.bulkCancel.consequence", { count: 3 }));
  await expectAccessible(admin, "bulk registration cancel dialog");
  const sent = admin.waitForResponse((r) => new URL(r.url()).pathname === "/api/v1/employees/setup-deletes" && r.request().method() === "POST");
  await dialog.getByRole("button", { name: commitLabel({ kind: "registration", mode: "cancel", count: 3 }), exact: true }).click();
  const answer = await sent;
  expect(answer.status()).toBe(202);
  expect((await answer.json() as { total: number }).total).toBe(3);

  await expect(dialog).toBeHidden();
  await expect(admin.getByRole("status").filter({ hasText: t("crud.bulkCancel.done", { ok: 3, refused: 0 }) })).toBeVisible();
  for (const name of picked) await expect(admin.getByRole("row", { name: new RegExp(name) })).toHaveCount(0);
  await expect(admin.getByRole("row", { name: /Stays Here/ })).toHaveCount(1);
  await expectAccessible(admin, "roster after a bulk registration cancel");
});

// The owner's roster, more people than one request ever took: select-all sends the filter itself in one request, the
// server cancels everyone as a background job in batches of its own size, and the roster follows the job to one
// receipt, also after leaving the roster and coming back.
test("in setup, select-all cancels 1,029 registrations as one background job with one receipt", { tag: ["@hr"] }, async ({ browser }) => {
  test.setTimeout(600_000);
  const { admin } = await tenantInSetup(browser, "bulkcancelall", "Bulk Cancel All Example", false, "Bulk Cancel All Workplace", "none");
  // The bearer is the one the page sends: read one from a page load before the first call. Not the roster's: its empty
  // first-run view would turn into the full roster, stats band and all, when the seeded people arrive.
  const bearer = bearerOf(admin);
  await go(admin, "/account");
  await expect.poll(bearer, { timeout: 15_000 }).not.toBe("");
  // The roster comes in as an import, as the owner's does: one apply per batch, not a request per person.
  const total = 1029;
  const rows = Array.from({ length: total }, (_, i) => [`BC-${String(i + 1).padStart(4, "0")}`, `Synthetic Person ${i + 1}`, SETUP_DEPARTMENT, "Staff", "2024-03-04"]);
  await importRows(admin, bearer(), "Bulk Cancel All Example", rows);
  // The people arrived through the API, behind the page: the navigation's checklist read gives the menu the next setup
  // step's destination, once. What the screen does from here is measured.
  const checklist = admin.waitForResponse((r) => new URL(r.url()).pathname === "/api/v1/onboarding/checklist");
  await go(admin, "/people");
  await checklist;
  // The roster's own grid (other open tabs stay mounted, hidden, with grids of their own) and its header's checkbox.
  const pickAll = admin.getByRole("grid", { name: t("people.table"), exact: true }).filter({ visible: true })
    .getByRole("row").first().locator("label", { has: admin.getByRole("checkbox") });
  await expect(pickAll).toBeVisible();
  await admin.waitForTimeout(500);
  await admin.evaluate(clearShifts);
  await pickAll.click();
  const all = admin.getByRole("button", { name: t("uiLongTable.selection.selectAll", { total, unit: "person" }), exact: true });
  const everyone = admin.getByRole("button", { name: t("crud.bulkCancel.open", { count: total }), exact: true });
  await expect(all.or(everyone).first()).toBeVisible();
  if (!await everyone.isVisible()) await all.click();
  await expect(everyone).toBeEnabled();
  // Each submit's answer (the transport re-wraps the request, so its body is not observable; the job it made is).
  const submits: Promise<{ status: number; job: { id?: string; total?: number } }>[] = [];
  admin.on("response", (r) => {
    if (new URL(r.url()).pathname === "/api/v1/employees/setup-deletes" && r.request().method() === "POST") {
      submits.push(r.json().then((job: { id?: string; total?: number }) => ({ status: r.status(), job }), () => ({ status: r.status(), job: {} })));
    }
  });
  await admin.getByRole("button", { name: t("crud.bulkCancel.open", { count: total }), exact: true }).click();
  const dialog = admin.getByRole("dialog", { name: t("crud.bulkCancel.title", { count: total }), exact: true });
  await expect(dialog).toContainText(t("crud.bulkCancel.consequence", { count: total }));
  await expectAccessible(admin, "select-all bulk registration cancel dialog");
  await dialog.getByRole("button", { name: commitLabel({ kind: "registration", mode: "cancel", count: total }), exact: true }).click();
  await expect(dialog).toBeHidden({ timeout: 30_000 });
  // One request, carrying the filter bound to the count the dialog showed, answered at once with the job of everyone.
  expect(submits).toHaveLength(1);
  expect(await submits[0]).toMatchObject({ status: 202, job: { total } });
  // Leaving the roster while the job runs and coming back: the roster finds the job again and follows it to its receipt.
  await go(admin, "/account");
  await go(admin, "/people");
  await expect(admin.getByRole("status").filter({ hasText: t("crud.bulkCancel.done", { ok: total, refused: 0 }) })).toBeVisible({ timeout: 300_000 });
  expect(submits).toHaveLength(1);
  // Each batch's live event takes its people off the roster while the job runs: that is the data changing, not the
  // layout. The settled roster, receipt shown and everyone gone, is what holds still.
  await expect(admin.getByText(/^Synthetic Person \d+$/)).toHaveCount(0, { timeout: 60_000 });
  await admin.evaluate(clearShifts);
  await expectAccessible(admin, "roster after a select-all registration cancel");
  // The job's own clock, from its start to its end, for the cost of one person on this host.
  const { job } = await submits[0]!;
  const read = await admin.request.get(`/api/v1/employees/bulk-jobs/${job.id}`, { headers: { authorization: bearer() } });
  expect(read.ok()).toBe(true);
  const { started_at, finished_at } = (await read.json()) as { started_at: string; finished_at: string };
  console.log(`BULK_CANCEL_TIMING people=${total} per_person_ms=${((Date.parse(finished_at) - Date.parse(started_at)) / total).toFixed(1)}`);
});
