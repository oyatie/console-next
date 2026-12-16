import { expect, test, type Page } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { expectAccessible } from "./a11y";
import { ko } from "../packages/i18n/src/catalogs/ko";
import { go } from "./flows";
import { tenantWithExecutive } from "./setup-flows";
import { rosterXlsx } from "./workbook";
import { expectStat, recordPane, rosterFind, rosterStat } from "./helpers/roster";
import { SINGLE_KEYS_KEY } from "../apps/web/src/lib/prefs";

test.beforeAll(() => loadCatalog("ko"));

const COMPANY = "명부주식회사";
const FAMILIES = ["김", "이", "박", "최", "정", "강", "조"];
const N = 3000;
const BATCH = 250;

/** The signed-in page's own access token, read off the app's next API call. */
async function bearer(page: Page) {
  const call = page.waitForRequest((r) => r.url().includes("/api/v1/") && Boolean(r.headers().authorization));
  await go(page, "/people");
  return (await call).headers().authorization!;
}

/**
 * 3,000 people through the import API (preview → dry run → apply bound to its digest) under the admin's own session:
 * every row is created by the product, without driving the import screen 3,000 rows deep (people.spec.ts does).
 * In batches: one apply of 3,000 rows outlasts the server's 30 s request timeout (408).
 */
