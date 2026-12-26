// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { resolve } from "node:path";
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as expectElement, type Page, type Route } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { fmtDateShortWeekday } from "@console/i18n/format";
import { createServer, type ViteDevServer } from "vite";
import { browserTestOptimizeDeps, chromium, dropRoutes, pressEscapeIn, type Browser } from "../../../lib/browser-test";

let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({
    configFile: false, cacheDir: ".cache/clock-button-test", logLevel: "error", optimizeDeps: browserTestOptimizeDeps,
    resolve: { dedupe: ["react", "react-dom"] },
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [resolve("."), realpathSync("node_modules/pretendard")] } },
    plugins: [{
      name: "clock-button-test",
      resolveId: id => id === "/clock-test.js" ? "\0clock-test" : undefined,
      load: id => id === "\0clock-test" ? `
        import {createElement as h} from 'react'; import {createRoot} from 'react-dom/client';
        import {QueryClient, QueryClientProvider, useQuery} from '@tanstack/react-query';
        import {loadCatalog} from '@console/i18n';
        import {myAttendanceRecordsQuery, myAttendanceMonthQuery} from '/apps/web/src/features/me/api.ts';
        import {ClockButton} from '/apps/web/src/features/me/ui/clock-button.tsx';
        import {ClockOutcome} from '/apps/web/src/features/me/ui/clock-outcome.tsx';
        import {useClock} from '/apps/web/src/features/me/ui/use-clock.ts';
        import '/apps/web/src/app.css';
        await loadCatalog('ko');
        const Desk = () => {
          const records = useQuery(myAttendanceRecordsQuery());
          useQuery(myAttendanceMonthQuery('2026-11'));
          const clock = useClock(records);
          return h('div', null, h('div', {className:'row', style:{justifyContent:'flex-end'}}, h('a', {href:'#leave'}, 'Leave'), h(ClockButton, {clock})), h(ClockOutcome, {clock}), h('p', {id:'read'}, records.data?.items.length));
        };
        createRoot(document.getElementById('root')).render(h(QueryClientProvider,{client:new QueryClient()},h(Desk)));
      ` : undefined,
      configureServer: vite => { vite.middlewares.use((req, res, next) => {
        if (req.url?.split("?")[0] !== "/clock-test") return next();
        res.setHeader("Content-Type", "text/html");
        res.end('<html lang="ko"><title>Clock</title><div id="root"></div><script>{ const now = Date.now, ahead = Number(location.search.slice(1)) * 60000; Date.now = () => now() + ahead; if (performance.getEntriesByType("navigation")[0].type !== "reload") sessionStorage.clear(); }</script><script type="module" src="/clock-test.js"></script></html>');
      }); },
    }],
  });
  await server.listen();
  browser = await chromium.launch();
  page = await browser.newPage({ viewport: { width: 1024, height: 600 } });
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

type Kind = "CLOCK_IN" | "CLOCK_OUT";
type Held = "access" | "records" | "month" | "post";
const label = (kind: Kind) => t(kind === "CLOCK_IN" ? "me.attendance.records.clockIn" : "me.attendance.records.clockOut");
/**
 * The clock button over a server that keeps what it is sent, on a computer whose clock runs `fast` minutes ahead; `held` answers wait to be let go.
 * With `ended`, it is long past the shift since the page was read: the server takes no clock-out nobody confirmed and names it from then on.
 */
