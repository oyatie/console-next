// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { resolve } from "node:path";
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as expectElement, type Route } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { fmtDateShortWeekday } from "@console/i18n/format";
import { createServer, type ViteDevServer } from "vite";
import { browserTestOptimizeDeps, chromium, pressEscapeIn, type Browser } from "../../../lib/browser-test";

let server: ViteDevServer;
let browser: Browser;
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
          return h('div', null, h('div', {className:'row', style:{justifyContent:'flex-end'}}, h('a', {href:'#leave'}, 'Leave'), h(ClockButton, {clock})), h(ClockOutcome, {clock}));
        };
        createRoot(document.getElementById('root')).render(h(QueryClientProvider,{client:new QueryClient()},h(Desk)));
      ` : undefined,
      configureServer: vite => { vite.middlewares.use((req, res, next) => {
        if (req.url !== "/clock-test") return next();
        res.setHeader("Content-Type", "text/html");
        res.end('<html lang="ko"><title>Clock</title><div id="root"></div><script type="module" src="/clock-test.js"></script></html>');
      }); },
    }],
  });
  await server.listen();
  browser = await chromium.launch();
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

type Kind = "CLOCK_IN" | "CLOCK_OUT";
const label = (kind: Kind) => t(kind === "CLOCK_IN" ? "me.attendance.records.clockIn" : "me.attendance.records.clockOut");
/** The clock button over a server that keeps what it is sent; `held` answers wait to be let go. */
async function desk({ records = [], shift, clockOut = true, hold = [], fast = 0 }: { fast?: number; records?: { kind: Kind; minutesAgo: number }[]; shift?: object; clockOut?: boolean; hold?: ("access" | "records" | "post")[] }) {
  const page = await browser.newPage({ viewport: { width: 1024, height: 600 } });
  // A computer whose clock runs `fast` minutes ahead of the server's.
  await page.addInitScript(ms => { const now = Date.now; Date.now = () => now() + ms; }, fast * 60_000);
  const waiting: (() => void)[] = [];
  const held = (what: "access" | "records" | "post") => hold.includes(what) ? new Promise<void>(go => waiting.push(go)) : undefined;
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
    if (path.endsWith("/attendance/me/month")) { months += 1; return route.fulfill({ json: {} }); }
    if (!path.endsWith("/attendance-records/me")) return route.fulfill({ status: 404, json: {} });
    if (route.request().method() === "GET") await held("records");
    if (route.request().method() === "GET") return route.fulfill({ json: { items, total: items.length, console_clock_out: clockOut, open_shift: shift } });
    const { kind } = route.request().postDataJSON() as { kind: Kind };
    sent.push(kind);
    await held("post");
    items = [record(kind), ...items];
    return route.fulfill({ json: items[0] });
  });
  await page.goto(`${server.resolvedUrls!.local[0]}clock-test`);
  const button = (kind: Kind) => page.getByRole("button", { name: label(kind), exact: true });
  return { page, sent, button, months: () => months, release: () => waiting.splice(0).forEach(go => go()) };
}
test("one press is one event, and a second one just after clocking in asks before it clocks out", async () => {
  const { page, sent, button, months, release } = await desk({ hold: ["post"] });
  try {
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
  } finally { await page.close(); }
});

test.each([
  ["CLOCK_IN", "CLOCK_OUT", 0],
  ["CLOCK_OUT", "CLOCK_IN", 0],
  // Fifteen minutes ahead, the record just made looks old: the page still knows it was just pressed.
  ["CLOCK_IN", "CLOCK_OUT", 15],
  ["CLOCK_OUT", "CLOCK_IN", 15],
] as const)("a press just after a %s asks before it records a %s, on a clock %i minutes fast too", async (first, second, fast) => {
  const { page, sent, button } = await desk({ records: first === "CLOCK_OUT" ? [{ kind: "CLOCK_IN", minutesAgo: 540 }] : [], fast });
  try {
    await button(first).click();
    await button(second).click();
    const asked = page.getByRole("dialog");
    await expectElement(asked).toContainText(t(`me.attendance.clock.soon.${first}`, { time: "" }).trim());
    expect(sent).toEqual([first]);
    await asked.getByRole("button", { name: label(second) }).click();
    await expect.poll(() => sent).toEqual([first, second]);
  } finally { await page.close(); }
});

test.each([["CLOCK_IN", "CLOCK_OUT"], ["CLOCK_OUT", "CLOCK_IN"]] as const)("later than ten minutes after a %s, a %s stays one press", async (last, next) => {
  const { page, sent, button } = await desk({ records: [{ kind: last, minutesAgo: 11 }] });
  try {
    await button(next).click();
    await expect.poll(() => sent).toEqual([next]);
    await expectElement(page.getByRole("dialog")).toHaveCount(0);
  } finally { await page.close(); }
});

test("the button's place is held until the grant and the records are read, so nothing lands where its neighbour was", async () => {
  const { page, button, release } = await desk({ hold: ["access", "records"] });
  try {
    const neighbour = page.getByRole("link");
    const before = (await neighbour.boundingBox())!;
    await expectElement(button("CLOCK_IN")).toHaveCount(0);
    release();
    await expectElement(button("CLOCK_IN")).toBeVisible();
    // Within a few pixels: the font may arrive with the label.
    expect((await neighbour.boundingBox())!.x).toBeCloseTo(before.x, -1);
  } finally { await page.close(); }
});

test("without clock-out from here the button stays with its reason, and a missed one names the day and who corrects it", async () => {
  const shift = { work_date: "2026-11-09", missing_out: true, next: "CLOCK_OUT" };
  const { page, sent, button } = await desk({ records: [{ kind: "CLOCK_IN", minutesAgo: 700 }], shift, clockOut: false });
  try {
    const missed = t("me.attendance.clock.missed", { date: fmtDateShortWeekday(shift.work_date) });
    await expectElement(page.getByText(missed)).toBeVisible();
    await expectElement(button("CLOCK_OUT")).toHaveAttribute("aria-disabled", "true");
    await expectElement(button("CLOCK_OUT")).toHaveAccessibleDescription(missed);
    await button("CLOCK_OUT").click({ force: true });
    expect(sent).toEqual([]);
  } finally { await page.close(); }
});
