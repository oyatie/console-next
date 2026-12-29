// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, type Page } from "@playwright/test";
import type { components } from "@console/api";
import { loadCatalog, t } from "@console/i18n";
import { CHANGE_SET_MAX } from "../../apps/web/src/features/people/api/bulk-chunks";
import { LIFECYCLE_EVENT, label } from "../../apps/web/src/lib/labels";
import { todayKst } from "../../apps/web/src/lib/pure/today";
import { commitLabel } from "../../apps/web/src/ui/composer/actions";
import { expectAxe, fits } from "../a11y";
import { test } from "../locale-fixture";
import { checklist, failure, id, queuedJob } from "./fixtures";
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
  return { ...saeonFilterEmployees(params), ...(params.get("with_roster_stamp") === "true" ? { roster_stamp: "a".repeat(64) } : {}) };
};

/** Selects everyone the roster's filter matches (more than one request of any bulk command takes) and returns how many. */
async function selectWholeFilter(page: Page) {
  const [firstPage] = await Promise.all([
    page.waitForResponse((r) => r.request().method() === "GET" && new URL(r.url()).pathname === "/api/v1/employees"),
    page.goto("/people"),
  ]);
  expect(firstPage.status()).toBe(200);
  const main = page.getByRole("main");
  await expect(main.locator('[role="row"][data-row-id]').first()).toBeVisible();
  await main.getByRole("row").first().locator("label", { has: page.getByRole("checkbox") }).click();
  await page.getByRole("button", { name: anyCount(t("uiLongTable.selection.selectAll", { total: 999999, unit: "person" })) }).click();
  const selected = anyCount(t("uiLongTable.selection.all", { count: 999999, excluded: 0, unit: "person" }));
  const status = page.getByRole("status").filter({ hasText: selected });
  await expect(status).toBeVisible();
  const total = Number((await status.textContent())!.match(selected)![1]!.replaceAll(",", ""));
  // Two whole requests of the largest size any command sends, and more after them.
  expect(total).toBeGreaterThan(2 * CHANGE_SET_MAX);
  return total;
}

// The owner's roster refused a select-all of 1,029 people for any bulk command. A bulk exit now goes to the server once,
// as a job that takes the filter itself, bound to the count the dialog showed; the dialog closes and the roster follows
// the job, here or after leaving and coming back.
for (const width of [1440, 390] as const) test(`a bulk exit of the whole filter is one job the roster follows (${width}px)`, async ({ page }) => {
  await page.setViewportSize({ width, height: 900 });
  const fixture = await setupConsoleSaeonPeople(page, { canManage: true });
  await mockRoute(page, "get", "/api/v1/employees", (req) => ({ status: 200, json: fromFirst(req.url()) }));
  const sent: { prefer: string | undefined; key: string | undefined; body: { items?: unknown[]; selection?: { query: object; exclude_employee_ids?: string[]; expected_count: number } } }[] = [];
  let jobs: components["schemas"]["EmployeeBulkJob"][] = [];
  await mockRoute(page, "get", "/api/v1/employees/bulk-jobs", (req) =>
    ({ status: 200, json: { items: new URL(req.url()).searchParams.get("act") === "exit_report" ? jobs : [] } }));
  await mockRoute(page, "post", "/api/v1/hr/exit-cases/bulk", (req) => {
    const body = req.postDataJSON() as (typeof sent)[number]["body"];
    sent.push({ prefer: req.headers().prefer, key: req.headers()["idempotency-key"], body });
    const job = queuedJob("exit_report", body.selection?.expected_count ?? 0);
    jobs = [{ ...job, state: "running", started_at: job.created_at, done: 400, refused: 20, pending: job.total - 420 }];
    return { status: 202, json: job };
  });
  try {
    const total = await selectWholeFilter(page);
    await page.locator("#crud-roster-bulk-exit").click();
    const dialog = page.getByRole("dialog", { name: t("crud.bulkExit.title", { count: total }) });
    await expect(dialog).toBeVisible();
    await dialog.getByRole("textbox").first().fill("2026-11-30");
    await dialog.getByRole("textbox").last().fill("Batch resignation report");
    await page.locator("#crud-bulk-exit").click();

    await expect(dialog).toBeHidden();
    expect(sent).toHaveLength(1);
    expect(sent[0]!.prefer).toBe("respond-async");
    expect(sent[0]!.key).toBeTruthy();
    expect(sent[0]!.body.items).toBeUndefined();
    expect(sent[0]!.body.selection).toMatchObject({ query: {}, exclude_employee_ids: [], expected_count: total, expected_roster_stamp: "a".repeat(64) });
    const progress = page.getByRole("status").filter({ hasText: t("crud.bulkExit.progress", { done: 420, total }) });
    await expect(progress).toBeVisible();
    await expect(page.getByRole("button", { name: t("crud.bulkExit.stop") })).toBeVisible();
    // Coming back to the roster finds the job again.
    await page.reload();
    await expect(progress).toBeVisible();
    expect(sent).toHaveLength(1);
    await fits(page, `bulk exit job running ${width}`);
    await expectAxe(page, `bulk exit job running ${width}`);
    expect(fixture.unexpected).toEqual([]);
  } finally {
    await page.close();
    fixture.release();
  }
});

