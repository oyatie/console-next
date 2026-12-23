// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, type Page } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { commitLabel } from "../apps/web/src/ui/composer/actions";
import { expectAccessible } from "./a11y";
import { clearShifts, dropRowShifts } from "./stability";
import { bearerOf } from "./helpers/api";
import { importRows } from "./helpers/roster-import";
import { go, registerEmployee } from "./flows";
import { SETUP_DEPARTMENT, tenantInSetup } from "./setup-flows";

test.beforeAll(() => loadCatalog("ko"));

/**
 * From the first press on, samples the roster's head and filter bar every frame: the title, the find field and the head's
 * links hold still while the job's batches take rows out of the grid below them (the rows leaving are the data
 * changing; these moving would be the layout). `headMoves` ends the sampling and returns what it watched, how much of
 * it is still on the page (a head redrawn or dropped would leave the sampler blind) and what moved.
 */
const watchHead = (page: Page) => page.evaluate(() => {
  const watched = [...document.querySelectorAll<HTMLElement>('main h1, main [data-list-find] input, main a[href="/people/new"], main a[href="/people/import"][aria-label], main a[href="/people/data-health"][aria-label]')]
    // A job that ended before the return leaves an empty list; its own way to register is not the head's.
    .filter((el) => el.checkVisibility() && !el.closest(".state__actions"));
  const at = watched.map((el) => el.getBoundingClientRect());
  const moved = new Set<string>();
  let on = true;
  const sample = () => {
    if (!on) return;
    watched.forEach((el, i) => {
      const now = el.getBoundingClientRect();
      const by = Math.max(Math.abs(now.x - at[i]!.x), Math.abs(now.y - at[i]!.y));
      if (el.isConnected && by >= 8) moved.add(`${el.tagName.toLowerCase()} ${el.getAttribute("aria-label") ?? el.textContent?.trim().slice(0, 30) ?? ""}`);
    });
    requestAnimationFrame(sample);
  };
  requestAnimationFrame(sample);
  (window as unknown as { __head: () => HeadMoves }).__head = () =>
    ((on = false), { watched: watched.length, connected: watched.filter((el) => el.isConnected).length, moved: [...moved] });
});
type HeadMoves = { watched: number; connected: number; moved: string[] };
/** The title, the find field and the head's three links (register, and the labelled import and data health tools). */
const HEAD_CONTROLS = 5;
const headMoves = (page: Page) => page.evaluate(() => (window as unknown as { __head: () => HeadMoves }).__head());

// Cleaning a roster during migration: in setup, picked people's registrations go at once. After the picks it is two
// clicks, the action and the dialog's one destructive button (it destroys personal data, so it is confirmed once).
test("in setup, three picked people have their registrations cancelled at once and the roster's receipt says so", { tag: ["@first-run", "@hr"] }, async ({ browser }) => {
  const { admin } = await tenantInSetup(browser, "bulkcancel", "Bulk Cancel Example", false, "Bulk Cancel Workplace", "none");
  const picked = ["Cancel First", "Cancel Second", "Cancel Third"];
  for (const [i, name] of [...picked, "Stays Here"].entries()) await registerEmployee(admin, { name, number: `BK-00${i + 1}`, hired: "2024-03-04", unit: SETUP_DEPARTMENT });
  await go(admin, "/people");

  await watchHead(admin);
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
  // Every shift since the dialog's own check is measured, the job's line and the list included. The list stays in view
  // while the job runs, so its rows close up as the cancelled ones leave: the data changing, the only shifts set aside.
  // A frame of rows closing up can fill a shift's five reported sources, so the head is also sampled every frame.
  expect(await headMoves(admin), "roster head while three registrations were cancelled").toEqual({ watched: HEAD_CONTROLS, connected: HEAD_CONTROLS, moved: [] });
  await admin.evaluate(dropRowShifts);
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
  await watchHead(admin);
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
  expect(await headMoves(admin), "roster head between the first press and leaving").toEqual({ watched: HEAD_CONTROLS, connected: HEAD_CONTROLS, moved: [] });
  // Leaving the roster while the job runs and coming back: the roster finds the job again and follows it to its receipt.
  await go(admin, "/account");
  // The job's own read answers well after the list: its line and receipt still move nothing.
  await admin.route("**/api/v1/employees/bulk-jobs?*", async (r) => { await new Promise((done) => setTimeout(done, 1_500)); await r.continue().catch(() => {}); });
  await go(admin, "/people");
  await watchHead(admin);
  await expect(admin.getByRole("status").filter({ hasText: t("crud.bulkCancel.done", { ok: total, refused: 0 }) })).toBeVisible({ timeout: 300_000 });
  expect(submits).toHaveLength(1);
  // Each batch's live event takes its people off the roster while the job runs: the rows closing up are the data
  // changing, the only shifts set aside. Everything else since the first press is measured, the job's line, its
  // receipt and the list itself included.
  await expect(admin.getByText(/^Synthetic Person \d+$/)).toHaveCount(0, { timeout: 60_000 });
  // A frame of rows closing up can fill a shift's five reported sources, so the head is also sampled every frame.
  expect(await headMoves(admin), "roster head while the job emptied the roster").toEqual({ watched: HEAD_CONTROLS, connected: HEAD_CONTROLS, moved: [] });
  await admin.evaluate(dropRowShifts);
  await expectAccessible(admin, "roster after a select-all registration cancel");
  // The job's own clock, from its start to its end, for the cost of one person on this host.
  const { job } = await submits[0]!;
  const read = await admin.request.get(`/api/v1/employees/bulk-jobs/${job.id}`, { headers: { authorization: bearer() } });
  expect(read.ok()).toBe(true);
  const { started_at, finished_at } = (await read.json()) as { started_at: string; finished_at: string };
  console.log(`BULK_CANCEL_TIMING people=${total} per_person_ms=${((Date.parse(finished_at) - Date.parse(started_at)) / total).toFixed(1)}`);
});
