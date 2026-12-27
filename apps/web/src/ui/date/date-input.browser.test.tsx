// SPDX-License-Identifier: LicenseRef-Proprietary
import { resolve } from "node:path";
import { realpathSync } from "node:fs";
import { loadCatalog, t } from "@console/i18n";
import { fmtDate, fmtDateInput, fmtDateShortWeekday } from "@console/i18n/format";
import { chromium, expect as expectElement, type Browser, type Page } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { afterAll, beforeAll, expect, test } from "vitest";
import { browserTestOptimizeDeps, settleFonts } from "../../lib/browser-test";

let server: ViteDevServer;
let browser: Browser;
let page: Page;

beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({
    configFile: false, cacheDir: ".cache/date-test", logLevel: "error",
    optimizeDeps: browserTestOptimizeDeps,
    resolve: { dedupe: ["react", "react-dom"] },
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [resolve("."), realpathSync("node_modules/pretendard")] } },
    plugins: [{
      name: "date-test",
      resolveId: id => id === "/date-test.js" ? "\0date-test" : undefined,
      load: id => id === "\0date-test" ? `
        import { createElement as h, StrictMode, useState } from 'react';
        import { createRoot } from 'react-dom/client';
        import { loadCatalog, t } from '@console/i18n';
        import { DateInput } from '/apps/web/src/ui/date/date-input.tsx';
        import { DateField } from '/apps/web/src/ui/date/date-field.tsx';
        import { EffectiveDateChip } from '/apps/web/src/reference/org/ui/effective-date-chip.tsx';
        import { AsOfControl } from '/apps/web/src/ui/asof-control/asof-control.tsx';
        import '/apps/web/src/app.css';
        await loadCatalog('ko');
        // The app's styles and experience, so a line that keeps its height is measured as drawn.
        document.documentElement.dataset.experience = 'console';
        function App() {
          const [value, setValue] = useState('2026-11-15');
          return h(DateInput, { value, onChange: setValue, label: '시행일', today: '2026-11-15',
            min: '2026-11-10', max: '2026-11-20', disabledDates: ['2026-11-16'] });
        }
        function AsOf() {
          const [point, setPoint] = useState({ value: '2026-11-15', knownAt: '2026-11-01T12:34:56+09:00' });
          return h(AsOfControl, { ...point, today: '2026-11-15', changeDates: ['2026-11-01', '2026-11-15'],
            onChange: (value, knownAt) => setPoint({ value, knownAt }) });
        }
        function ShortWeekday() {
          const [value, setValue] = useState('2026-11-20');
          return h('div', null,
            h(DateInput, { value, onChange: setValue, label: t('leave.date.start'), today: '2026-11-20', displayFormat: 'short-weekday' }),
            h('button', { type: 'button' }, 'outside'),
          );
        }
        function Field() {
          const [value, setValue] = useState('');
          const [min, setMin] = useState('2026-11-10');
          const [held, setHeld] = useState(false);
          return h('div', { 'data-save-held': held ? 'true' : undefined, 'data-form-value': value },
            h(DateField, { value, onChange: setValue, onInvalid: setHeld, label: 'Hire date', required: true, today: '2026-11-15', min,
              presets: [{ label: 'Today', date: '2026-11-15' }], echo: 'Registered as employed', error: value ? undefined : 'Pick a hire date' }),
            h('button', { type: 'button', onClick: () => setValue('2026-11-15') }, 'Set by the form'),
            h('button', { type: 'button', onClick: () => setValue('') }, 'Cleared by the form'),
            h('button', { type: 'button', onClick: () => setMin('2026-11-01') }, 'Allow earlier dates'),
            h('button', { type: 'button', onClick: () => { setValue(''); setMin('2026-11-01'); } }, 'Cleared with earlier dates'),
            h('button', { type: 'button', onClick: () => { setValue('2026-11-12'); setMin('2026-11-01'); } }, 'Set with earlier dates'),
          );
        }
        function EffectiveDate() {
          const [value, setValue] = useState('2026-11-15');
          return h(EffectiveDateChip, { setup: true, today: '2026-11-15', value, onChange: setValue });
        }
        function Disabled() {
          const [value, setValue] = useState('');
          return h(DateField, { value, onChange: setValue, label: 'End date', today: '2026-11-15', disabled: true,
            presets: [{ label: 'Today', date: '2026-11-15' }] });
        }
        function Answered() {
          const [value, setValue] = useState('');
          const [presses, setPresses] = useState(0);
          return h('div', null,
            h(DateField, { value, onChange: setValue, label: 'Hire date', required: true, today: '2026-11-15', suggestWeekday: true, error: value ? undefined : 'Pick a hire date' }),
            h('button', { type: 'button', className: 'btn btn--sm', onClick: () => setPresses(n => n + 1) }, 'More'),
            h('output', null, presses),
            h(DateField, { value: '2026-11-12', onChange: () => {}, label: 'End date', required: false, today: '2026-11-15' }),
          );
        }
        const cases = { '?answered': Answered, '?asof': AsOf, '?short': ShortWeekday, '?field': Field, '?chip': EffectiveDate, '?disabled': Disabled };
        createRoot(document.getElementById('root')).render(h(StrictMode, null, h(cases[location.search] ?? App)));
      ` : undefined,
      configureServer: vite => {
        vite.middlewares.use((req, res, next) => {
          if (!/^\/date-test(?:\?|$)/.test(req.url ?? "")) return next();
          res.setHeader("Content-Type", "text/html");
          res.end('<html lang="ko"><title>Date</title><div id="root"></div><script type="module" src="/date-test.js"></script></html>');
        });
      },
    }],
  });
  await server.listen();
  browser = await chromium.launch();
  page = await browser.newPage({ locale: "ko-KR", timezoneId: "Asia/Seoul" });
}, 60_000);

