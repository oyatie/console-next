// SPDX-License-Identifier: LicenseRef-Proprietary
import { chromium, expect as visible, type Browser, type Locator, type Page } from "@playwright/test";
import { afterAll, beforeAll, beforeEach, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { BoardRow, DayBoard } from "../api";
import { closedText } from "../present";
import { pickerTestServer } from "../../../ui/server-picker/browser-test";

let server: Awaited<ReturnType<typeof pickerTestServer>>;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  const row = (id: string): BoardRow => ({
    employee_id: id, name: id, employee_number: id, own: false, month_state: { state: "OPEN" },
    day: { date: "2026-10-06", plan: { kind: "NO_SCHEDULE", holiday_work: false }, marks: ["NO_SCHEDULE"],
      recognition: { recorded: 0, recognised: 0, late_in: 0, early_out: 0, away: 0, regular: 0, approved: 0, early_unrecognised: 0, late_unrecognised: 0, approval_unused: 0 } },
  });
  const groups = ["판교지점 › 영업1팀", "판교지점 › 지원팀"].map((name, i) => ({
    name, unit_id: name, people: i + 2, normal: 0, no_schedule: i + 2, hidden: 0,
    marks: { blocking: i + 2, decision: 0, info: 0 }, rows: Array.from({ length: i + 2 }, (_, n) => row(`${i}-${n}`)),
  }));
  const board = { date: "2026-10-06", ledger: { people: 5 }, groups } as DayBoard;

  server = await pickerTestServer("day-detail", `
    import { createElement as h, useState } from 'react';
    import { createRoot } from 'react-dom/client';
    import { loadCatalog, t } from '@console/i18n';
    import { DayDetail } from '/apps/web/src/features/attendance/ui/day-detail.tsx';
    import { useDrafts } from '/apps/web/src/features/attendance/ui/use-drafts.ts';
    import '/apps/web/src/app.css';
    await loadCatalog('ko');
    function Fixture() {
      const store = useDrafts('day-detail-test');
      const [note, setNote] = useState(null);
      const board = ${JSON.stringify(board)};
      const shut = new URLSearchParams(location.search).get('closed');
      if (shut !== null) for (const row of board.groups.flatMap(g => g.rows)) if (!shut || row.employee_id === shut) row.month_state = {state: 'CLOSED'};
      return h('main', null, h('h1', null, 'Day detail'), h('p', {id: 'board-grammar'}, t('attendanceRecords.grammar.hint')), note && h('p', {role: 'status'}, note), h(DayDetail, {board, store, grammarHintId: 'board-grammar', writes: true, onAssign() {}, onNote: setNote}));
    }
    createRoot(document.getElementById('root')).render(h(Fixture));
  `);
  browser = await chromium.launch();
  page = await browser.newPage();
  if (process.env.E2E_CPU_THROTTLE) {
    const cdp = await page.context().newCDPSession(page);
    await cdp.send("Emulation.setCPUThrottlingRate", { rate: Number(process.env.E2E_CPU_THROTTLE) });
  }
  await page.addInitScript(() => sessionStorage.clear());
}, 60_000);
beforeEach(async () => {
  const port = (server.httpServer!.address() as { port: number }).port;
  await page.goto(`http://localhost:${port}/day-detail`);
});
afterAll(async () => { await browser?.close(); await server?.close(); });

const paste = (input: Locator, text: string) => input.evaluate((el, value) => {
  const data = new DataTransfer();
  data.setData("text/plain", value);
  el.dispatchEvent(new ClipboardEvent("paste", { bubbles: true, cancelable: true, clipboardData: data }));
}, text);