// A finished job that refused more people than one page holds: its receipt names how many it refused in all, lists
// them a page at a time in the server's order, and offers the next page until everyone is listed.
test("a bulk job's receipt lists every refused person a page at a time, and all of them as one CSV", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const fixture = await setupConsoleSaeonPeople(page, { canManage: true });
  const job = queuedJob("exit_report", 1200);
  const finished = { ...job, state: "done" as const, started_at: job.created_at, finished_at: new Date().toISOString(), done: 1080, refused: 120, pending: 0 };
  await mockRoute(page, "get", "/api/v1/employees/bulk-jobs", (req) =>
    ({ status: 200, json: { items: new URL(req.url()).searchParams.get("act") === "exit_report" ? [finished] : [] } }));
  const refused = Array.from({ length: 120 }, (_, i) => ({ employee_id: id(8710_000 + i), name: `Refused Person ${i + 1}`, employee_number: `R-${i + 1}`, state: "refused" as const, code: "out_of_scope", processed_at: finished.finished_at }));
  const pages: string[] = [];
  await mockRoute(page, "get", "/api/v1/employees/bulk-jobs/{job_id}/items", (req) => {
    const query = new URL(req.url()).searchParams;
    const limit = Number(query.get("limit"));
    const after = query.get("cursor");
    pages.push(after ?? "first");
    const from = after ? refused.findIndex((item) => item.employee_id === after) + 1 : 0;
    const items = refused.slice(from, from + limit);
    return { status: 200, json: { items, next_cursor: from + limit < refused.length ? items.at(-1)!.employee_id : null } };
  });
  try {
    await page.goto("/people");
    await expect(page.getByRole("status").filter({ hasText: t("crud.bulkExit.done", { ok: 1080, refused: 120 }) })).toBeVisible();
    const list = page.getByRole("list", { name: t("crud.bulkExit.refused", { count: 120 }), exact: true });
    await expect(list.getByRole("listitem")).toHaveCount(50);
    await page.getByRole("button", { name: t("crud.bulkJob.refusedMore", { shown: 50, total: 120 }), exact: true }).click();
    await expect(list.getByRole("listitem")).toHaveCount(100);
    await page.getByRole("button", { name: t("crud.bulkJob.refusedMore", { shown: 100, total: 120 }), exact: true }).click();
    await expect(list.getByRole("listitem")).toHaveCount(120);
    await expect(list.getByText("Refused Person 120", { exact: true })).toBeVisible();
    await expect(page.getByRole("button", { name: anyCount(t("crud.bulkJob.refusedMore", { shown: 999999, total: 120 })) })).toHaveCount(0);
    expect(pages).toEqual(["first", refused[49]!.employee_id, refused[99]!.employee_id]);
    // The whole list as one file beside the pages: every refused person by employee number and name, and why, read at
    // the server's largest page.
    const saved = page.waitForEvent("download");
    await page.getByRole("button", { name: t("crud.bulkJob.refusedCsv", { count: 120 }), exact: true }).click();
    const stream = await (await saved).createReadStream();
    const lines = Buffer.concat(await stream.toArray()).toString("utf8").replace(/^\uFEFF/, "").trim().split("\r\n");
    expect(lines).toHaveLength(121);
    expect(lines[0]).toBe(`${t("people.col.number")},${t("people.col.name")},${t("crud.bulkJob.refusedWhy")}`);
    expect(lines.at(-1)).toBe(`R-120,Refused Person 120,${t("crud.bulkExit.refusal.out_of_scope")}`);
    await expectAxe(page, "bulk job receipt with every refused person listed");
    // However long the list, it scrolls inside the docked line: people scroll clear of it, and its own button stays on
    // screen.
    const names = page.getByRole("main").getByRole("rowheader");
    for (const [width, height, people] of [[1440, 900, 8], [1280, 720, 3], [390, 844, 3]] as const) {
      await page.setViewportSize({ width, height });
      await expect(page.getByRole("button", { name: t("uiReceipt.dismiss"), exact: true })).toBeInViewport({ ratio: 1 });
      await page.evaluate(() => scrollTo(0, document.documentElement.scrollHeight)); // a phone scrolls the page; a desk keeps it
      await expect.poll(() => names.evaluateAll((all) => all.filter((name) => {
        const box = name.getBoundingClientRect();
        return name.contains(document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2));
      }).length), { message: `people readable above the refused list at ${width}x${height}` }).toBeGreaterThanOrEqual(people);
    }
    expect(fixture.unexpected).toEqual([]);
  } finally {
    await page.close();
    fixture.release();
  }
});