afterAll(async () => { await page?.close(); await browser?.close(); await server?.close(); });

test("the deferred calendar preserves bounds, blocked dates, keyboard selection and focus return", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}date-test`);
  const trigger = page.getByRole("button", { name: "달력 열기", exact: true });
  await trigger.focus();
  await trigger.press("Enter");
  const calendar = page.getByRole("dialog", { name: "날짜 선택", exact: true });
  const day = (n: number) => calendar.getByRole("button", { name: new RegExp(`2026년 11월 ${n}일`) });
  await expectElement(day(15)).toBeFocused();
  for (const n of [9, 16, 21]) await expectElement(day(n)).toHaveAttribute("aria-disabled", "true");
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("Enter");
  await expectElement(calendar).toBeVisible();
  await expectElement(page.getByRole("textbox", { name: "시행일" })).toHaveValue("2026. 11. 15.");
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("Enter");
  await expectElement(calendar).toHaveCount(0);
  await expectElement(page.getByRole("textbox", { name: "시행일" })).toHaveValue("2026. 11. 17.");
  await expectElement(trigger).toBeFocused();
});

test("the compact as-of picker keeps exact knowledge links and rejects invalid dates before returning to today", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}date-test?asof`);
  const control = page.getByRole("region", { name: "기준일", exact: true });
  const trigger = control.getByRole("button", { name: /^기준일 · / });
  await expectElement(control.getByRole("textbox")).toHaveCount(0);
  await trigger.press("Enter");
  const picker = page.getByRole("dialog", { name: "기준일", exact: true });
  const input = picker.getByRole("textbox");
  await input.fill("20260230");
  await input.press("Tab");
  await expectElement(input).toHaveAttribute("aria-invalid", "true");
  await expectElement(trigger).toContainText("2026. 11. 15.");
  await input.fill("20261101");
  // A view goes to the date once it is entered, not while it is typed.
  await expectElement(trigger).toContainText("2026. 11. 15.");
  await input.press("Enter");
  await expectElement(picker).toHaveCount(0);
  await expectElement(trigger).toBeFocused();
  await expectElement(control).toContainText("2026. 11. 01. 12:34 KST");
  await control.getByRole("button", { name: "오늘로", exact: true }).click();
  await expectElement(trigger).toContainText("2026. 11. 15.");
  await expectElement(control).not.toContainText("알려진 대로");
});

