// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { commitLabel } from "../apps/web/src/ui/composer/actions";
import { SETUP_DELETES_PER_REQUEST } from "../apps/web/src/features/people/api/bulk-cancel";
import { expectAccessible } from "./a11y";
import { clearShifts } from "./stability";
import { apiOf, bearerOf } from "./helpers/api";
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
  expect(answer.status()).toBe(200);
  const { results } = await answer.json() as { results: { ok: boolean }[] };
  expect(results.map((r) => r.ok)).toEqual([true, true, true]);

  await expect(dialog).toBeHidden();
  await expect(admin.getByRole("status").filter({ hasText: t("crud.bulkCancel.done", { ok: 3, refused: 0 }) })).toBeVisible();
  for (const name of picked) await expect(admin.getByRole("row", { name: new RegExp(name) })).toHaveCount(0);
  await expect(admin.getByRole("row", { name: /Stays Here/ })).toHaveCount(1);
  await expectAccessible(admin, "roster after a bulk registration cancel");
});

// The owner's roster, more people than one request takes: select-all takes the whole filter (two list pages), the
// people go in sequential requests of the server's size, and the roster shows one receipt for all of them.
test("in setup, select-all cancels 1,029 registrations in sequential requests with one receipt", { tag: ["@hr"] }, async ({ browser }) => {
  test.setTimeout(600_000);
  const { admin } = await tenantInSetup(browser, "bulkcancelall", "Bulk Cancel All Example", false, "Bulk Cancel All Workplace", "none");
  // The bearer is the one the page sends: read one from a page load before the first call. Not the roster's: its empty
  // first-run view would turn into the full roster, stats band and all, when the seeded people arrive.
  const bearer = bearerOf(admin);
  await go(admin, "/account");
  await expect.poll(bearer, { timeout: 15_000 }).not.toBe("");
  const api = apiOf(admin, bearer);
  const unit = ((await (await api("/org-units")).json()).items as { id: string; name: string }[]).find((u) => u.name === SETUP_DEPARTMENT)!;
  const entity = (await (await api("/legal-entities")).json()).items[0];
  const workplace = entity.workplaces[0];
  const total = 1029;
  // A few creates at a time: a wider burst outruns the server's small connection pool and is shed with 503.
  const burst = 4;
  for (let at = 0; at < total; at += burst) {
    await Promise.all(Array.from({ length: Math.min(burst, total - at) }, async (_, i) => {
      const created = await api("/employees", "POST", {
        name: `Synthetic Person ${at + i + 1}`, hire_date: "2024-03-04", org_unit_id: unit.id, idempotency_key: crypto.randomUUID(),
        legal_entity_id: entity.id, workplace_id: workplace.id, home_branch_id: workplace.default_branch_id,
      });
      expect(created.status(), await created.text()).toBe(201);
    }));
  }
  // The people arrived through the API, behind the page: the navigation's checklist read gives the menu the next setup
  // step's destination, once. What the screen does from here is measured.
  const checklist = admin.waitForResponse((r) => new URL(r.url()).pathname === "/api/v1/onboarding/checklist");
  await go(admin, "/people");
  await checklist;
  await expect(admin.getByRole("row").first()).toBeVisible();
  await admin.waitForTimeout(500);
  await admin.evaluate(clearShifts);
  await admin.getByRole("row").first().locator("label", { has: admin.getByRole("checkbox") }).click();
  await admin.getByRole("button", { name: t("uiLongTable.selection.selectAll", { total, unit: "person" }), exact: true }).click();
  // Each request's answer, by how many people it answered (the transport re-wraps the request, so its body is not observable).
  const answered: Promise<number>[] = [];
  admin.on("response", (r) => {
    if (new URL(r.url()).pathname === "/api/v1/employees/setup-deletes" && r.request().method() === "POST") {
      answered.push(r.json().then((body: { results?: unknown[] }) => body.results?.length ?? -r.status(), () => -r.status()));
    }
  });
  await admin.getByRole("button", { name: t("crud.bulkCancel.open", { count: total }), exact: true }).click();
  const dialog = admin.getByRole("dialog", { name: t("crud.bulkCancel.title", { count: total }), exact: true });
  await expect(dialog).toContainText(t("crud.bulkCancel.consequence", { count: total }));
  await expectAccessible(admin, "select-all bulk registration cancel dialog");
  await dialog.getByRole("button", { name: commitLabel({ kind: "registration", mode: "cancel", count: total }), exact: true }).click();
  await expect(dialog).toBeHidden({ timeout: 300_000 });
  await expect(admin.getByRole("status").filter({ hasText: t("crud.bulkCancel.done", { ok: total, refused: 0 }) })).toBeVisible();
  const sizes = await Promise.all(answered);
  expect(sizes).toHaveLength(Math.ceil(total / SETUP_DELETES_PER_REQUEST));
  expect(sizes.reduce((a, b) => a + b, 0)).toBe(total);
  await expectAccessible(admin, "roster after a select-all registration cancel");
});
