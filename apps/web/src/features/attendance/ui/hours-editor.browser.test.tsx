// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { expect } from "@playwright/test";
import { chromium, openBrowserTestPage, type Browser, type Page } from "../../../lib/browser-test";
import { pickerTestServer } from "../../../ui/server-picker/browser-test";

let server: Awaited<ReturnType<typeof pickerTestServer>>;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  server = await pickerTestServer("attendance-hours-editor", `
    import { createElement as h, useState } from 'react';
    import { createRoot } from 'react-dom/client';
    import { loadCatalog } from '@console/i18n';
    import { HoursEditor } from '/apps/web/src/features/attendance/ui/hours-editor.tsx';
    import { draftOf, hoursBody } from '/apps/web/src/features/attendance/domain/buckets.ts';
    import '/apps/web/src/app.css';
    await loadCatalog('ko');
    function Demo() {
      const [draft, onChange] = useState(draftOf());
      return h('div', null, h(HoursEditor, {draft, onChange}), h('output', {id:'wire'}, JSON.stringify(hoursBody(draft))));
    }
    createRoot(document.getElementById('root')).render(h(Demo));
  `);
  browser = await chromium.launch();
  page = await browser.newPage();
  const port = (server.httpServer!.address() as { port: number }).port;
  await openBrowserTestPage(page, `http://localhost:${port}/attendance-hours-editor`, page.locator("#wire"));
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

const wire = () => page.locator("#wire");
const chips = (n: number) => page.getByRole("list", { name: t("attendance.hours.line.chips", { n }) });
const line = (n: number) => page.getByRole("textbox", { name: new RegExp(`^${t("attendance.hours.line.label", { n })}`) });
const field = (k: "break" | "late") => page.getByRole("textbox", { name: new RegExp(`^${t(`attendance.hours.extra.${k}`)}`) });
const flag = (n: number, f: "overtime" | "night") => chips(n).getByRole("button", { name: t(`attendance.hours.flag.${f}`) });
const addLine = () => page.getByRole("button", { name: t("attendance.hours.line.add") }).click();

test("work lines send minute buckets, add up when their chips match, and take night from the times", async () => {
  await expect(wire()).toHaveText("null");
  await line(1).fill("8h");
  await expect(wire()).toHaveText(JSON.stringify({ plain: 480 }));

  await addLine();
  await line(2).fill("2h");
  await flag(2, "overtime").click();
  await expect(wire()).toHaveText(JSON.stringify({ plain: 480, overtime: 120 }));
  await expect(page.getByRole("definition").filter({ hasText: "10:00" })).toHaveCount(1);

  // A chip pressed by mistake is undone by pressing it again: the line stays where it was and keeps the focus.
  await flag(2, "overtime").focus();
  await page.keyboard.press("Space");
  await expect(flag(2, "overtime")).toHaveAttribute("aria-pressed", "false");
  await expect(flag(2, "overtime")).toBeFocused();
  await expect(line(2)).toHaveValue("2h");
  // Plain lines add up in what is sent, each still its own line.
  await expect(wire()).toHaveText(JSON.stringify({ plain: 600 }));
  await page.keyboard.press("Space");
  await expect(flag(2, "overtime")).toHaveAttribute("aria-pressed", "true");
  await expect(flag(2, "overtime")).toBeFocused();
  await expect(wire()).toHaveText(JSON.stringify({ plain: 480, overtime: 120 }));
  await flag(2, "overtime").click();
  await expect(line(2)).toHaveValue("2h");

  // Times fix where the minutes fall: night comes from them, so its chip is not a choice on that line.
  await addLine();
  // A range ending before it starts is refused as the grid refuses it; the + marks the next day.
  await line(3).fill("22-07");
  await expect(page.getByText(t("attendanceRecords.refusal.overnight_without_marker"))).toBeVisible();
  await expect(wire()).toHaveText("null");
  await line(3).fill("22-07+");
  await expect(flag(3, "night")).toBeDisabled();
  await expect(flag(3, "night")).toHaveAttribute("aria-pressed", "true");
  await flag(3, "overtime").click();
  await expect(wire()).toHaveText(JSON.stringify({ plain: 600, overtime_night: 480, overtime: 60 }));

  // A bare number in a not-worked field is minutes, as the field's unit says.
  await field("break").fill("10");
  await expect(wire()).toHaveText(JSON.stringify({ plain: 600, overtime_night: 480, overtime: 60, break: 10 }));
  await field("break").fill("1h");
  await field("late").fill("abc");
  await expect(wire()).toHaveText("null");
  await field("late").fill("30m");
  await expect(wire()).toHaveText(JSON.stringify({ plain: 600, overtime_night: 480, overtime: 60, break: 60, late: 30 }));
});