async function desk({ records = [], shift, ended, clockOut = true, hold = [], fast = 0, closed }: { closed?: true; fast?: number; ended?: object; records?: { kind: Kind; minutesAgo: number }[]; shift?: object; clockOut?: boolean; hold?: Held[] }) {
  await dropRoutes(page);
  const waiting: (() => void)[] = [];
  const held = (what: Held) => hold.includes(what) ? new Promise<void>(go => waiting.push(go)) : undefined;
  const sent: Kind[] = [];
  let months = 0;
  const record = (kind: Kind, minutesAgo = 0) => ({ id: `${kind}-${minutesAgo}-${sent.length}`, kind, work_date: "2026-11-10", occurred_at: new Date(Date.now() - minutesAgo * 60_000).toISOString(), state_after: kind === "CLOCK_IN" ? "CLOCKED_IN" : "OFF_DUTY" });
  let items = records.map(r => record(r.kind, r.minutesAgo));
  await page.route("**/api/v1/**", async (route: Route) => {
    const path = new URL(route.request().url()).pathname;
    if (path.endsWith("/release-toggles")) return route.fulfill({ json: { enabled: ["attendance-self-clock"] } });
    if (path.endsWith("/access/me")) {
      await held("access");
      return route.fulfill({ json: { is_ops: false, entries: [{ domain: "attendance", enforcement: "ENFORCED", level: "edit" }] } });
    }
    if (path.endsWith("/attendance/me/month")) { months += 1; await held("month"); return route.fulfill({ json: {} }); }
    if (!path.endsWith("/attendance-records/me")) return route.fulfill({ status: 404, json: {} });
    if (route.request().method() === "GET") await held("records");
    if (route.request().method() === "GET") return route.fulfill({ json: { items, total: items.length, console_clock_out: clockOut, open_shift: shift } });
    const { kind, long_span_confirmed } = route.request().postDataJSON() as { kind: Kind; long_span_confirmed?: boolean };
    sent.push(kind);
    await held("post");
    if (kind === "CLOCK_OUT" && ended && !long_span_confirmed) {
      shift = ended;
      return route.fulfill({ status: 409, json: { error: { code: "attendance.refuse.long_shift", message: "the clock-in is long ago" } } });
    }
    shift = undefined;
    items = [record(kind), ...items];
    return route.fulfill({ json: { ...items[0], after_close: closed } });
  });
  await page.goto(`${server.resolvedUrls!.local[0]}clock-test?${fast}`);
  const button = (kind: Kind) => page.getByRole("button", { name: label(kind), exact: true });
  /** Lets `minutes` pass on the server, then reloads the page. */
  const reload = async (minutes: number) => {
    items = items.map(r => ({ ...r, occurred_at: new Date(Date.parse(r.occurred_at) - minutes * 60_000).toISOString() }));
    await page.reload();
  };
  return { sent, button, reload, months: () => months, release: () => waiting.splice(0).forEach(go => go()) };
}
test("one press is one event, and a second one just after clocking in asks before it clocks out", async () => {
  const { sent, button, months, release } = await desk({ hold: ["post"] });
  const box = (await button("CLOCK_IN").boundingBox())!;
  const [x, y] = [box.x + box.width / 2, box.y + box.height / 2];
  await page.mouse.click(x, y);
  await expect.poll(() => sent).toEqual(["CLOCK_IN"]);
  await page.mouse.click(x, y);
  const before = months();
  release();
  await expectElement(button("CLOCK_OUT")).toBeVisible();
  expect(sent).toEqual(["CLOCK_IN"]);
  // What the page says of the day was read again with it.
  expect(months()).toBeGreaterThan(before);
  await page.mouse.click(x, y);
  const asked = page.getByRole("dialog");
  await expectElement(asked).toBeVisible();
  expect(sent).toEqual(["CLOCK_IN"]);
  await pressEscapeIn(page, asked);
  await expectElement(asked).toHaveCount(0);
  await button("CLOCK_OUT").click();
  await asked.getByRole("button", { name: t("me.attendance.records.clockOut") }).click();
  await expect.poll(() => sent).toEqual(["CLOCK_IN", "CLOCK_OUT"]);
  release();
  await expectElement(button("CLOCK_IN")).toBeVisible();
});

