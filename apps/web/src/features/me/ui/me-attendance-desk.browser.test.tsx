// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, beforeEach, expect, test } from "vitest";
import { expect as expectElement, type Route } from "@playwright/test";
import type { components } from "@console/api/schema";
import { loadCatalog, t } from "@console/i18n";
import { fmtDateShortWeekday, fmtMinutes, fmtMonth, fmtTimeKst } from "@console/i18n/format";
import { mountBrowserModule, type MountedGallery } from "../../../lib/gallery-browser-test";
import { addDays, nextMonday, nextMonthFirst } from "../../../ui/date/days";

type S = components["schemas"];
type Kind = "CLOCK_IN" | "CLOCK_OUT";

const TODAY = "2026-11-10";
const NOW = `${TODAY}T14:00:00+09:00`;
let app: MountedGallery;
let clocks: { id: string; kind: Kind; work_date: string; occurred_at: string; state_after: string }[];
let shift: object | undefined;
/** What a day holds beside its plan. */
let worked: Record<string, Partial<S["OwnAttendanceMonth"]["days"][number]>>;
/** The months whose reads wait to be let go, or of one read alone: `schedule 2026-12`. */
let held: Map<string, (() => void)[]>;

const record = (kind: Kind, occurred_at: string) => ({ id: `${kind}-${clocks.length}`, kind, work_date: TODAY, occurred_at, state_after: kind === "CLOCK_IN" ? "CLOCKED_IN" : "OFF_DUTY" });

/** `month` in whole weeks, eight hours a weekday. */
function ownMonth(month: string): S["OwnAttendanceMonth"] {
  const days: S["OwnAttendanceMonth"]["days"] = [];
  const weeks: S["OwnAttendanceMonth"]["weeks"] = [];
  for (let monday = addDays(nextMonday(`${month}-01`), -7); monday < nextMonthFirst(`${month}-01`); monday = addDays(monday, 7)) {
    weeks.push({ week_start: monday, worked_minutes: 0, projected_minutes: 2400, standard_minutes: 2400, limit_minutes: 3120, uncounted_days: 0, tone: "OK" });
    for (let n = 0; n < 7; n++) days.push({
      date: addDays(monday, n),
      plan: n < 5 ? { kind: "WORK", holiday_work: false, shift: { start: 480, end: 1020, breaks: [], minutes: 540 } } : { kind: "REST_DAY", holiday_work: false },
      expected_minutes: 0, approved_minutes: 0, planned_overtime_minutes: 0, waiting_minutes: 0, marks: [],
      ...worked[addDays(monday, n)],
    });
  }
  return { month, days, weeks, overtime: [], corrections: [] };
}

async function serve(route: Route) {
  const url = new URL(route.request().url());
  const month = url.searchParams.get("month") ?? "";
  const waits = held.get(month) ?? held.get(`${url.pathname.split("/").at(-1)} ${month}`);
  if (waits) await new Promise<void>(go => waits.push(go));
  const json = (body: object) => route.fulfill({ json: body });
  if (url.pathname.endsWith("/release-toggles")) return json({ enabled: ["attendance-self-clock"] });
  if (url.pathname.endsWith("/users/me")) return json({ employee_id: "e1", employee_link_status: "LINKED" });
  if (url.pathname.endsWith("/attendance/me/month")) return json(ownMonth(month));
  if (url.pathname.endsWith("/attendance/me/exceptions")) return json({ items: [{ id: month, kind: "LATE", work_date: `${month}-03`, status: "OPEN", detail: `Late in ${month}` }], total: 1 });
  if (!url.pathname.endsWith("/attendance-records/me")) return route.fulfill({ status: 404, json: {} });
  if (route.request().method() === "POST") {
    clocks = [record((route.request().postDataJSON() as { kind: Kind }).kind, new Date(NOW).toISOString()), ...clocks];
    return json(clocks[0]!);
  }
  return json({ items: clocks, total: clocks.length, console_clock_out: true, open_shift: shift });
}