async function importRoster(admin: Page) {
  const rows: string[][] = Array.from({ length: N }, (_, i) => [`E-${String(i + 1).padStart(4, "0")}`, `${FAMILIES[i % FAMILIES.length]}${String(i + 1).padStart(4, "0")}`, "인사팀", "사원", "2024-03-04"]);
  // Two Latin names, which the server lists after every Hangul one: React Aria's type-to-select would jump to them on "k".
  rows.push(["L-0001", "Kang Ari", "인사팀", "사원", "2024-03-04"], ["L-0002", "Kim Bora", "인사팀", "사원", "2024-03-04"]);
  const headers = { authorization: await bearer(admin) };
  const post = async <T>(path: string, body: { multipart?: Record<string, unknown>; data?: unknown }): Promise<T> => {
    const res = await admin.request.post(path, { headers, timeout: 60_000, ...(body as object) });
    expect(res.status(), `${path}: ${await res.text()}`).toBe(200);
    return (await res.json()) as T;
  };
  for (let at = 0; at < rows.length; at += BATCH) {
    const batch = rows.slice(at, at + BATCH);
    const file = { name: `roster-${at}.xlsx`, mimeType: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", buffer: await rosterXlsx(COMPANY, batch) };
    const { run_id } = await post<{ run_id: string }>("/api/v1/employees/import/preview", { multipart: { file, mapping: JSON.stringify({ sheets: { [COMPANY]: { header_row: 1, columns: { A: "employee_number", B: "name", C: "org_unit", D: "position", E: "hire_date", F: "rrn" } } } }), pay_period_start: "2026-10-01", pay_period_end: "2026-10-31" } });
    const { dry_run_digest } = await post<{ dry_run_digest: string }>(`/api/v1/employees/import/${run_id}/dry-run`, { data: { decisions: {} } });
    const report = await post<{ inserted: number }>(`/api/v1/employees/import/${run_id}/apply`, { data: { dry_run_digest } });
    expect(report.inserted).toBe(batch.length);
  }
}

// G1 proofs (design §11): a 3,000-row roster stays virtualized, chips are server totals, the number jump,
// select-all of the whole filter whatever its size, J/K only inside the table, / only while the device has single
// keys on, Back restores the search.
test("the roster at 3,000 people: virtualized paging, server counts, jump, whole-filter select-all, region-only keys", { tag: "@hr" }, async ({ browser }) => {
  test.setTimeout(600_000);
  const { admin } = await tenantWithExecutive(browser, "rosterco", COMPANY);
  await importRoster(admin);
  const total = N + 2;
  const fmt = (n: number) => n.toLocaleString("ko-KR");
  // The index bar's count: the server's total for the list. The list reads on by itself, with no range or pager.
  const count = (of = total) => admin.getByRole("region", { name: t("people.index.label"), exact: true }).getByText(t("people.index.total", { total: of }), { exact: true });
  const last = () => table.getByRole("rowheader", { name: "E-3000", exact: true });

  // A fresh load, as the admin opening the app after the import: the roster this page showed before it is cached
  // as empty, and in-app the change would surface only as the "list changed" banner.
  await admin.goto("/people");
  const table = admin.getByRole("grid", { name: "직원" });
  await expect(count()).toBeVisible();
  // Idle moments read ahead with no scroll: soon more than the first page is drawn behind the scrollbar.
  await expect.poll(() => table.evaluate(el => el.scrollHeight > 150 * 28), { timeout: 30_000 }).toBe(true);
  // The strip is the filter, each status with the server's total; the pressed one equals the list's count.
  await expect(rosterStat(admin, ko["people.stat.activeViewing"]).button).toHaveAttribute("aria-pressed", "true");
  await expectStat(admin, ko["people.stat.activeViewing"], fmt(total));
  await expectAccessible(admin, "roster: 3,000 people");

  // Select-all takes the whole filter, more than one request of any bulk command takes (500): each command sends it
  // in requests of the server's cap, so nothing is refused for its size.
  // The header box selects the loaded page; its label takes the click (the checkbox input is visually hidden).
  const pageBox = table.getByRole("row").first().locator("label", { has: admin.getByRole("checkbox") });
  await pageBox.click();
  await admin.getByRole("button", { name: t("uiLongTable.selection.selectAll", { total, unit: "person" }) }).click();
  await expect(admin.getByRole("status").filter({ hasText: t("uiLongTable.selection.all", { count: total, excluded: 0, unit: "person" }) })).toBeVisible();
  await expect(admin.getByRole("button", { name: t("people.bulk.open", { count: total }) })).not.toHaveAttribute("aria-disabled");
  // A command reads every matching person, more than one list read returns (1,000): the exit dialog counts all of them.
  await admin.getByRole("button", { name: t("crud.bulkExit.open", { count: total }) }).click();
  const exitAll = admin.getByRole("dialog", { name: t("crud.bulkExit.title", { count: total }) });
  await expect(exitAll).toBeVisible();
  await expectAccessible(admin, "roster: select-all of the whole filter");
  await admin.keyboard.press("Escape");
  await expect(exitAll).toBeHidden();
  await admin.getByRole("button", { name: "선택 해제" }).click();

  // Scroll to the end: every page loads, while the DOM keeps only the rows in view.
  const grid = table.elementHandle();
  const toEnd = async () => {
    // The last row drawn is the list's last (aria-rowindex counts the header row): every page has loaded. Thirty pages
    // read one after another, each on reaching the end, take as long as the server takes; the bound is generous.
    await expect.poll(async () => {
      await (await grid)!.evaluate((el) => (el.scrollTop = el.scrollHeight));
      return table.getByRole("row").last().getAttribute("aria-rowindex");
    }, { timeout: 120_000, intervals: [250] }).toBe(String(total + 1));
  };
  await toEnd();
  await expect(last()).toBeVisible();
  expect(await table.getByRole("row").count()).toBeLessThan(60);

  // Every row loaded and ticked by the header box: more than one request takes, and the command is offered all the same.
  await pageBox.click();
  await expect(admin.getByRole("button", { name: t("people.bulk.open", { count: total }) })).not.toHaveAttribute("aria-disabled");
  await admin.getByRole("button", { name: "선택 해제" }).click();
  await (await grid)!.evaluate((el) => (el.scrollTop = 0));

  // A search narrows it: select-all is offered for the narrower filter, and a filter change drops that saved query.
  const find = rosterFind(admin);
  await find.fill("김");
  const kims = Math.ceil(N / FAMILIES.length);
  await expect(count(kims)).toBeVisible();
  await pageBox.click();
  await admin.getByRole("button", { name: `필터와 일치하는 ${fmt(kims)}명 모두 선택` }).click();
  await expect(admin.getByRole("status").filter({ hasText: `필터와 일치하는 ${fmt(kims)}명 선택됨` })).toBeVisible();
  await rosterStat(admin, ko["people.stat.preHire"]).button.click();
  await expect(admin.getByRole("status").filter({ hasText: "선택됨" })).toHaveCount(0);
  await rosterStat(admin, ko["people.stat.preHire"]).button.click();

  // J/K work only inside the table's region and beat type-to-select ("k" is not a jump to Kim).
  await find.fill("");
  await expect(count()).toBeVisible();
  // Outside the table J/K move nothing. "/" is the shell's page key to the screen's search, so it reaches the roster's
  // search from its heading too, and waits while this device has single keys off (WCAG 2.1.4).
  const heading = admin.getByRole("heading", { name: t("roster.head.title"), level: 1 });
  await heading.focus();
  await admin.keyboard.press("j");
  await expect(heading).toBeFocused();
  await admin.evaluate(key => localStorage.setItem(key, "off"), SINGLE_KEYS_KEY);
  await admin.keyboard.press("/");
  await expect(heading).toBeFocused();
  await admin.evaluate(key => localStorage.removeItem(key), SINGLE_KEYS_KEY);
  await admin.keyboard.press("/");
  await expect(find).toBeFocused();
  await toEnd(); // the Latin names are the last rows
  await last().click(); // opens the panel
  const panel = recordPane(admin);
  await expect(panel.getByRole("heading", { level: 2 })).toContainText("최3000"); // E-3000's name
  await admin.keyboard.press("j");
  await admin.keyboard.press("j");
  await expect(table.locator("[role=row]:focus-within")).toContainText("Kim Bora");
  await admin.keyboard.press("k");
  await expect(table.locator("[role=row]:focus-within")).toContainText("Kang Ari"); // one row up, not a jump
  await expect(panel.getByRole("heading", { level: 2 })).toContainText("Kang Ari"); // the panel follows
  await expectAccessible(admin, "roster: row selected, panel open");
  await admin.keyboard.press("Escape");
  await expect(panel).toBeHidden();
  await admin.keyboard.press("/");
  await expect(find).toBeFocused();

  // Enter on an exact employee number opens that person; Back returns to the same search.
  await find.fill("e-1234");
  await find.press("Enter");
  await expect(admin.getByRole("heading", { level: 1 }).locator("..")).toContainText("E-1234");
  await admin.goBack();
  await expect(find).toHaveValue("e-1234");
  await expect(table.getByRole("rowheader", { name: "E-1234", exact: true })).toBeVisible();

  // Enter on a name that only one person has opens that person too.
  await find.fill("Kang Ari");
  await find.press("Enter");
  await expect(admin.getByRole("heading", { level: 1 })).toContainText("Kang Ari");
});
