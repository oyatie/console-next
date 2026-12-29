// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { resolve } from "node:path";
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as expectElement } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { fmtDateShortWeekday, fmtMinutes, fmtMonth } from "@console/i18n/format";
import { createServer, type ViteDevServer } from "vite";
import { commitLabel } from "../../../ui/composer/actions";
import { browserTestOptimizeDeps, chromium, type Browser, type Page } from "../../../lib/browser-test";

let server: ViteDevServer;
let browser: Browser;
let pages: [Page, Page];
/** Still empty: each test takes its own and closes it. */
let windows: Page[];
let decisionPage: Page;
let closedPage: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({
    configFile: false, cacheDir: ".cache/overtime-tab-test", logLevel: "error", optimizeDeps: browserTestOptimizeDeps,
    define: { "process.env.VIRT_ON": "true" },
    resolve: { dedupe: ["react", "react-dom"] },
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [resolve("."), realpathSync("node_modules/pretendard")] } },
    plugins: [{
      name: "overtime-tab-test",
      resolveId: id => id === "/overtime-test.js" ? "\0overtime-test" : undefined,
      load: id => id === "\0overtime-test" ? `
        import {createElement as h} from 'react'; import {createRoot} from 'react-dom/client';
        import {QueryClient, QueryClientProvider} from '@tanstack/react-query';
        import {createRootRoute, createRoute, createRouter, RouterProvider, createMemoryHistory} from '@tanstack/react-router';
        import {loadCatalog} from '@console/i18n';
        import {week52Query, treeQuery} from '/apps/web/src/features/attendance/api.ts';
        import {OvertimeDecisions} from '/apps/web/src/features/attendance/ui/overtime-decisions.tsx';
        import {myAccessQuery} from '/apps/web/src/reference/authz/api.ts';
        import {OvertimeTab} from '/apps/web/src/features/attendance/ui/overtime-tab.tsx';
        import '/apps/web/src/app.css';
        await loadCatalog('ko');
        const client = new QueryClient({defaultOptions:{queries:{staleTime:Infinity, retry:false}}});
        await client.fetchQuery({...treeQuery(), queryFn:async()=>({nodes:[]})});
        await client.fetchQuery({...week52Query('2026-10-04'), queryFn:async()=>({week_start:'2026-09-28',items:[
          {employee_id:'known', name:'Known', week_start:'2026-09-28', current_minutes:2235, projected_minutes:60, recognized_minutes:2235, overtime_minutes:135, current_hours:1, projected_hours:1, recognized_hours:37.25, overtime_hours:2.25, tone:'DANGER', acked:false},
          {employee_id:'unknown', name:'Unknown', week_start:'2026-09-28', current_minutes:0, projected_minutes:0, recognized_minutes:null, overtime_minutes:null, current_hours:0, projected_hours:0, recognized_hours:null, overtime_hours:null, tone:'UNKNOWN', acked:false},
          {employee_id:'odd', name:'Odd', week_start:'2026-09-28', current_minutes:480, projected_minutes:480, recognized_minutes:480, overtime_minutes:0, current_hours:8, projected_hours:8, recognized_hours:8, overtime_hours:0, uncounted:[{date:'2026-09-29',mark:'MISSING_OUT'},{date:'2026-10-01',mark:'NO_RECORD'}], tone:'UNKNOWN', acked:false},
          {employee_id:'clocked', name:'Clocked', week_start:'2026-09-28', current_minutes:0, projected_minutes:0, recognized_minutes:0, overtime_minutes:0, current_hours:0, projected_hours:0, recognized_hours:0, overtime_hours:0, clocked_minutes:3900, uncounted:[28,29,30].map(d=>({date:'2026-09-'+d,mark:'NO_RECORD',in_minutes:480,out_minutes:1260,clocked_minutes:780})).concat([1,2].map(d=>({date:'2026-10-0'+d,mark:'NO_RECORD',in_minutes:480,out_minutes:1260,clocked_minutes:780}))), tone:'WARN', acked:false}
        ]})});
        await client.fetchQuery({...myAccessQuery,queryFn:async()=>location.search.endsWith('approver') ? {is_ops:false,entries:[{grant_id:'approve',domain:'attendance',level:'approve',enforcement:'ENFORCED',scope:{kind:'TENANT'}}]} : {is_ops:true,entries:[]}});
        const decisions=() => h(OvertimeDecisions,{employee:'00000000-0000-4000-8000-000000000001',initialDate:'2026-10-06'});
        const root = createRootRoute();
        const app = createRoute({getParentRoute:()=>root,id:'app'});
        const attendance = createRoute({getParentRoute:()=>app,path:'/attendance',validateSearch:s=>s,component:location.search.startsWith("?decisions") ? decisions : OvertimeTab});
        const router = createRouter({routeTree:root.addChildren([app.addChildren([attendance])]),history:createMemoryHistory({initialEntries:['/attendance?tab=overtime&date=2026-10-04']})});
        createRoot(document.getElementById('root')).render(h(QueryClientProvider,{client},h(RouterProvider,{router})));
      ` : undefined,
      configureServer: vite => { vite.middlewares.use((req, res, next) => {
        if (req.url?.split("?")[0] !== "/overtime-test") return next();
        res.setHeader("Content-Type", "text/html");
        res.end('<html lang="ko"><title>Overtime</title><div id="root"></div><script type="module" src="/overtime-test.js"></script></html>');
      }); },
    }],
  });
  await server.listen();
  browser = await chromium.launch();
  decisionPage = await browser.newPage();
  closedPage = await browser.newPage();
  windows = await Promise.all(Array.from({ length: 4 }, () => browser.newPage()));
  pages = await Promise.all([browser.newPage({ viewport: { width: 1440, height: 900 } }), browser.newPage({ viewport: { width: 390, height: 900 } })]);
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