beforeAll(async () => {
  await loadCatalog("ko");
  app = await mountBrowserModule({
    slug: "me-attendance-desk", readySelector: "html", viewport: { width: 1440, height: 900 },
    moduleCode: `
      import { createElement as h } from "react"; import { createRoot } from "react-dom/client";
      import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
      import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from "@tanstack/react-router";
      import { loadCatalog } from "@console/i18n";
      import { MeAttendancePage } from "/apps/web/src/features/me/ui/me-attendance-page.tsx";
      import "/apps/web/src/app.css";
      await loadCatalog("ko");
      const root = createRootRoute();
      const shell = createRoute({ getParentRoute: () => root, id: "app" });
      const mine = createRoute({ getParentRoute: () => shell, path: "me/attendance", component: MeAttendancePage });
      const router = createRouter({ routeTree: root.addChildren([shell.addChildren([mine])]), history: createMemoryHistory({ initialEntries: ["/me/attendance"] }) });
      createRoot(document.getElementById("root")).render(h(QueryClientProvider, { client: new QueryClient({ defaultOptions: { queries: { retry: false } } }) }, h(RouterProvider, { router })));
    `,
  });
  await app.page.clock.setFixedTime(new Date(NOW));
  await app.page.route("**/api/v1/**", serve);
}, 60_000);
afterAll(async () => { await app?.close(); }, 60_000);
beforeEach(() => { worked = {}; clocks = []; shift = undefined; held = new Map(); });

const grid = (month: string) => app.page.getByRole("grid", { name: t("me.attendance.desk.month.title", { month: fmtMonth(month) }), exact: true });
const button = (kind: Kind) => app.page.getByRole("button", { name: t(kind === "CLOCK_IN" ? "me.attendance.records.clockIn" : "me.attendance.records.clockOut"), exact: true });
const step = (name: "attendanceRecords.toolbar.nextMonth" | "attendance.week.next") => app.page.getByRole("button", { name: t(name) });
const receipt = (kind: Kind) => app.page.locator("[data-status-dock]").getByText(t("me.attendance.records.recorded", { kind: t(`me.attendance.recordKind.${kind}`) }));
async function open(width = 1440) {
  await app.page.setViewportSize({ width, height: 900 });
  await app.page.reload();
  if (width > 1000) await expectElement(app.page.getByText("Late in 2026-11")).toBeVisible();
  // The held place of the next press gives way to its button when the records are read.
  await expectElement(button(clocks[0]?.kind === "CLOCK_IN" ? "CLOCK_OUT" : "CLOCK_IN")).toBeVisible();
}
/** Where everything in the page stands and what it says. */
const drawn = (within = "main") => app.page.locator(within).locator("*").evaluateAll(all => all.map(el => {
  const { x, y, width, height } = el.getBoundingClientRect();
  return [el.tagName, Math.round(x), Math.round(y), Math.round(width), Math.round(height), el.childElementCount ? "" : el.textContent].join(" ");
}));

test("a receipt lands at the foot of the screen, moves nothing and can be put away", async () => {
  await open();
  const places = async () => [await grid("2026-11").boundingBox(), await app.page.getByText("Late in 2026-11").boundingBox(), await button(clocks.length ? "CLOCK_OUT" : "CLOCK_IN").boundingBox()];
  const before = await places();
  await button("CLOCK_IN").click();
  await expectElement(receipt("CLOCK_IN")).toBeVisible();
  expect(await places()).toEqual(before);
  await app.page.getByRole("button", { name: t("uiReceipt.dismiss") }).click();
  await expectElement(receipt("CLOCK_IN")).toHaveCount(0);
  expect(await places()).toEqual(before);
});

test("reloaded in the middle of a working day, the page says so and offers the clock-out in one press", async () => {
  const started = `${TODAY}T07:52:00+09:00`;
  clocks = [record("CLOCK_IN", started)];
  shift = { work_date: TODAY, missing_out: false, next: "CLOCK_OUT" };
  await open();
  await open();
  const today = app.page.getByText(t("me.attendance.desk.today", { date: fmtDateShortWeekday(TODAY) })).locator("..");
  await expectElement(today).toContainText(t("me.attendance.recordState.CLOCKED_IN"));
  await expectElement(today).toContainText(`${t("me.attendance.recordKind.CLOCK_IN")} ${fmtTimeKst(started)}`);
  await expectElement(button("CLOCK_IN")).toHaveCount(0);
  await expectElement(app.page.locator("[data-status-dock]")).toHaveCount(0);
  await expectElement(app.page.getByRole("alert")).toHaveCount(0);
  shift = undefined;
  await button("CLOCK_OUT").click();
  await expectElement(receipt("CLOCK_OUT")).toBeVisible();
  expect(clocks.map(c => c.kind)).toEqual(["CLOCK_OUT", "CLOCK_IN"]);
});