test.each(["pointer", "keyboard"])("grouped virtual detail keeps editable validation and prints every native row after %s entry", async entry => {
  const grids = page.getByRole("grid");
  await visible(grids).toHaveCount(2);
  await visible(grids.nth(0)).toHaveAttribute("aria-rowcount", "3");
  await visible(grids.nth(1)).toHaveAttribute("aria-rowcount", "4");
  const input = page.getByRole("textbox", { name: /^0-0 입력/ });
  await visible(input).toHaveAccessibleName(t("attendanceRecords.detail.inputFor", { name: "0-0" }));
  // Enter the grid as a user: fill() alone starts React Aria's deferred virtual row focus.
  if (entry === "pointer") await input.click();
  else {
    await page.getByRole("textbox", { name: "이름, 사번 검색", exact: true }).click();
    await page.keyboard.press("Tab");
    await visible(grids.first().getByRole("row").nth(1)).toBeFocused();
    for (const column of ["number", "name"]) {
      await page.keyboard.press("ArrowRight");
      await visible(grids.first().locator(`[data-key="row:0-0:${column}"]`)).toBeFocused();
    }
    await page.keyboard.press("ArrowRight");
    await visible(grids.first().getByRole("button", { name: "일정 지정", exact: true }).first()).toBeFocused();
    await page.keyboard.press("ArrowRight");
  }
  await visible(input).toBeFocused();
  const original = await input.evaluateHandle(el => {
    const state = { input: el, row: el.closest('[role="row"]'), blurs: 0 };
    el.addEventListener("blur", () => state.blurs++);
    return state;
  });
  await input.fill("+2");
  await visible(input).toBeFocused();
  await visible(input).toHaveAttribute("aria-invalid", "true");
  await visible(input).toHaveAccessibleDescription(`${t("attendanceRecords.grammar.hint")} ${t("attendanceRecords.refusal.overtime_typed")}`);
  await input.clear();
  await visible(input).not.toHaveAttribute("aria-invalid");
  await visible(input).toBeFocused();
  await page.keyboard.type("+2");
  await visible(input).toHaveValue("+2");
  await visible(input).toHaveAttribute("aria-invalid", "true");
  await visible(input).toBeFocused();
  expect(await input.evaluate((el, before) => ({
    sameInput: el === before.input, sameRow: el.closest('[role="row"]') === before.row, blurs: before.blurs,
  }), original)).toEqual({ sameInput: true, sameRow: true, blurs: 0 });
  await original.dispose();
  await input.evaluate((el: HTMLInputElement) => el.setSelectionRange(0, 0));
  await input.press("ArrowRight");
  await visible(input).toBeFocused();
  await visible.poll(() => input.evaluate((el: HTMLInputElement) => el.selectionStart)).toBe(1);
  const text = "0-0\t+2\n1-2\t+2";
  await paste(page.getByRole("textbox", { name: "이름, 사번 검색", exact: true }), text);
  await visible(page.getByText(/붙여넣은/)).toHaveCount(0);
  await paste(input, text);
  const preview = page.getByRole("dialog", { name: "붙여넣기 미리보기" });
  await visible(preview).toBeVisible();
  await visible(page.getByRole("textbox", { name: /^1-2 입력/ })).toHaveValue("");
  await preview.getByRole("button", { name: "초안에 2칸 반영" }).click();
  await visible(page.getByRole("status")).toContainText(/붙여넣은 2행.*일치 2/);
  await visible(page.getByRole("textbox", { name: /^1-2 입력/ })).toHaveValue("+2");
  const anchor = page.getByRole("textbox", { name: /^1-1 입력/ });
  await paste(grids.nth(1).getByRole("gridcell").filter({ has: anchor }), "9-17");
  await visible(preview).toBeVisible();
  await preview.getByRole("button", { name: "초안에 1칸 반영" }).click();
  await visible(anchor).toHaveValue("9-17");
  await visible(page.getByRole("textbox", { name: /^1-2 입력/ })).toHaveValue("+2");
  await page.evaluate(() => window.dispatchEvent(new Event("beforeprint")));
  const paper = page.getByRole("table", { name: "일별 · 자세히" });
  await visible(paper.locator("tbody tr[data-id]")).toHaveCount(5);
  await visible(paper.locator('th[scope="rowgroup"]')).toHaveCount(2);
  await page.evaluate(() => window.dispatchEvent(new Event("afterprint")));
  await visible(page.getByRole("textbox", { name: /^0-0 입력/ })).toHaveValue("+2");
});


test("arrow keys enter a closed-month input without allowing a draft", async () => {
  await page.goto(`${page.url()}?closed`);
  await page.getByRole("textbox", { name: "이름, 사번 검색", exact: true }).click();
  await page.keyboard.press("Tab");
  for (let column = 0; column < 4; column++) await page.keyboard.press("ArrowRight");
  const input = page.getByRole("textbox", { name: /^0-0 입력/ });
  await visible(input).toBeFocused();
  await visible(input).toHaveAttribute("readonly");
  await page.keyboard.type("9-18");
  await visible(input).toHaveValue("");
  await input.press("ArrowRight");
  await visible(input).toBeFocused();
});

test("beside people whose day takes entries, a closed person's row says so in place of the field", async () => {
  await page.goto(`${page.url()}?closed=0-0`);
  const row = page.getByRole("row").filter({ has: page.getByRole("rowheader", { name: "0-0", exact: true }) });
  await visible(row.getByText(closedText("2026-10-06"), { exact: true })).toBeVisible();
  await visible(row.getByRole("textbox")).toHaveCount(0);
  await visible(page.getByRole("textbox", { name: t("attendanceRecords.detail.inputFor", { name: "0-1" }) })).toBeEditable();
  await visible(page.getByText(closedText("2026-10-06"), { exact: true })).toHaveCount(1);
});