test.each([1440, 390])("week52 preserves unknown totals and the server tone at %spx", async width => {
  const page = pages[width === 1440 ? 0 : 1];
  try {
    await page.goto(`${server.resolvedUrls!.local[0]}overtime-test`);
    const grid = page.getByRole("grid");
    await expectElement(grid).toBeVisible();
    // Once: what was recorded and what was recognised are the same time.
    await expectElement(grid.getByText("37시간 15분", { exact: true })).toHaveCount(1);
    await expectElement(grid.getByText("2시간 15분", { exact: true })).toBeVisible();
    await expectElement(grid.getByText("위험", { exact: true })).toBeVisible();
    await expectElement(grid.getByText("미제공", { exact: true })).toHaveCount(1);
    expect(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)).toBe(0);
    // A day that could not be counted is named on its own row, and every one of them in the record.
    await expectElement(grid.getByText(t("attendanceRecords.mark.MISSING_OUT"), { exact: true })).toBeVisible();
    await expectElement(grid.getByText(t("attendance.overtime.UNKNOWN"), { exact: true })).toHaveCount(1);
    await grid.getByText("Odd", { exact: true }).click();
    for (const [day, mark] of [["2026-09-29", "MISSING_OUT"], ["2026-10-01", "NO_RECORD"]] as const) await expectElement(page.locator("dl > *").filter({ hasText: fmtDateShortWeekday(day) + t(`attendanceRecords.mark.${mark}`) })).toBeVisible();
    await page.reload(); // on a phone the open record covers the list
    // Clock times nobody counted: never zero hours, apart from the counted figure, a day away from being entered.
    const clocked = grid.getByRole("row").filter({ hasText: "Clocked" });
    // A phone's row has no column headers, so there the figure names itself.
    await expectElement(clocked).toContainText(`${width === 390 ? `${t("attendance.overtime.clocked")} ` : ""}${fmtMinutes(3900)}`);
    await expectElement(clocked).toContainText(t("attendance.overtime.WARN"));
    await expectElement(clocked.getByText(fmtMinutes(0), { exact: true })).toHaveCount(0);
    await clocked.getByText("Clocked", { exact: true }).click();
    await expectElement(page.locator("dl").getByText(fmtMinutes(0), { exact: true })).toHaveCount(0);
    const first = page.locator("dl > *").filter({ hasText: fmtDateShortWeekday("2026-09-28") });
    await expectElement(first).toContainText(`08:00–21:00 · ${t("attendance.overtime.inclBreaks", { time: fmtMinutes(780) })} ${t("me.attendance.desk.state.UNCOUNTED")}`);
    const entry = new URL((await first.getByRole("link").getAttribute("href"))!, page.url()).searchParams;
    expect(Object.fromEntries(entry)).toEqual({ tab: "day", date: "2026-09-28", kind: "PERSON", id: "clocked" });
    await expectElement(page.getByText(`${t("me.attendance.desk.uncounted", { count: 5 })} · ${t("attendance.overtime.inclBreaks", { time: fmtMinutes(3900) })}`, { exact: true })).toBeVisible();
    // Nothing counted or planned, and still a warning: the week with the clocked time is the figure it stands on.
    await expectElement(page.locator("dl > *").filter({ hasText: t("me.attendance.week52.projected") })).toContainText(`— · ${t("attendance.overtime.withClocked", { time: fmtMinutes(3900) })}`);
    await expectElement(page.getByRole("button", { name: t("attendance.overtime.ackButton") })).toBeEnabled();
    if (process.env.OVERTIME_SHOTS) await page.screenshot({ path: `${process.env.OVERTIME_SHOTS}/overtime-${width}.png` });
  } finally { await page.close(); }
});