test("the next record is offered once a press on it counts, not while the rest of the day is still being read", async () => {
  const { sent, button, release } = await desk({ hold: ["month"] });
  await button("CLOCK_IN").click();
  await expectElement(page.locator("#read")).toHaveText("1");
  // Named the next record here, the button would take a press on it and do nothing.
  await expectElement(button("CLOCK_IN")).toHaveAttribute("aria-disabled", "true");
  release();
  await button("CLOCK_OUT").click();
  await expectElement(page.getByRole("dialog")).toBeVisible();
  expect(sent).toEqual(["CLOCK_IN"]);
});

test("a second press before the page has drawn the first one as under way sends nothing", async () => {
  const { sent, button, release } = await desk({ hold: ["post"] });
  await button("CLOCK_IN").evaluate(async (el: HTMLElement) => {
    el.click();
    // Lets everything the press started run, but no timer and so no drawing.
    for (let i = 0; i < 50; i++) await null;
    el.click();
  });
  await expect.poll(() => sent).toEqual(["CLOCK_IN"]);
  release();
  await expectElement(button("CLOCK_OUT")).toBeVisible();
  expect(sent).toEqual(["CLOCK_IN"]);
});

test.each([
  ["CLOCK_IN", "CLOCK_OUT", 0],
  ["CLOCK_OUT", "CLOCK_IN", 0],
  // Fifteen minutes ahead, the record just made looks old: the page still knows it was just pressed.
  ["CLOCK_IN", "CLOCK_OUT", 15],
  ["CLOCK_OUT", "CLOCK_IN", 15],
] as const)("a press just after a %s asks before it records a %s, on a clock %i minutes fast too", async (first, second, fast) => {
  const { sent, button } = await desk({ records: first === "CLOCK_OUT" ? [{ kind: "CLOCK_IN", minutesAgo: 540 }] : [], fast });
  await button(first).click();
  await button(second).click();
  const asked = page.getByRole("dialog");
  await expectElement(asked).toContainText(t(`me.attendance.clock.soon.${first}`, { time: "" }).trim());
  expect(sent).toEqual([first]);
  await asked.getByRole("button", { name: label(second) }).click();
  await expect.poll(() => sent).toEqual([first, second]);
});

test.each([["CLOCK_IN", "CLOCK_OUT"], ["CLOCK_OUT", "CLOCK_IN"]] as const)("later than ten minutes after a %s, a %s stays one press", async (last, next) => {
  const { sent, button } = await desk({ records: [{ kind: last, minutesAgo: 11 }] });
  await button(next).click();
  await expect.poll(() => sent).toEqual([next]);
  await expectElement(page.getByRole("dialog")).toHaveCount(0);
});

// The page is read again with nothing in memory: only the last press still says how far this computer's clock is off.
test.each([
  [15, 0, "asks before it clocks out"],
  [-15, 11, "clocks out in one press"],
] as const)("on a clock %i minutes off, a page reloaded %i minutes after clocking in %s", async (...[fast, minutes]) => {
  const { sent, button, reload } = await desk({ fast });
  await button("CLOCK_IN").click();
  await expectElement(button("CLOCK_OUT")).toBeVisible();
  await reload(minutes);
  await button("CLOCK_OUT").click();
  const asked = page.getByRole("dialog");
  if (minutes < 10) await expectElement(asked).toContainText(t("me.attendance.clock.soon.CLOCK_IN", { time: "" }).trim());
  else await expect.poll(() => sent).toEqual(["CLOCK_IN", "CLOCK_OUT"]);
  await expectElement(asked).toHaveCount(minutes < 10 ? 1 : 0);
  expect(sent).toHaveLength(minutes < 10 ? 1 : 2);
});

test("a press in a closed month is kept, and its receipt says that HR takes it over", async () => {
  const { sent, button } = await desk({ closed: true });
  await button("CLOCK_IN").click();
  await expectElement(page.getByText(t("me.attendance.records.recordedAfterClose", { kind: t("me.attendance.recordKind.CLOCK_IN") }))).toBeVisible();
  expect(sent).toEqual(["CLOCK_IN"]);
  await expectElement(button("CLOCK_OUT")).toBeVisible();
});

