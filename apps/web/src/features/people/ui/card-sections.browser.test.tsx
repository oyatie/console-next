// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as element, type Route } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import type { components } from "@console/api/schema";
import { i18n, loadCatalog, t } from "@console/i18n";
import { browserTestOptimizeDeps, chromium, openBrowserTestPage, type Browser, type Page } from "../../../lib/browser-test";
import { SINGLE_KEYS_KEY } from "../../../lib/prefs";
import { commitLabel } from "../../../ui/composer/actions";
import { authz, failure, id } from "../../../../../../e2e/mock/fixtures";
import { mockLifecycleSheets, moveDetail } from "../../../../../../e2e/mock/lifecycle-sheets";
import { exitTrail } from "../../../../../../e2e/mock/people-exits";
import { mockRoute } from "../../../../../../e2e/mock/route";
import { lifecycleSheetScreens } from "../../../../../../e2e/states/lifecycle-sheets";

const [fixture] = Object.values(import.meta.glob<string>("./card-sections.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
let server: ViteDevServer;
let browser: Browser;
let page: Page;
// What the server answers for this reader: read at each request, so a test sets it and opens the card.
const reader = { manage: true, restricted: false, placed: false, exit: false };
beforeAll(async () => {
  await loadCatalog("en");
  i18n.set("en");
  server = await createServer({ configFile: false, cacheDir: ".cache/card-sections-test", logLevel: "error",
    optimizeDeps: browserTestOptimizeDeps,
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [process.cwd(), realpathSync("node_modules/pretendard")] } },
  });
  await server.listen();
  browser = await chromium.launch();
  page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  await page.route("**/card-sections-test*", route => route.fulfill({ contentType: "text/html", body: `<html lang="en"><title>Card sections</title><div id="root"></div><script type="module" src="${fixture}"></script></html>` }));
  // The card's reads, as the mock suite answers them for this person; a read it does not answer is refused.
  await page.route(url => url.pathname.startsWith("/api/"), route => route.fulfill({ status: 501, json: failure("unmocked_request") }));
  await mockLifecycleSheets(page, lifecycleSheetScreens[0]);
  const grant = (feature: string) => ({ feature, permission: "allow" as const, branch_scope: { kind: "all" as const }, org_wide: true, scoped: false });
  await mockRoute(page, "get", "/api/v1/me/authz", () => ({ status: 200, json: { ...authz, capabilities: [...authz.capabilities, grant("documents"), ...(reader.manage ? [grant("employee_directory_manage")] : []), ...(reader.exit ? [grant("exit_case_report")] : [])] } }));
  await mockRoute(page, "get", "/api/v1/employees/{id}/records", () => ({ status: 200, json: { sections: reader.restricted ? [{ section: "DISABILITY" as const, enabled: true }] : [], items: [] } }));
  // A placed person is second of three in a unit, so the card can walk to the one before and after.
  await mockRoute(page, "get", "/api/v1/employees/{id}", () => ({ status: 200, json: reader.placed ? { ...moveDetail, employee: { ...moveDetail.employee, org_unit_id: id(4013) } } : moveDetail }));
  await mockRoute(page, "get", "/api/v1/employees/{id}/unit-position", { status: 200, json: { org_unit_id: id(4013), index: 2, total: 3, prev_id: id(4001), next_id: id(4002), pre_hire_count: 0 } });
}, 120_000);
afterAll(async () => { i18n.set("ko"); await browser?.close(); await server?.close(); });