test("an approver records an overnight interval through the decision composer with a retry key", async () => {
  const page = decisionPage;
  const requests: { payload: unknown; key: string | null }[] = [];
  const disputed = { employee_id: "00000000-0000-4000-8000-000000000001", work_date: "2026-10-06",
    from_minutes: 1410, to_minutes: 1530, entry_id: "00000000-0000-4000-8000-000000000003",
    evidence_kind: null, evidence_id: null, pay_components: ["OVERTIME","NIGHT"], recognised: true, settlement_state: "DISPUTED",
    attendance_category: "OVERTIME", reason_code: "OPEN_OVERTIME", prior_rejection_id: "00000000-0000-4000-8000-000000000004",
    prior_rejection_reason: "Coverage changed" };
  await page.route("**/api/v1/attendance/people/*/overtime-decisions**", async route => {
    const req = route.request();
    if (req.method() === "POST") {
      requests.push({ payload: req.postDataJSON(), key: await req.headerValue("idempotency-key") });
      await route.fulfill({ status: 201, json: "00000000-0000-4000-8000-000000000002" });
    } else await route.fulfill({ json: { decisions: [], sources: [disputed] } });
  });
  try {
    await page.goto(`${server.resolvedUrls!.local[0]}overtime-test?decisions`);
    await page.getByRole("button", { name: t("attendance.overtime.decision.title"), exact: true }).click();
    await expectElement(page.getByText(t("attendance.overtime.decision.state.DISPUTED"))).toBeVisible();
    const file = page.waitForEvent("download");
    await page.getByRole("button", { name: t("attendance.overtime.decision.export") }).click();
    const stream = await (await file).createReadStream();
    const chunks: Buffer[] = [];
    for await (const part of stream!) chunks.push(part);
    const csv = Buffer.concat(chunks).toString("utf8");
    expect(csv).toContain("prior_rejection_reason");
    expect(csv).toContain("OVERTIME,DISPUTED");
    expect(csv).toContain("NIGHT,DISPUTED");
    expect(csv).toContain(disputed.prior_rejection_id);
    await page.getByRole("button", { name: t("attendance.overtime.decision.select") }).click();
    await expectElement(page.getByLabel(t("attendance.overtime.decision.from"))).toHaveValue("23:30");
    await expectElement(page.getByLabel(t("attendance.overtime.decision.to"))).toHaveValue("25:30");
    await page.getByLabel(t("attendance.overtime.decision.reason")).fill("Confirmed night shift");
    await page.locator('button[type="submit"]').click();
    await expect.poll(() => requests.length).toBe(1);
    expect(requests[0]!.payload).toEqual({ action: "POST_APPROVED", work_date: "2026-10-06", from_minutes: 1410, to_minutes: 1530, reason: "Confirmed night shift", cancels_id: null });
    expect(requests[0]!.key?.length).toBeGreaterThanOrEqual(16);
    await expectElement(page.getByLabel(t("attendance.overtime.decision.reason"))).toHaveCount(0);
    await page.getByRole("button", { name: t("attendance.overtime.decision.title"), exact: true }).click();
    await page.getByRole("button", { name: t("attendance.overtime.decision.select") }).click();
    await page.getByRole("combobox").selectOption("NOT_WORK");
    await page.getByLabel(t("attendance.overtime.decision.reason")).fill("Reviewed signed employee statement");
    await expectElement(page.getByLabel(t("attendance.overtime.decision.evidenceRef"))).toBeVisible();
    expect(requests).toHaveLength(1);
    await page.getByLabel(t("attendance.overtime.decision.evidenceRef")).fill("Attendance file 12");
    await page.getByLabel(t("attendance.overtime.decision.writtenNotice")).fill("2026-10-07");
    await page.locator('button[type="submit"]').click();
    await expect.poll(() => requests.length).toBe(2);
    expect(requests[1]!.payload).toMatchObject({action:"NOT_WORK", non_work:{
      entry_id:disputed.entry_id, reason_code:"PERSONAL_PRESENCE", evidence_ref:"Attendance file 12", written_notice_on:"2026-10-07",
    }});

  } finally { await page.close(); }
});