const ended = { work_date: "2026-11-09", missing_out: true, next: "CLOCK_IN" };
const longAgo = { records: [{ kind: "CLOCK_IN" as const, minutesAgo: 1435 }], shift: { ...ended, missing_out: false, next: "CLOCK_OUT" }, ended };
const missedLate = () => page.getByText(t("me.attendance.clock.missedLate", { date: fmtDateShortWeekday(ended.work_date) }));

test("a clock-out pressed a day late says why it was not recorded, and the page turns to the next clock-in", async () => {
  const { sent, button } = await desk(longAgo);
  await button("CLOCK_OUT").click();
  const refusal = page.getByText(t("attendance.refuse.long_shift"));
  await expectElement(refusal).toBeVisible();
  await expectElement(missedLate()).toBeVisible();
  await button("CLOCK_IN").click();
  await expect.poll(() => sent).toEqual(["CLOCK_OUT", "CLOCK_IN"]);
  await expectElement(page.getByText(t("me.attendance.records.recorded", { kind: t("me.attendance.recordKind.CLOCK_IN") }))).toBeVisible();
  await expectElement(refusal).toHaveCount(0);
});

test("whoever is at work that long clocks out all the same, once they say that they leave only now", async () => {
  const { sent, button } = await desk({ ...longAgo, shift: ended });
  await expectElement(missedLate()).toBeVisible();
  await button("CLOCK_OUT").click();
  const asked = page.getByRole("dialog");
  await expectElement(asked).toContainText(fmtDateShortWeekday(ended.work_date));
  expect(sent).toEqual([]);
  await asked.getByRole("button", { name: label("CLOCK_OUT") }).click();
  await expectElement(page.getByText(t("me.attendance.records.recorded", { kind: t("me.attendance.recordKind.CLOCK_OUT") }))).toBeVisible();
  expect(sent).toEqual(["CLOCK_OUT"]);
  await expectElement(missedLate()).toHaveCount(0);
  await expectElement(button("CLOCK_OUT")).toHaveCount(0);
});

test("the button's place is held until the grant and the records are read, so nothing lands where its neighbour was", async () => {
  const { button, release } = await desk({ hold: ["access", "records"] });
  const neighbour = page.getByRole("link");
  // Its text and the button's take another width when the font arrives, which they ask for once they are laid out.
  await neighbour.waitFor();
  await page.evaluate(() => document.fonts.ready.then(() => undefined));
  const before = (await neighbour.boundingBox())!;
  await expectElement(button("CLOCK_IN")).toHaveCount(0);
  release();
  await expectElement(button("CLOCK_IN")).toBeVisible();
  expect((await neighbour.boundingBox())!.x).toBeCloseTo(before.x, 0);
});

test("without clock-out from here the button stays with its reason, and a missed one names the day and who corrects it", async () => {
  const shift = { work_date: "2026-11-09", missing_out: true, next: "CLOCK_OUT" };
  const { sent, button } = await desk({ records: [{ kind: "CLOCK_IN", minutesAgo: 700 }], shift, clockOut: false });
  const missed = t("me.attendance.clock.missed", { date: fmtDateShortWeekday(shift.work_date) });
  await expectElement(page.getByText(missed)).toBeVisible();
  await expectElement(button("CLOCK_OUT")).toHaveAttribute("aria-disabled", "true");
  await expectElement(button("CLOCK_OUT")).toHaveAccessibleDescription(missed);
  await button("CLOCK_OUT").click({ force: true });
  expect(sent).toEqual([]);
  // Too long ago for the next record: still nothing but the clock-in is offered.
  await desk({ ...longAgo, shift: ended, clockOut: false });
  await expectElement(button("CLOCK_IN")).toBeVisible();
  await expectElement(button("CLOCK_OUT")).toHaveCount(0);
});