test.each([
  ["month", "attendanceRecords.toolbar.nextMonth", 1],
  // From the week of the 9th: the last of November reaches into December, and the one after it leaves November.
  ["week", "attendance.week.next", 4],
] as const)("the old month stays whole, marked as loading, until the next one is there: by the %s", async (_unit, name, presses) => {
  await open();
  held.set("2026-12", []);
  for (let n = 1; n < presses; n++) await step(name).click();
  const [body, clock] = [await drawn("[data-read-region]"), await button("CLOCK_IN").boundingBox()];
  await step(name).click();
  await expect.poll(() => held.get("2026-12")!.length).toBe(2);
  const region = app.page.locator("main [data-read-region]").first();
  await expectElement(region).toHaveAttribute("aria-busy", "true");
  expect(await drawn("[data-read-region]")).toEqual(body);
  expect(await button("CLOCK_IN").boundingBox()).toEqual(clock);
  // One of its two reads alone changes nothing yet.
  const [first, second] = held.get("2026-12")!;
  held.delete("2026-12");
  first!();
  await app.page.waitForTimeout(200);
  expect(await drawn("[data-read-region]")).toEqual(body);
  second!();
  await expectElement(grid("2026-12")).toBeVisible();
  await expectElement(app.page.getByText("Late in 2026-12")).toBeVisible();
  await expectElement(region).not.toHaveAttribute("aria-busy");
  await expectElement(grid("2026-11")).toHaveCount(0);
});

test("on a phone the old month stays until the next one is there, and the clock button where it was", async () => {
  await open(390);
  held.set("month 2026-12", []);
  const table = (month: string) => app.page.getByRole("table", { name: t("me.attendance.desk.month.title", { month: fmtMonth(month) }), exact: true });
  await expectElement(table("2026-11")).toBeVisible();
  const [body, clock] = [await drawn("main table"), await button("CLOCK_IN").boundingBox()];
  await step("attendanceRecords.toolbar.nextMonth").click();
  await expect.poll(() => held.get("month 2026-12")!.length).toBe(1);
  expect(await drawn("main table")).toEqual(body);
  expect(await button("CLOCK_IN").boundingBox()).toEqual(clock);
  held.get("month 2026-12")![0]!();
  await expectElement(table("2026-12")).toBeVisible();
  await expectElement(table("2026-11")).toHaveCount(0);
});

test("on a phone nothing moves when the days, and with them the clock button, arrive", async () => {
  held.set("month 2026-11", []);
  // Figures whose notes need a line of their own.
  worked = {
    "2026-11-03": { worked_minutes: 1110, approved_minutes: 750, waiting_minutes: 690 },
    "2026-11-04": { clock: { in_minutes: 480, out_minutes: 1020 } },
  };
  await app.page.setViewportSize({ width: 390, height: 900 });
  await app.page.reload();
  const label = app.page.getByText(t("me.attendance.days.worked"), { exact: true });
  await expectElement(label).toBeVisible();
  await expect.poll(() => held.get("month 2026-11")!.length).toBe(1);
  await expectElement(button("CLOCK_IN")).toBeVisible();
  await app.page.evaluate(() => document.fonts.ready.then(() => undefined));
  const first = await app.page.locator('[data-bone="row"]').first().boundingBox();
  held.get("month 2026-11")![0]!();
  const table = app.page.locator("main table");
  await expectElement(table).toBeVisible();
  await expectElement(app.page.getByText(`${t("me.attendance.desk.status.WAITING")} ${fmtMinutes(690)}`)).not.toHaveCount(0);
  expect(Math.round((await table.boundingBox())!.y)).toBe(Math.round(first!.y));
});