// Sunday, 9:00 to 17:00: the break nobody typed leaves two stretches, and the day is one question.
test("a day split by its break is approved with one press, and one refused in advance is not offered", async () => {
  const page = windows.pop()!;
  const stretch = (from_minutes: number, to_minutes: number, settlement_state: string) => ({
    employee_id: "00000000-0000-4000-8000-000000000001", work_date: "2026-10-06", from_minutes, to_minutes, settlement_state,
    entry_id: "00000000-0000-4000-8000-000000000003", evidence_kind: null, evidence_id: null, pay_components: ["HOLIDAY"], recognised: true,
    attendance_category: "HOLIDAY", reason_code: "HOLIDAY_WORK",
  });
  let sources = [stretch(540, 720, "OPEN"), stretch(780, 1020, "OPEN")];
  const sent: unknown[] = [];
  await page.route("**/api/v1/attendance/people/*/overtime-decisions**", route => route.fulfill({ json: { decisions: [], sources, minutes_approvals: [], month_state: { state: "OPEN" } } }));
  await page.route("**/api/v1/attendance/overtime-decisions", route => {
    sent.push(route.request().postDataJSON());
    sources = sources.map(row => ({ ...row, settlement_state: "APPROVED" }));
    return route.fulfill({ json: { days: 1, minutes: 420, left_out: [] } });
  });
  const sheet = page.getByRole("dialog"), amount = t("attendance.overtime.press.amount", { count: 1, minutes: "7:00" });
  const press = sheet.getByRole("button", { name: t("attendance.overtime.press.POST_APPROVED", { amount }), exact: true });
  const open = async () => {
    await page.goto(`${server.resolvedUrls!.local[0]}overtime-test?decisions`);
    await page.getByRole("button", { name: t("attendance.overtime.decision.title"), exact: true }).click();
  };
  try {
    await open();
    await press.click();
    await expectElement(sheet.getByRole("status").filter({ hasText: t("attendance.overtime.press.done.POST_APPROVED", { amount }) })).toBeVisible();
    await expectElement(press).toHaveCount(0);
    expect(sent).toEqual([{ action: "POST_APPROVED", days: [{ employee_id: "00000000-0000-4000-8000-000000000001", work_date: "2026-10-06", entry_id: "00000000-0000-4000-8000-000000000003", minutes: 420 }] }]);
    sources = [stretch(540, 720, "OPEN"), stretch(780, 1020, "DISPUTED")];
    await open();
    await expectElement(sheet.getByText(t("attendance.overtime.decision.state.DISPUTED"))).toBeVisible();
    await expectElement(sheet.getByRole("button", { name: new RegExp(`${t("attendance.overtime.press.POST_APPROVED", { amount: "" }).trim()}$`) })).toHaveCount(0);
  } finally { await page.close(); }
});