test("a refused date shows one error, why it was refused, while that line is on screen", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}date-test?field`);
  const input = page.getByRole("textbox", { name: /^Hire date/ });
  const gap = page.getByText("Pick a hire date", { exact: true });
  const height = async () => (await page.locator("#root > *").boundingBox())!.height;
  await expectElement(gap).toBeVisible();
  await settleFonts(page);
  const withGap = await height();
  await input.fill("2026-13-01");
  await input.blur();
  await expectElement(page.getByRole("alert")).toHaveText(t("uiDate.bad.month", { month: 13 }));
  await expectElement(gap).toHaveCount(0);
  await expectElement(input).toHaveAttribute("aria-invalid", "true");
  expect(await height(), "the refusal takes the gap's line").toBe(withGap);
  // Typing again hides the refusal until the next commit: the gap takes its line back, so leaving moves nothing.
  await input.fill("2026-11-1");
  await expectElement(page.getByRole("alert")).toHaveCount(0);
  await expectElement(gap).toBeVisible();
  expect(await height(), "the gap keeps the line while the text is retyped").toBe(withGap);
  // Bounds that now let the refused text in take it: the form holds the date the field shows, and nothing holds its save.
  await input.fill("2026-11-05");
  await input.blur();
  await expectElement(page.getByRole("alert")).toHaveText(t("uiDate.outOfRange"));
  await expectElement(page.locator("[data-save-held]")).toHaveCount(1);
  await page.getByRole("button", { name: "Allow earlier dates" }).click();
  await expectElement(page.getByRole("alert")).toHaveCount(0);
  await expectElement(gap).toHaveCount(0);
  await expectElement(page.locator("[data-save-held]")).toHaveCount(0);
  await expectElement(input).toHaveValue(fmtDateInput("2026-11-05"));
  await expectElement(input).not.toHaveAttribute("aria-invalid", "true");
  await input.fill("");
  await input.blur();
  await page.getByRole("button", { name: /^Today/ }).click();
  await expectElement(input).toHaveValue(fmtDateInput("2026-11-15"));
  await expectElement(page.getByText("Registered as employed")).toBeVisible();
  await expectElement(page.getByRole("alert")).toHaveCount(0);
  const withEcho = await height();
  await input.fill("2026-13-01");
  await input.blur();
  await expectElement(page.getByRole("alert")).toBeVisible();
  expect(await height(), "the refusal takes the echo's line").toBe(withEcho);
  await input.fill("");
  await input.blur();
  await expectElement(page.getByRole("alert")).toHaveCount(0);
  await expectElement(gap).toBeVisible();
  // A date set from outside ends the refusal and its hold, so the form clearing it afterwards shows its error again.
  await input.fill("2026-13-01");
  await input.blur();
  await expectElement(page.locator("[data-save-held]")).toHaveCount(1);
  await page.getByRole("button", { name: "Set by the form" }).click();
  await expectElement(input).toHaveValue(fmtDateInput("2026-11-15"));
  await expectElement(page.locator("[data-save-held]")).toHaveCount(0);
  await page.getByRole("button", { name: "Cleared by the form" }).click();
  await expectElement(input).toHaveValue("");
  await expectElement(gap).toBeVisible();
  // So does a quick pick.
  await input.fill("2026-13-01");
  await input.blur();
  await expectElement(page.locator("[data-save-held]")).toHaveCount(1);
  await page.getByRole("button", { name: /^Today/ }).click();
  await expectElement(input).toHaveValue(fmtDateInput("2026-11-15"));
  await expectElement(page.locator("[data-save-held]")).toHaveCount(0);
});

test("the form has a complete date before the field is left", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}date-test?field`);
  const input = page.getByRole("textbox", { name: /^Hire date/ });
  const form = page.locator("[data-form-value]");
  await input.pressSequentially("2026111");
  await expectElement(form).toHaveAttribute("data-form-value", "");
  await input.pressSequentially("2");
  await expectElement(form).toHaveAttribute("data-form-value", "2026-11-12");
  await expectElement(input).toHaveValue("20261112");
  await input.press("Backspace");
  await input.pressSequentially("3");
  await expectElement(form).toHaveAttribute("data-form-value", "2026-11-13");
  await input.blur();
  await expectElement(input).toHaveValue(fmtDateInput("2026-11-13"));
});

test("Escape closes the effective date with the date typed in it", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}date-test?chip`);
  const chip = page.getByRole("button", { name: new RegExp(`^${t("orgUnit.gov.date")}`) });
  await chip.click();
  const input = page.getByRole("textbox", { name: new RegExp(`^${t("orgUnit.gov.date")}`) });
  await input.fill("20250301");
  await expectElement(input).toBeVisible();
  await input.press("Escape");
  await expectElement(input).toHaveCount(0);
  await expectElement(chip).toContainText(fmtDate("2025-03-01"));
});

test("a press on what is under the field lands although the date it commits ends the field's error", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}date-test?answered`);
  await expectElement(page.getByText("Pick a hire date", { exact: true })).toBeVisible();
  const lines = page.locator("[data-hint]");
  await expectElement(lines, "a date that never had an error keeps no line").toHaveCount(0);
  await settleFonts(page);
  const hire = page.getByRole("textbox", { name: /^Hire date/ });
  await hire.fill("2026-11-12");
  await page.getByRole("button", { name: "More" }).click();
  await expectElement(page.getByText("Pick a hire date", { exact: true })).toHaveCount(0);
  await expectElement(page.getByRole("status")).toHaveText("1");
  await expectElement(lines).toHaveCount(1);
  // On a weekend the suggested weekday takes the place of the line.
  await hire.fill("2026-11-14");
  await hire.blur();
  await expectElement(page.getByRole("button", { name: t("uiDate.weekend.use", { next: fmtDate("2026-11-16", { weekday: "short" }) }) })).toBeVisible();
  await expectElement(lines).toHaveCount(0);
});