// In setup, the caller's own registration cancel still running: the roster keeps its rows in view (they leave as
// each batch lands) and the job's line above them shows its progress and the stop.
for (const width of [1440, 390] as const) test(`a running registration cancel keeps the roster's rows in view (${width}px)`, async ({ page }) => {
  await page.setViewportSize({ width, height: 900 });
  const fixture = await setupConsoleSaeonPeople(page, { canManage: true });
  await mockRoute(page, "get", "/api/v1/onboarding/checklist", { status: 200, json: { ...checklist, phase: "SETUP", go_live_at: null } });
  const job = queuedJob("setup_delete", 1029);
  const running = { ...job, state: "running" as const, started_at: job.created_at, done: 400, pending: 629 };
  await mockRoute(page, "get", "/api/v1/employees/bulk-jobs", (req) =>
    ({ status: 200, json: { items: new URL(req.url()).searchParams.get("act") === "setup_delete" ? [running] : [] } }));
  try {
    await page.goto("/people");
    await expect(page.getByRole("status").filter({ hasText: t("crud.bulkCancel.progress", { done: 400, total: 1029 }) })).toBeVisible();
    await expect(page.getByRole("button", { name: t("crud.bulkCancel.stop"), exact: true })).toBeVisible();
    const main = page.getByRole("main");
    await expect(main.locator('[role="row"][data-row-id]').first()).toBeVisible();
    await expect(main.locator('[aria-busy="true"]')).toHaveCount(0);
    // The job may be acting on any of them, so none can be picked meanwhile.
    await expect(main.locator('[role="row"][data-row-id]').first().getByRole("checkbox")).toBeDisabled();
    await fits(page, `registration cancel running ${width}`);
    await expectAxe(page, `registration cancel running ${width}`);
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
    await main.getByRole("textbox", { name: t("bulk.page.date") }).fill(todayKst(new Date(Date.now() + 7 * 86_400_000)));
    // The fixture's tenant lists no transfer reasons, so none is asked.
    await main.getByRole("textbox", { name: t("bulk.page.memo") }).fill("Reorganisation");
    await main.getByRole("button", { name: commitLabel({ kind: "TRANSFER", mode: "schedule", count: total }), exact: true }).click();
    // Each change set makes hundreds of real browser requests. Bound each
    // commit separately so a stalled draft is distinguishable from a missing receipt.
    const waitForCommit = (index: number) => expect.poll(() => commits.length, {
      message: `commit ${index} reached the server`, timeout: 60_000,
    }).toBeGreaterThanOrEqual(index);
    await waitForCommit(1);
    await waitForCommit(2);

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
    // One commit per batch plus the check of the unanswered second commit.
    const batchSize = sets.get(commits[0]!.set)!.length;
    const attempts = Math.ceil(total / batchSize) + 1;
    for (let i = 3; i <= attempts; i++) await waitForCommit(i);
    await expect(rescind).toBeVisible();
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

// The dialog is bound to the people the press confirmed: a change to the picked set while the roster's stamp is being
// read (the same count, other people) drops that press rather than opening a dialog for people no longer picked, and
// the next press confirms the people picked now.
test("bulk exit discards an in-flight confirmation after same-count exclusion changes", async ({ page }) => {
  const fixture = await setupConsoleSaeonPeople(page, { canManage: true });
  let release!: () => void;
  const wait = new Promise<void>((resolve) => { release = resolve; });
  let hold = false;
  let waiting = false;
  await mockRoute(page, "get", "/api/v1/employees", async (req) => {
    if (hold && new URL(req.url()).searchParams.get("with_roster_stamp") === "true") {
      waiting = true;
      await wait;
    }
    return { status: 200, json: fromFirst(req.url()) };
  });
  await mockRoute(page, "get", "/api/v1/employees/bulk-jobs", () => ({ status: 200, json: { items: [] } }));
  const sent: { exclude_employee_ids?: string[]; expected_count: number }[] = [];
  await mockRoute(page, "post", "/api/v1/hr/exit-cases/bulk", (req) => {
    const { selection } = req.postDataJSON() as { selection: (typeof sent)[number] };
    sent.push(selection);
    return { status: 202, json: queuedJob("exit_report", selection.expected_count) };
  });
  try {
    const total = await selectWholeFilter(page);
    const rows = page.getByRole("main").locator('[role="row"][data-row-id]');
    const toggle = (i: number) => rows.nth(i).locator("label", { has: page.getByRole("checkbox") }).click();
    // The sheet's code loads first, so a press that is not dropped would open it at once.
    await page.locator("#crud-roster-bulk-exit").click();
    await expect(page.getByRole("dialog")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByRole("dialog")).toHaveCount(0);
    const second = await rows.nth(1).getAttribute("data-row-id");
    hold = true;
    await toggle(0);
    await page.locator("#crud-roster-bulk-exit").click();
    await expect.poll(() => waiting).toBe(true);
    await toggle(0);
    await toggle(1);
    release();
    await expect(page.getByText(t("roster.bulk.resolving"), { exact: true })).toHaveCount(0);
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await page.locator("#crud-roster-bulk-exit").click();
    const dialog = page.getByRole("dialog", { name: t("crud.bulkExit.title", { count: total - 1 }) });
    await expect(dialog).toBeVisible();
    await dialog.getByRole("textbox").first().fill("2026-11-30");
    await dialog.getByRole("textbox").last().fill("Batch resignation report");
    await page.locator("#crud-bulk-exit").click();
    await expect.poll(() => sent.length).toBe(1);
    expect(sent[0]).toMatchObject({ exclude_employee_ids: [second], expected_count: total - 1 });
    expect(fixture.unexpected).toEqual([]);
  } finally {
    release();
    await page.close();
    fixture.release();
  }
});
