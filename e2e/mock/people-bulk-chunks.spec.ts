// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, type Page } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { BULK_EXIT_LIMIT, CHANGE_SET_MAX } from "../../apps/web/src/features/people/api/bulk-chunks";
import { LIFECYCLE_EVENT, label } from "../../apps/web/src/lib/labels";
import { commitLabel } from "../../apps/web/src/ui/composer/actions";
import { expectAxe, fits } from "../a11y";
import { test } from "../locale-fixture";
import { failure } from "./fixtures";
import { setupConsoleSaeonPeople } from "./people-saeon";
import { mockRoute } from "./route";
import { saeonFilterEmployees } from "./saeon";

test.beforeAll(() => loadCatalog("ko"));

/** The catalog's words for any count: the count's place matches a number, captured. */
const anyCount = (text: string) => new RegExp(text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&").replace("999,999", "([\\d,]+)"));

/** The roster's rows paged from the first person, as the server pages a read with no cursor. The shared fixture opens such
 *  a read part way down the list for its boards, so the read ahead would reach that list's end with fewer rows than the
 *  total and nothing more to read, and whether more rows remain at the click would hang on the read ahead's pace. */
const fromFirst = (url: string) => {
  const params = new URL(url).searchParams;
  if (!params.has("cursor")) params.set("cursor", "offset:0");
  return saeonFilterEmployees(params);
};

/** Selects everyone the roster's filter matches (more than one request of any bulk command takes) and returns how many. */
async function selectWholeFilter(page: Page) {
  await page.goto("/people");
  const main = page.getByRole("main");
  await expect(main.locator('[role="row"][data-row-id]').first()).toBeVisible();
  await main.getByRole("row").first().locator("label", { has: page.getByRole("checkbox") }).click();
  await page.getByRole("button", { name: anyCount(t("uiLongTable.selection.selectAll", { total: 999999, unit: "person" })) }).click();
  const selected = anyCount(t("uiLongTable.selection.all", { count: 999999, excluded: 0, unit: "person" }));
  const status = page.getByRole("status").filter({ hasText: selected });
  await expect(status).toBeVisible();
  const total = Number((await status.textContent())!.match(selected)![1]!.replaceAll(",", ""));
  // Two whole requests of the largest size any command sends, and more after them.
  expect(total).toBeGreaterThan(2 * Math.max(BULK_EXIT_LIMIT, CHANGE_SET_MAX));
  return total;
}

// The owner's roster refused a select-all of 1,029 people for any bulk command. Every command now takes the whole filter
// and sends it in requests of the size the client sizes for it (at most the server's cap); a request with no answer stops
// the rest until it is checked, and the check sends that same request again under its key before the people after it.
for (const width of [1440, 390] as const) test(`a bulk exit of the whole filter goes in requests of ${BULK_EXIT_LIMIT}, and one with no answer is checked under its key (${width}px)`, async ({ page }) => {
  const n = BULK_EXIT_LIMIT;
  await page.setViewportSize({ width, height: 900 });
  const fixture = await setupConsoleSaeonPeople(page, { canManage: true });
  await mockRoute(page, "get", "/api/v1/employees", (req) => ({ status: 200, json: fromFirst(req.url()) }));
  const sent: { size: number; key: string | undefined }[] = [];
  await mockRoute(page, "post", "/api/v1/hr/exit-cases/bulk", (req) => {
    const body = req.postDataJSON() as { items: { employee_id: string }[] };
    sent.push({ size: body.items.length, key: req.headers()["idempotency-key"] });
    if (sent.length === 2) return { status: 503, json: failure("unavailable") };
    return { status: 200, json: { results: body.items.map((item) => ({ employee_id: item.employee_id, ok: true })) } };
  });
  try {
    const total = await selectWholeFilter(page);
    await page.locator("#crud-roster-bulk-exit").click();
    const dialog = page.getByRole("dialog", { name: t("crud.bulkExit.title", { count: total }) });
    await expect(dialog).toBeVisible();
    await dialog.getByRole("textbox").first().fill("2026-11-30");
    await dialog.getByRole("textbox").last().fill("Batch resignation report");
    await page.locator("#crud-bulk-exit").click();

    const stopped = dialog.getByRole("alert").filter({ hasText: t("bulk.chunks.unknown", { done: n, unknown: n, unsent: total - 2 * n }) });
    await expect(stopped).toBeVisible();
    expect(sent.map((s) => s.size)).toEqual([n, n]);
    await fits(page, `bulk exit stopped part way ${width}`);
    await expectAxe(page, `bulk exit stopped part way ${width}`);

    await stopped.getByRole("button", { name: t("bulk.chunks.resume", { count: total - n }) }).click();
    await expect(dialog.getByRole("status").filter({ hasText: t("crud.bulkExit.done", { ok: total, refused: 0 }) })).toBeVisible();
    const sizes = Array.from({ length: Math.ceil((total - n) / n) }, (_, i) => Math.min(n, total - n - i * n));
    expect(sent.slice(2).map((s) => s.size)).toEqual(sizes);
    expect(sent[2]!.key).toBe(sent[1]!.key);
    expect(new Set(sent.map((s) => s.key)).size).toBe(1 + sizes.length);
    await expect(stopped).toBeHidden();
    expect(fixture.unexpected).toEqual([]);
  } finally {
    await page.close();
    fixture.release();
  }
});

// The bulk transfer of the whole filter: one change set per CHANGE_SET_MAX people, each drafted and committed in turn.
// A commit with no answer is checked by committing that same set again under its key, and the rest follow; the receipt
// sums every batch and undoes them all.
test(`a bulk transfer of the whole filter commits one change set per ${CHANGE_SET_MAX}, and a commit with no answer is checked first`, async ({ page }) => {
  test.setTimeout(240_000);
  const n = CHANGE_SET_MAX;
  await page.setViewportSize({ width: 1440, height: 900 });
  const fixture = await setupConsoleSaeonPeople(page, { canManage: true });
  // Everyone works for one employer here, so one place can take the whole filter (no transfer crosses legal entities).
  await mockRoute(page, "get", "/api/v1/employees", (req) => {
    const read = fromFirst(req.url());
    const employer = saeonFilterEmployees(new URLSearchParams({ limit: "1000" })).items[0]!.legal_entity_id;
    return { status: 200, json: { ...read, items: read.items.map((e) => ({ ...e, legal_entity_id: employer })) } };
  });
  const sets = new Map<string, string[]>();
  const commits: { set: string; key: string | undefined; ok: boolean }[] = [];
  // Opens and commits in the order the server saw them.
  const order: string[] = [];
  await mockRoute(page, "post", "/api/v1/change-sets", () => {
    const id = `00000000-0000-4000-8000-${String(sets.size + 1).padStart(12, "0")}`;
    sets.set(id, []);
    order.push(`open ${id}`);
    return { status: 200, json: { id, intent: "TRANSFER", lines: [] } as never };
  });
  await mockRoute(page, "post", "/api/v1/change-sets/{id}/lines", (req) => {
    const set = new URL(req.url()).pathname.split("/")[4]!;
    sets.get(set)!.push((req.postDataJSON() as { employee_id: string }).employee_id);
    return { status: 200, json: {} as never };
  });
  await mockRoute(page, "post", "/api/v1/change-sets/{id}/commit", (req) => {
    const set = new URL(req.url()).pathname.split("/")[4]!;
    const ok = !(commits.length === 1);
    commits.push({ set, key: req.headers()["idempotency-key"], ok });
    order.push(`commit ${set}`);
    if (!ok) return { status: 503, json: failure("unavailable") };
    return { status: 200, json: { batch_id: set, items: sets.get(set)!.map((employee_id) => ({ employee_id, state: "SCHEDULED" })) } as never };
  });
  try {
    const total = await selectWholeFilter(page);
    const main = page.getByRole("main");
    await main.getByRole("button", { name: t("people.bulk.open", { count: total }), exact: true }).click();
    await expect(page).toHaveURL(/tab=appointments/);
    await expect(main.getByRole("region", { name: t("bulk.page.people", { n: total }), exact: true })).toBeVisible({ timeout: 30_000 });
    await main.getByRole("button", { name: label(LIFECYCLE_EVENT, "TRANSFER"), exact: true }).click();
    await main.getByRole("listbox", { name: t("bulk.page.where") }).getByRole("option", { disabled: false }).first().click();
    await main.getByRole("textbox", { name: t("bulk.page.date") }).fill("2027-01-04");
    // The fixture's tenant lists no transfer reasons, so none is asked.
    await main.getByRole("textbox", { name: t("bulk.page.memo") }).fill("Reorganisation");
    await main.getByRole("button", { name: commitLabel({ kind: "TRANSFER", mode: "schedule", count: total }), exact: true }).click();

    const stopped = main.getByRole("alert").filter({ hasText: t("bulk.chunks.unknown", { done: n, unknown: n, unsent: total - 2 * n }) });
    await expect(stopped).toBeVisible({ timeout: 60_000 });
    expect(commits.map((c) => sets.get(c.set)!.length)).toEqual([n, n]);
    expect(sets.size).toBe(2);
    // While a set has no answer only its check is offered: undoing the first set would leave the unanswered one, which may
    // have landed too, standing unseen. Once checked, the receipt undoes every set.
    await expect(stopped.getByRole("button", { name: t("bulk.rescind.open", { count: n }), exact: true })).toHaveCount(0);
    await expectAxe(page, "bulk transfer stopped part way");

    const drafted = sets.size;
    const before = order.length;
    await main.getByRole("button", { name: t("bulk.lost.check"), exact: true }).click();
    const rescind = main.getByRole("button", { name: t("bulk.rescind.open", { count: total }), exact: true });
    await expect(rescind).toBeVisible({ timeout: 60_000 });
    // The unanswered set is committed again under its key before any new set is opened.
    expect(order[before]).toBe(`commit ${commits[1]!.set}`);
    expect(commits[2]).toEqual({ set: commits[1]!.set, key: commits[1]!.key, ok: true });
    expect(commits.every((c) => c.key)).toBe(true);
    expect(new Set(commits.map((c) => c.key)).size).toBe(commits.length - 1);
    expect(sets.size - drafted).toBe(Math.ceil((total - 2 * n) / n));
    // Everyone was drafted exactly once, into one set.
    expect([...sets.values()].map((l) => l.length).reduce((sum, k) => sum + k, 0)).toBe(total);
    expect(new Set([...sets.values()].flat()).size).toBe(total);
    // A notice takes one batch: an act recorded in several is picked from the unannounced acts.
    await expect(main.getByRole("link", { name: t("bulk.notice.open"), exact: true })).toHaveAttribute("href", "/people/notices/new");
    await expect(stopped).toBeHidden();
    expect(fixture.unexpected).toEqual([]);
  } finally {
    await page.close();
    fixture.release();
  }
});