// The field passes through the form's date for one render before its effects run, so these read the settled state once.
const settled = async () => {
  await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
  return { shown: await page.getByRole("textbox", { name: /^Hire date/ }).inputValue(), form: await page.locator("[data-form-value]").getAttribute("data-form-value") };
};

test("a form that clears a date as it moves the field's bounds gets nothing handed back", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}date-test?field`);
  const input = page.getByRole("textbox", { name: /^Hire date/ });
  await input.fill("2026-11-12");
  await input.blur();
  await expectElement(page.locator("[data-form-value]")).toHaveAttribute("data-form-value", "2026-11-12");
  await page.getByRole("button", { name: "Cleared with earlier dates" }).click();
  expect(await settled()).toEqual({ shown: "", form: "" });
});

test("a date the form sets as it moves the field's bounds wins over a refused date the field showed", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}date-test?field`);
  const input = page.getByRole("textbox", { name: /^Hire date/ });
  await input.fill("2026-11-05");
  await input.blur();
  await expectElement(page.getByRole("alert")).toHaveText(t("uiDate.outOfRange"));
  await page.getByRole("button", { name: "Set with earlier dates" }).click();
  expect(await settled()).toEqual({ shown: fmtDateInput("2026-11-12"), form: "2026-11-12" });
});

test("short-weekday DateInput reverts to formatted weekday on blur without editing", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}date-test?short`);
  const input = page.getByRole("textbox", { name: t("leave.date.start") });
  await expectElement(input).toHaveValue(fmtDateShortWeekday("2026-11-20"));
  await input.focus();
  await expectElement(input).toHaveValue(fmtDateInput("2026-11-20"));
  await page.getByRole("button", { name: "outside" }).focus();
  await expectElement(input).toHaveValue(fmtDateShortWeekday("2026-11-20"));
});

test("short-weekday DateInput preserves invalid draft and alert across re-focus and blur without typing", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}date-test?short`);
  const input = page.getByRole("textbox", { name: t("leave.date.start") });
  const outside = page.getByRole("button", { name: "outside" });
  const alert = page.getByRole("alert");

  await input.focus();
  await input.fill("not-a-date");
  await outside.focus();
  await expectElement(input).toHaveValue("not-a-date");
  await expectElement(input).toHaveAttribute("aria-invalid", "true");
  await expectElement(alert).toBeVisible();

  await input.focus();
  await expectElement(input).toHaveValue("not-a-date");
  await outside.focus();
  await expectElement(input).toHaveValue("not-a-date");
  await expectElement(input).toHaveAttribute("aria-invalid", "true");
  await expectElement(alert).toBeVisible();
});

test("short-weekday DateInput keeps edit format on Enter while focused and formats on blur", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}date-test?short`);
  const input = page.getByRole("textbox", { name: t("leave.date.start") });
  const outside = page.getByRole("button", { name: "outside" });

  await input.focus();
  await input.press("Enter");
  await expectElement(input).toBeFocused();
  await expectElement(input).toHaveValue(fmtDateInput("2026-11-20"));
  await outside.focus();
  await expectElement(input).toHaveValue(fmtDateShortWeekday("2026-11-20"));

  await input.focus();
  await input.fill("20261123");
  await input.press("Enter");
  await expectElement(input).toBeFocused();
  await expectElement(input).toHaveValue(fmtDateInput("2026-11-23"));
  await outside.focus();
  await expectElement(input).toHaveValue(fmtDateShortWeekday("2026-11-23"));
});

test("short-weekday DateInput surfaces alert immediately on Enter for invalid draft", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}date-test?short`);
  const input = page.getByRole("textbox", { name: t("leave.date.start") });
  const alert = page.getByRole("alert");

  await input.focus();
  await input.fill("not-a-date");
  await input.press("Enter");
  await expectElement(input).toHaveAttribute("aria-invalid", "true");
  await expectElement(alert).toBeVisible();
});

test("a disabled date field's quick picks are off too: pressing one leaves the date unset", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}date-test?disabled`);
  const input = page.getByRole("textbox", { name: /^End date/ });
  const today = page.getByRole("button", { name: /^Today/ });
  await expectElement(input).toBeDisabled();
  await expectElement(today).toHaveAttribute("aria-disabled", "true");
  // aria-disabled keeps it focusable and pressable, so press it as a person can.
  await today.click({ force: true });
  await expectElement(input).toHaveValue("");
});