// Someone who left a closed workplace on the 16th: the month as a whole is closed, their days after that are not.
test("a decision is held back by the close of its own day's workplace, not by the month's", async () => {
  const page = closedPage;
  await page.route("**/api/v1/attendance/people/*/overtime-decisions**", route => {
    const date = new URL(route.request().url()).searchParams.get("work_date")!;
    return route.fulfill({ json: { decisions: [], sources: [], minutes_approvals: [], month_state: date < "2026-10-16" ? { state: "CLOSED", lock_id: null, no_period_lock: true } : { state: "OPEN" } } });
  });
  await page.route("**/api/v1/attendance/people/*/month**", route => route.fulfill({ json: { days: [], history: [], month_state: { state: "CLOSED" } } }));
  try {
    await page.goto(`${server.resolvedUrls!.local[0]}overtime-test?decisions`);
    await page.getByRole("button", { name: t("attendance.overtime.decision.title"), exact: true }).click();
    const closed = page.getByText(t("attendanceRecords.month.closedNoLock", { month: fmtMonth("2026-10") }));
    await expectElement(closed).toBeVisible();
    await page.getByRole("textbox", { name: new RegExp(t("attendance.overtime.decision.date")) }).fill("2026-10-20");
    await expectElement(page.getByText(t("attendance.overtime.decision.empty"))).toBeVisible();
    await expectElement(closed).toHaveCount(0);
  } finally { await page.close(); }
});

test.each([["may manage period locks", ""], ["may not", "&approver"]])("a closed month is named once in the sheet, with the way out for whoever may use it: %s", async (_, reader) => {
  const page = windows.pop()!;
  await page.route("**/api/v1/attendance/people/*/overtime-decisions**", route => route.fulfill({ json: { decisions: [], sources: [], minutes_approvals: [], month_state: { state: "CLOSED", lock_id: "lock" } } }));
  try {
    await page.goto(`${server.resolvedUrls!.local[0]}overtime-test?decisions${reader}`);
    await page.getByRole("button", { name: t("attendance.overtime.decision.title"), exact: true }).click();
    const month = { month: fmtMonth("2026-10") }, shut = t("attendanceRecords.card.closed", month);
    const said = reader ? `${shut} · ${t("attendanceClose.askLocks")}` : t("attendanceRecords.month.closed", month);
    const sheet = page.getByRole("dialog"), way = sheet.getByRole("link", { name: t("attendanceRecords.month.requestUnlock") });
    await expectElement(sheet.getByText(said, { exact: true })).toBeVisible();
    await expectElement(way).toHaveCount(reader ? 0 : 1);
    if (!reader) await expectElement(way).toHaveAttribute("href", "/people/period-locks?unlock=lock");
    // At the button that takes nothing, which says it to whoever hears the page as well.
    await expectElement(sheet.getByRole("button", { name: commitLabel({ kind: "attendanceOvertimeDecision", mode: "record" }) })).toHaveAccessibleDescription(said);
    await expectElement(sheet.getByText(said)).toHaveCount(1);
    await expectElement(sheet.getByText(shut)).toHaveCount(reader ? 1 : 0);
  } finally { await page.close(); }
});

test("the way out of a closed month asks before it leaves something typed, and leaves at once when nothing was", async () => {
  const page = windows.pop()!;
  await page.route("**/api/v1/attendance/people/*/overtime-decisions**", route => route.fulfill({ json: { decisions: [], sources: [], minutes_approvals: [], month_state: { state: "CLOSED", lock_id: "lock" } } }));
  const sheet = page.getByRole("dialog"), way = sheet.getByRole("link", { name: t("attendanceRecords.month.requestUnlock") });
  const from = sheet.getByLabel(t("attendance.overtime.decision.from")), unsaved = sheet.getByText(t("composer.unsaved"), { exact: true });
  const open = async () => {
    await page.goto(`${server.resolvedUrls!.local[0]}overtime-test?decisions`);
    await page.getByRole("button", { name: t("attendance.overtime.decision.title"), exact: true }).click();
    await expectElement(way).toBeVisible();
  };
  try {
    await open();
    await way.click();
    await expectElement(sheet).toHaveCount(0);
    await open();
    await from.fill("18:00");
    await way.click();
    await expectElement(unsaved).toBeVisible();
    await expectElement(from).toHaveValue("18:00");
    await way.click();
    await expectElement(sheet).toHaveCount(0);
  } finally { await page.close(); }
});