const links = () => page.getByRole("navigation", { name: t("uiRecord.sections"), exact: true }).getByRole("link");
const tab = (name: "card" | "ledger") => page.getByRole("navigation", { name: t("empCard.tabs"), exact: true }).getByRole("link", { name: t(`empCard.tab.${name}`), exact: true });
// A jump lands two frames after its key; a key that must do nothing is given that long, and more, to do it.
const settle = () => page.evaluate(() => new Promise<void>(done => { let n = 6; const tick = () => (--n ? requestAnimationFrame(tick) : done()); tick(); }));
async function open(as: Partial<typeof reader> = {}, look = "baseline") {
  Object.assign(reader, { manage: true, restricted: false, placed: false, exit: false }, as);
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}card-sections-test?person=${moveDetail.employee.id}&look=${look}`, page.getByRole("heading", { level: 1, name: moveDetail.employee.name }));
  await element(tab("card")).toHaveAttribute("aria-current", "page");
}
/** Every link's cap is the digit that opens its section and marks the link, and the number in the section's head. */
async function capsOpenTheirSections() {
  const all = await links().all();
  for (const link of all) {
    const cap = (await link.locator("kbd").textContent())!;
    const section = page.locator((await link.getAttribute("href"))!);
    await page.keyboard.press(cap);
    await element(section, `key ${cap} opens the section of the link that shows ${cap}`).toBeFocused();
    await element(link).toHaveAttribute("aria-current", "true");
    await element(section.locator("[aria-hidden]").first()).toHaveText(cap);
  }
  return all.length;
}
const unshown = async () => { const caps = await links().locator("kbd").allTextContents(); return ["1", "2", "3", "4", "5", "6", "7", "8"].filter(d => !caps.includes(d)); };

test.each([{ restricted: false, count: 7 }, { restricted: true, count: 8 }])("each section link's key cap names the key that opens its section (restricted section shown: $restricted)", async ({ restricted, count }) => {
  await open({ restricted });
  await element(links()).toHaveCount(count);
  await element(links().filter({ hasText: t("empCard.sec.restricted") })).toHaveCount(restricted ? 1 : 0);
  await element(links().filter({ hasText: t("empCard.sec.docs") })).toHaveCount(1);
  expect(await capsOpenTheirSections()).toBe(count);
}, 90_000);

test("a digit that no section link shows does nothing, on the record and from another tab", async () => {
  await open();
  const second = links().nth(1);
  const section = page.locator((await second.getAttribute("href"))!);
  await second.click();
  await element(section).toBeFocused();
  const dead = await unshown();
  expect(dead).toHaveLength(1);
  const digit = dead[0]!;
  await page.keyboard.press(digit);
  await settle();
  await element(second, `key ${digit} is on no link`).toHaveAttribute("aria-current", "true");
  await element(section).toBeFocused();
  // From another tab a section's digit still returns to the record and opens it; a digit with no section stays put.
  await page.keyboard.press("h");
  await element(tab("ledger")).toHaveAttribute("aria-current", "page");
  await page.keyboard.press(digit);
  await settle();
  await element(tab("ledger"), `key ${digit} has no section to return to`).toHaveAttribute("aria-current", "page");
  await page.keyboard.press("3");
  await element(tab("card")).toHaveAttribute("aria-current", "page");
  await element(page.locator("#s3")).toBeFocused();
  await element(links().nth(2)).toHaveAttribute("aria-current", "true");
}, 90_000);

test("a reader's digits open the one section their record shows and nothing else", async () => {
  await open({ manage: false });
  await element(links()).toHaveCount(0);
  await page.keyboard.press("h");
  await element(tab("ledger")).toHaveAttribute("aria-current", "page");
  await page.keyboard.press("5");
  await settle();
  await element(tab("ledger")).toHaveAttribute("aria-current", "page");
  await page.keyboard.press("2");
  await element(tab("card")).toHaveAttribute("aria-current", "page");
  await element(page.locator("#s2")).toBeFocused();
}, 90_000);

test("a digit or H pressed in the print view leaves the tab and the current section where they were", async () => {
  await open();
  const printing = page.getByRole("heading", { level: 1, name: t("empDoc.print.title"), exact: true });
  const print = async () => { await page.getByRole("button", { name: t("empCard.verb.print"), exact: true }).click(); await element(printing).toBeVisible(); };
  const close = () => page.getByRole("button", { name: t("composer.dismiss"), exact: true }).click();
  // Opened from another tab: a section's digit does not send the reader to the record behind the print view.
  await page.keyboard.press("h");
  await element(tab("ledger")).toHaveAttribute("aria-current", "page");
  await print();
  await page.keyboard.press("3");
  await settle();
  await close();
  await element(tab("ledger")).toHaveAttribute("aria-current", "page");
  // Opened from the record: a digit does not move the current mark, and H does not change the tab.
  await tab("card").click();
  const second = links().nth(1);
  await second.click();
  await element(second).toHaveAttribute("aria-current", "true");
  await print();
  await page.keyboard.press("5");
  await page.keyboard.press("h");
  await settle();
  await close();
  await element(tab("card")).toHaveAttribute("aria-current", "page");
  await element(second).toHaveAttribute("aria-current", "true");
}, 90_000);

test.each(["baseline", "console"])("%s: the card's key caps hide while single keys are off, and follow a change made in another tab", async look => {
  await open({ placed: true }, look);
  const caps = page.locator("kbd").filter({ hasText: /^[JKH?]$/ });
  await element(caps).toHaveCount(4);
  const set = (value: string | null) => page.evaluate(([key, next]) => {
    if (next === null) localStorage.removeItem(key!); else localStorage.setItem(key!, next);
    window.dispatchEvent(new StorageEvent("storage", { key, newValue: next, storageArea: localStorage }));
  }, [SINGLE_KEYS_KEY, value] as const);
  try {
    await set("off");
    await element(caps).toHaveCount(0);
    await element(page.getByText(t("empCard.walk"))).toHaveCount(0);
  } finally { await set(null); }
  await element(caps).toHaveCount(4);
}, 90_000);

test("console: a person in no unit has no walk keys, since J and K have no one to go to", async () => {
  await open({}, "console");
  await element(page.locator("kbd").filter({ hasText: /^[H?]$/ })).toHaveCount(2);
  await element(page.locator("kbd").filter({ hasText: /^[JK]$/ })).toHaveCount(0);
  await element(page.getByText(t("empCard.walk"))).toHaveCount(0);
}, 90_000);

test("the digits wait while single keys are off or a key is composing, and a click or Enter on a link still opens its section", async () => {
  await open();
  const [first, fourth] = [links().first(), links().nth(3)];
  await links().nth(4).press("Enter");
  await element(page.locator("#s5")).toBeFocused();
  const compose = (isComposing: boolean) => page.evaluate(composing => void document.body.dispatchEvent(new KeyboardEvent("keydown", { key: "4", code: "Digit4", isComposing: composing, bubbles: true, cancelable: true })), isComposing);
  await first.click();
  await element(page.locator("#s1")).toBeFocused();
  try {
    await page.evaluate(key => localStorage.setItem(key, "off"), SINGLE_KEYS_KEY);
    await page.keyboard.press("4");
    await settle();
    await element(first).toHaveAttribute("aria-current", "true");
    await element(page.locator("#s1")).toBeFocused();
  } finally { await page.evaluate(key => localStorage.removeItem(key), SINGLE_KEYS_KEY); }
  await compose(true);
  await settle();
  await element(first).toHaveAttribute("aria-current", "true");
  await compose(false);
  await element(page.locator("#s4")).toBeFocused();
  await element(fourth).toHaveAttribute("aria-current", "true");
}, 90_000);

type FactsRead = "/personal-facts" | "/register-facts" | "/employment-facts";
/** The person's three facts reads, answered with one of them late. */
const lateFacts = (late: FactsRead, wait: number) => {
  const answer = (path: FactsRead, json: object) => [(url: URL) => url.pathname.endsWith(path), async (route: Route) => {
    if (path === late) await new Promise(done => setTimeout(done, wait));
    await route.fulfill({ json: { employee_id: moveDetail.employee.id, updated_at: "2026-01-01T00:00:00Z", ...json } });
  }] as const;
  return [
    answer("/personal-facts", { name_hanja: null, name_en: "Seoyeon Lee", nationality: "KR", personal_email: null, emergency_contacts: [], photo: null, group_service_start_date: null }),
    answer("/register-facts", { sex: "FEMALE", address: null, careers: [], exit_reason_code: null, exit_reason_label: null, register_note: null }),
    answer("/employment-facts", { birth_date: "1990-**-**", id_type: "RRN" }),
  ];
};

// The sections draw from the person's facts. Drawn before those reads answered, a field read "missing" (or "none")
// and the birth date then grew by its masked value and reveal button, pushing every row below it down under the reader.
test.each([
  { look: "baseline", late: "/employment-facts" },
  { look: "console", late: "/employment-facts" },
  { look: "console", late: "/register-facts" },
  { look: "console", late: "/personal-facts" },
] as const)("$look: the personal section draws once, in its final shape, when $late answers late", async ({ look, late }) => {
  const reads = lateFacts(late, 1000);
  for (const [url, handler] of reads) await page.route(url, handler);
  try {
    await page.goto(`${server.resolvedUrls!.local[0]}card-sections-test?person=${moveDetail.employee.id}&look=${look}`);
    // The section's text and where the address row sits below its head: in the first frame that draws it, and once the birth date holds its value.
    const drawn = () => {
      const section = document.getElementById("s1");
      const row = document.getElementById("f-address");
      return section && row && { offset: row.getBoundingClientRect().top - section.getBoundingClientRect().top, text: section.textContent };
    };
    const first = await (await page.waitForFunction(drawn, undefined, { polling: "raf" })).jsonValue();
    await element(page.locator("#f-birth_date").getByRole("button", { name: t("empCard.reveal.open", { field: t("empCard.f.birth") }) })).toBeVisible();
    expect(first!.text).toContain(t("empCard.sex.FEMALE"));
    expect(first!.text).toContain("Seoyeon Lee");
    expect(await page.evaluate(drawn)).toEqual(first);
  } finally {
    for (const [url, handler] of reads) await page.unroute(url, handler);
  }
}, 90_000);

// A link to fix a field marks its row; the row is drawn only once the facts answer, and is marked then.
test.each(["baseline", "console"])("%s: a link to fix a field marks its row once the sections draw", async look => {
  const reads = lateFacts("/employment-facts", 500);
  for (const [url, handler] of reads) await page.route(url, handler);
  try {
    await page.goto(`${server.resolvedUrls!.local[0]}card-sections-test?person=${moveDetail.employee.id}&look=${look}&act=fix:address`);
    await element(page.locator("#f-address")).toHaveAttribute("data-edit", "");
  } finally {
    for (const [url, handler] of reads) await page.unroute(url, handler);
  }
}, 90_000);

// The sections wait for the person's facts. Asked for only once the record was drawn, they were a third wait after the
// person and the reader's grant, and the exit verb in the sections came seconds after the record on a slow server.
test.each(["baseline", "console"])("%s: the person's facts are asked for with the record's other reads, before it is drawn", async look => {
  Object.assign(reader, { manage: true, restricted: false, placed: false });
  const asked: string[] = [];
  const listen = (request: { url: () => string }) => void asked.push(new URL(request.url()).pathname);
  let release!: () => void;
  const held = new Promise<void>(done => { release = done; });
  const contracts = (url: URL) => url.pathname.endsWith("/contracts");
  const hold = async (route: Route) => { await held; await route.fallback(); };
  // The last test's page stops first, so none of its reads is counted here.
  await page.goto("about:blank");
  page.on("request", listen);
  await page.route(contracts, hold);
  try {
    await page.goto(`${server.resolvedUrls!.local[0]}card-sections-test?person=${moveDetail.employee.id}&look=${look}`);
    await element.poll(() => asked.filter(path => /\/(personal-facts|register-facts|employment-facts)$/.test(path)).length).toBe(3);
    await element(page.getByRole("heading", { level: 1, name: moveDetail.employee.name })).toHaveCount(0);
  } finally {
    release();
    page.off("request", listen);
    await page.unroute(contracts, hold);
  }
}, 90_000);

// Read with the record, the facts are also waited for with it: the record is drawn once, its sections in place.
test.each(["baseline", "console"])("%s: the first frame that names the person draws the sections too", async look => {
  Object.assign(reader, { manage: true, restricted: false, placed: false });
  const reads = lateFacts("/personal-facts", 1000);
  for (const [url, handler] of reads) await page.route(url, handler);
  try {
    await page.goto(`${server.resolvedUrls!.local[0]}card-sections-test?person=${moveDetail.employee.id}&look=${look}`);
    const named = await page.waitForFunction(name => [...document.querySelectorAll("h1")].some(h => h.textContent?.includes(name)) && { sections: !!document.getElementById("s1") }, moveDetail.employee.name, { polling: "raf" });
    expect(await named.jsonValue()).toEqual({ sections: true });
  } finally {
    for (const [url, handler] of reads) await page.unroute(url, handler);
  }
}, 90_000);

// A reported exit answered while the card's own reads were still re-reading: the receipt showed first, and those reads
// then redrew the card under the next click. The receipt waits for them, so the record and its next step land as one.
test("console: the record's buttons show once the hire filings above them have answered, so a press is never lost", async () => {
  Object.assign(reader, { manage: true, restricted: false, placed: false, exit: true });
  const person = moveDetail.employee;
  let asked = false;
  let release!: () => void;
  const held = new Promise<void>(done => (release = done));
  const filings = (url: URL) => url.pathname === `/api/v1/employees/${person.id}/lifecycle-cases`;
  const late = async (route: Route) => { asked = true; await held; await route.fulfill({ json: [{ ...exitTrail(), id: id(8100), kind: "HIRE", employee_id: person.id }] }); };
  await page.route(filings, late);
  try {
    await page.goto(`${server.resolvedUrls!.local[0]}card-sections-test?person=${person.id}&look=console`);
    await element.poll(() => asked).toBe(true);
    // Every other read of the card has answered by then, so only the filings hold the record back.
    await page.waitForLoadState("load");
    await page.waitForTimeout(1000);
    const report = page.getByRole("button", { name: t("exit.report"), exact: true });
    expect(await report.count(), "no button while something above it can still grow").toBe(0);
    release();
    await element(report).toBeVisible();
    const before = await report.boundingBox();
    await settle();
    expect(await report.boundingBox()).toEqual(before);
  } finally {
    release();
    await page.unroute(filings, late);
  }
}, 90_000);

test("console: the exit report's receipt waits for the card's re-reads, and nothing moves once it shows", async () => {
  Object.assign(reader, { manage: true, restricted: false, placed: false, exit: true });
  const person = moveDetail.employee;
  const reported: components["schemas"]["EmployeeExitCase"] = {
    id: id(8000), employee_id: person.id, employee_name: person.name, employee_number: person.employee_number ?? undefined, company: "Screen test company",
    status: "REPORTED", effective_exit_date: "2026-11-30", site_manager_note: "Personal reasons", involuntary: false, notice_required: false,
    dismissal_notice: null, protected_periods: [], reported_by: id(1), reported_by_name: "Reporter", reported_at: "2026-11-20T00:00:00Z",
    hr_confirmed_by_name: null, hq_confirmed_by_name: null, approval_submitted_by_name: null, closed_by_name: null,
    exit_lifecycle_event_id: null, exit_event_state: null, next_actions: [{ key: "confirm_exit" }],
  };
  let sent = false;
  let release!: () => void;
  const held = new Promise<void>(done => (release = done));
  const api = (url: URL) => url.pathname.startsWith("/api/v1/");
  const flow = async (route: Route) => {
    const request = route.request();
    const path = new URL(request.url()).pathname;
    if (request.method() === "POST" && path === "/api/v1/hr/exit-cases") return void (sent = true, await route.fulfill({ status: 201, json: reported }));
    if (path === "/api/v1/hr/exit-cases") return route.fulfill({ json: { items: sent ? [reported] : [], total: sent ? 1 : 0, offset: 0, limit: 200 } });
    if (path === `/api/v1/hr/exit-cases/${reported.id}`) return route.fulfill({ json: reported });
    // The report opens the exit's lifecycle case beside the hire's.
    if (sent && path.endsWith("/lifecycle-cases")) return void (await held, await route.fulfill({ json: [{ ...exitTrail(), id: id(8100), employee_id: person.id }] }));
    if (path.endsWith("/exit-guards")) return route.fulfill({ json: { protected_periods: [], notice_required: false, refusal_code: null, notice_pay: null, protection_rules: [] } });
    // After the report, the card's own reads (the person's record among them) answer only when the test lets them.
    if (sent && path.startsWith("/api/v1/employees/")) await held;
    return route.fallback();
  };
  await page.route(api, flow);
  try {
    await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}card-sections-test?person=${person.id}&look=console&act=exit.report`, page.getByRole("heading", { level: 1, name: person.name }));
    await page.getByRole("textbox", { name: new RegExp(`^${t("exit.field.date")}`) }).fill("2026-11-30");
    await page.getByLabel(t("exit.field.circumstances")).fill("Personal reasons");
    await page.getByRole("button", { name: commitLabel({ kind: "exitReport", mode: "apply", count: 1 }), exact: true }).click();
    const receipt = page.getByRole("status").getByText(t("exit.reported", { name: person.name }), { exact: true });
    await element.poll(() => sent).toBe(true);
    await settle();
    expect(await receipt.count(), "no receipt while the card re-reads").toBe(0);
    expect(await page.getByRole("dialog").count(), "the report stays over the card, so nothing under it is pressed yet").toBe(1);
    release();
    await element(receipt).toBeVisible();
    // Where each record section and its controls sit below the first section: the receipt scrolls the exit block into view.
    const places = () => page.evaluate(() => [...document.querySelectorAll("main section[id^='s'], main section[id^='s'] button")].map(el => {
      const r = el.getBoundingClientRect(), top = document.getElementById("s1")!.getBoundingClientRect().y;
      return `${el.tagName} ${el.textContent?.slice(0, 24)} ${Math.round(r.x)},${Math.round(r.y - top)} ${Math.round(r.width)}x${Math.round(r.height)}`;
    }));
    const shown = await places();
    await settle();
    await page.evaluate(() => new Promise(done => setTimeout(done, 300)));
    expect(await places(), "the card stays where it was when the receipt showed").toEqual(shown);
  } finally {
    release();
    reader.exit = false;
    await page.unroute(api, flow);
  }
}, 90_000);
