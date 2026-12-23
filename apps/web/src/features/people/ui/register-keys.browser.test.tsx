// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { dirname } from "node:path";
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { i18n, loadCatalog, t } from "@console/i18n";
import { browserTestOptimizeDeps, chromium, type Browser, type Page, platformFromAddress } from "../../../lib/browser-test";
import { commitLabel } from "../../../ui/composer/actions";

const [fixture] = Object.values(import.meta.glob<string>("./register-keys.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({ configFile: false, cacheDir: ".cache/vite-register-keys-test", logLevel: "error",
    optimizeDeps: browserTestOptimizeDeps,
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [process.cwd(), dirname(realpathSync("node_modules/pretendard"))] } },
  });
  await server.listen();
  browser = await chromium.launch();
  page = await browser.newPage();
  await platformFromAddress(page);
  await page.route("**/register-keys-test*", route => route.fulfill({ contentType: "text/html", body: `<html lang="ko"><title>Register keys</title><div id="root"></div><script type="module" src="${fixture}"></script></html>` }));
  // The hints are drawn before any read lands; every read answers with nothing registered.
  await page.route("**/api/v1/**", route => route.fulfill({ json: { items: [], entities: [], total: 0, limit: 100, offset: 0, next_cursor: null } }));
  // The sheet reads the account's own access to know whether it registers tenant-wide.
  await page.route("**/api/v1/access/me", route => route.fulfill({ json: { is_ops: true, entries: [] } }));
  await page.route("**/api/v1/employee-number-rules", route => route.fulfill({ json: [] }));
  // A registration is taken as sent.
  await page.route("**/api/v1/employees", route => route.request().method() === "POST"
    ? route.fulfill({ status: 201, json: { employee: { id: "e1", name: route.request().postDataJSON().name, employee_number: "1", updated_at: "2026-11-19T00:00:00Z" }, warnings: [] } })
    : route.fallback());
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

// Both chords take Command or Control; each hint names the key this system's keyboard has.
const SYSTEMS = [{ platform: "Win32", next: "Ctrl+↵", close: "Ctrl+⇧↵" }, { platform: "MacIntel", next: "⌘↵", close: "⌘⇧↵" }];

test.each(SYSTEMS)("on $platform the run's entry row shows $next to save and go on, and is named with the word it shows", async ({ platform, next }) => {
  await page.goto(`${server.resolvedUrls!.local[0]}register-keys-test?case=table&platform=${platform}`);
  const save = page.getByRole("button", { name: t("register.run.save"), exact: true });
  await element(save.locator("kbd")).toHaveText(next);
  // Speech input presses a control by the word on it; the test below checks the name starts with this word in both catalogs.
  await element(save).toContainText(t("register.run.submit"));
});

// Speech input matches a spoken label against the start of the name (WCAG 2.5.3 advises the visible word first).
test("in both catalogs the row save's name starts with the word it shows", async () => {
  try {
    for (const lang of ["en", "ko"] as const) {
      await loadCatalog(lang);
      i18n.set(lang);
      expect(t("register.run.save").startsWith(t("register.run.submit")), lang).toBe(true);
    }
  } finally {
    await loadCatalog("ko");
    i18n.set("ko");
  }
});

// The Console page registers from its action bar, so the entry row holds fields only; at the table's least width,
// which 900 px reaches, each still fits its cell and stays above the least target size.
const FIT_CASES = [1440, 992, 900].flatMap(width => ["ko", "en"].flatMap(lang => ["case=run&look=console"].map(look => ({ width, at: `${look}&lang=${lang}` }))));
test.each(FIT_CASES)("at $width px the entry row's controls fit their cells ($at)", async ({ width, at }) => {
  await page.setViewportSize({ width, height: 900 });
  await page.goto(`${server.resolvedUrls!.local[0]}register-keys-test?${at}&platform=Win32`);
  const name = page.locator('tr [data-run="name"]');
  await name.waitFor();
  await page.evaluate(() => document.fonts.ready);
  const measured = await name.evaluate(input => {
    const row = input.closest("tr")!;
    let frame = row.parentElement!;
    while (getComputedStyle(frame).overflowX !== "auto") frame = frame.parentElement!;
    const inside = (inner: Element, outer: Element) => {
      const [a, b] = [inner.getBoundingClientRect(), outer.getBoundingClientRect()];
      return a.left >= b.left - 0.5 && a.right <= b.right + 0.5;
    };
    const outside = [...row.querySelectorAll("td")].flatMap(td => [...td.querySelectorAll("input, select, button")]
      .filter(control => !inside(control, td))
      .map(control => control.outerHTML.slice(0, 80)));
    // 24 px is the least target size (WCAG 2.5.8); a field squeezed under it shows no text at all.
    const narrow = [...row.querySelectorAll<HTMLElement>("input, select, button")].filter(control => control.offsetParent && control.getBoundingClientRect().width < 24).map(control => control.outerHTML.slice(0, 80));
    return { saves: row.querySelectorAll("button:has(kbd)").length, outside, narrow, scroll: frame.scrollWidth - frame.clientWidth };
  });
  expect(measured.saves).toBe(0);
  expect(measured.outside).toEqual([]);
  expect(measured.narrow).toEqual([]);
  // At 900 px the frame is narrower than the table, so the columns are at their tightest.
  if (width === 900) expect(measured.scroll).toBeGreaterThan(0);
  await page.setViewportSize({ width: 1280, height: 720 });
}, 30_000);

// The sheet draws its own register button; each names the key this system's keyboard has.
test.each(SYSTEMS)("Console look: on $platform the registration sheet's register button shows $next", async ({ platform, next }) => {
  await page.goto(`${server.resolvedUrls!.local[0]}register-keys-test?case=sheet&look=console&platform=${platform}`);
  const sheet = page.getByRole("dialog", { name: t("register.title"), exact: true });
  await element(sheet.getByRole("button", { name: t("register.run.submit"), exact: true }).locator("kbd")).toHaveText(next);
});

// The design draws one register button beside the create-more switch: the switch says the sheet goes on to the next
// employee, so the button keeps its own verb either way.
test("Console look: the register button says its verb with create-more off and on, and the switch states the mode", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}register-keys-test?case=sheet&look=console`);
  const sheet = page.getByRole("dialog", { name: t("register.title"), exact: true });
  const button = sheet.getByRole("button", { name: t("register.run.submit"), exact: true });
  const createMore = sheet.getByRole("switch", { name: t("register.createMore"), exact: true });
  for (const on of [false, true]) {
    if (on) await createMore.check();
    await element(createMore).toBeChecked({ checked: on });
    await element(button).toBeVisible();
    await element(button).toContainText(t("register.run.submit"));
  }
  // Classic's two button names (the next-employee one starts with the other) stay out of the Console sheet.
  await element(sheet.getByRole("button", { name: commitLabel({ kind: "ONBOARD", mode: "apply", count: 1 }) })).toHaveCount(0);
});

// The Console run link follows the import link, drawn the same way.
test("Console look: the registration sheet links to the run page beside the import link", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}register-keys-test?case=sheet&look=console`);
  const sheet = page.getByRole("dialog", { name: t("register.title"), exact: true });
  const run = sheet.getByRole("link", { name: t("register.run.open"), exact: true });
  await element(run).toHaveAttribute("href", "/people/run");
  await element(sheet.locator('a[href="/people/import"] + a[href="/people/run"]')).toHaveCount(1);
  expect(await run.getAttribute("class")).toBe(await sheet.getByRole("link", { name: t("register.manyShort"), exact: true }).getAttribute("class"));
});

// The foot actions are their own chunk. The sheet waits for them, so its foot never grows under the form
// (pushing the fields up) when a slow chunk lands.
test("Console look: the registration sheet opens with its foot actions in place", async () => {
  const slow = "**/register-console-footer.tsx*";
  await page.route(slow, async route => { await new Promise(done => setTimeout(done, 1000)); await route.fallback(); });
  try {
    await page.goto(`${server.resolvedUrls!.local[0]}register-keys-test?case=sheet&look=console`);
    // The first frame that draws the sheet already has the foot's link to the run page.
    const first = await page.waitForFunction(() => {
      const sheet = document.querySelector('[role="dialog"]');
      return sheet && { foot: !!sheet.querySelector('a[href="/people/run"]') };
    }, undefined, { polling: "raf" });
    expect(await first.jsonValue()).toEqual({ foot: true });
  } finally {
    await page.unroute(slow);
  }
}, 30_000);

test("in both catalogs the run link and the create-more switch have different names", async () => {
  for (const lang of ["en", "ko"] as const) {
    await loadCatalog(lang);
    i18n.set(lang);
    expect(t("register.run.open"), lang).not.toBe(t("register.createMore"));
  }
});

test.each(SYSTEMS)("Console look: on $platform the run page shows $next to register and $close to finish", async ({ platform, next, close }) => {
  await page.goto(`${server.resolvedUrls!.local[0]}register-keys-test?case=run&look=console&platform=${platform}`);
  const save = page.getByRole("button", { name: t("register.run.save"), exact: true });
  await element(save).toContainText(t("register.run.submit"));
  await element(save.locator("kbd")).toHaveText(next);
  await page.locator('[data-run="name"]').fill("Hong Gildong");
  await page.getByLabel(t("register.run.cell", { n: 1, field: t("register.run.col.hire") }), { exact: true }).fill("2026-11-19");
  await page.keyboard.press("Control+Enter");
  // Finish sits once, in the action bar beside register; the head no longer repeats it.
  const finish = page.getByRole("button", { name: t("register.run.finish"), exact: true });
  await element(finish).toHaveCount(1);
  await element(finish.locator("kbd")).toHaveText(close);
});

// The run's head leads to the other ways to register, this one current (the board's mode switch).
test("Console look: the run head links the four ways to register, this one current", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}register-keys-test?case=run&look=console&platform=MacIntel`);
  const modes = page.getByRole("navigation", { name: t("register.mode.label"), exact: true });
  await element(modes.getByRole("link")).toHaveCount(4);
  await element(modes.getByRole("link", { name: t("register.mode.run"), exact: true })).toHaveAttribute("aria-current", "page");
  await element(modes.getByRole("link", { name: t("register.mode.paste"), exact: true })).toHaveAttribute("href", "/people/import?mode=paste");
  await element(modes.getByRole("link", { name: t("register.mode.one"), exact: true })).not.toHaveAttribute("aria-current", "page");
});

// The Control caps are wider than the Command ones; each stays inside its button and the page does not scroll sideways.
// One page load per case, so each stays well inside the test budget.
const CAP_CASES = [390, 1440].flatMap(width => ["case=sheet&look=console", "case=run&look=console"].map(at => ({ width, at })));
test.each(CAP_CASES)("the wider caps fit their buttons at $width px ($at)", async ({ width, at }) => {
  await page.setViewportSize({ width, height: 900 });
  await page.goto(`${server.resolvedUrls!.local[0]}register-keys-test?${at}&platform=Win32`);
  await page.locator('[data-run="name"], [role="dialog"] input').first().waitFor();
  if (at.startsWith("case=run")) {
    await page.locator('[data-run="name"]').fill("Hong Gildong");
    await page.getByLabel(t("register.run.cell", { n: 1, field: t("register.run.col.hire") }), { exact: true }).fill("2026-11-19");
    await page.keyboard.press("Control+Enter");
    await page.getByRole("button", { name: t("register.run.finish"), exact: true }).first().waitFor();
  }
  await page.locator("button kbd", { hasText: /^Ctrl/ }).first().waitFor();
  await page.evaluate(() => document.fonts.ready);
  const caps = await page.locator("button kbd").evaluateAll(kbds => kbds.filter(k => k.textContent!.startsWith("Ctrl")).map(k => {
    const cap = k.getBoundingClientRect();
    const button = k.closest("button")!.getBoundingClientRect();
    return cap.left >= button.left && cap.right <= button.right && cap.top >= button.top && cap.bottom <= button.bottom;
  }));
  expect(caps.length).toBeGreaterThan(0);
  expect(caps).not.toContain(false);
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await page.setViewportSize({ width: 1280, height: 720 });
});

// The page a desktop gives the registration: one person from the keyboard alone, and the next at once.
const desk = async () => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto(`${server.resolvedUrls!.local[0]}register-keys-test?case=desk&look=console&platform=Win32`);
  const form = page.getByRole("region", { name: t("register.title"), exact: true });
  const name = form.locator('input[name="name"]');
  await element(name).toBeFocused();
  return { form, name, hire: form.getByRole("textbox", { name: new RegExp(`^${t("register.hire")}`) }) };
};

test("on the page, a person is registered without leaving the keyboard and the next one starts at the name", async () => {
  const { form, name, hire } = await desk();
  await page.keyboard.type("Hong Gildong");
  while (!(await hire.evaluate(el => el === document.activeElement))) await page.keyboard.press("Tab");
  await page.keyboard.type("20270104");
  const sent = page.waitForRequest(r => r.method() === "POST" && r.url().endsWith("/api/v1/employees"));
  // The date is still being typed when the chord sends it.
  await page.keyboard.press("Control+Enter");
  expect((await sent).postDataJSON()).toMatchObject({ name: "Hong Gildong", hire_date: "2027-01-04" });
  await element(form.getByRole("status").filter({ hasText: "Hong Gildong" })).toBeVisible();
  await element(name).toBeFocused();
  await element(name).toHaveValue("");
  await element(hire).toHaveValue("");
});

test("on the page, an empty send names the gaps and moves to the first, and leaving typed input asks once", async () => {
  const { form, name, hire } = await desk();
  await element(form.getByText(t("register.foot.todo", { n: 2, list: `${t("register.field.name")} · ${t("register.field.hire")}` }))).toBeVisible();
  await page.keyboard.type("Hong Gildong");
  await page.keyboard.press("Control+Enter");
  await element(hire).toBeFocused();
  await element(name).toHaveValue("Hong Gildong");
  const cancel = form.getByRole("button", { name: t("common.cancel"), exact: true });
  await cancel.click();
  await element(form.getByText(t("composer.unsaved"))).toBeVisible();
});

// The server records why a namesake is registered; the answer fills that in, so it takes one choice and the same chord,
// even before the list of reasons arrives.
test("on the page, the duplicate question takes the focus and a namesake is registered with one answer", async () => {
  const bodies: Record<string, unknown>[] = [];
  let release!: () => void;
  const answered = new Promise<void>(resolve => { release = resolve; });
  await page.route("**/api/v1/reason-codes*", async route => {
    await answered;
    await route.fulfill({ json: { domain: "exception", items: [{ domain: "exception", code: "OTHER", label_ko: "Other", label_en: "Other", requires_note: true, active: true, system: true, sort: 1 }] } });
  });
  await page.route("**/api/v1/employees", route => {
    if (route.request().method() !== "POST") return route.fallback();
    const body = route.request().postDataJSON() as Record<string, unknown>;
    bodies.push(body);
    return body.duplicate_override ? route.fallback() : route.fulfill({ status: 409, json: { error: { code: "duplicate_candidate", message: "", refusals: [{ employee_id: "held", status: "ACTIVE", employee_number: "7", name: body.name, basis: "name_birth_date" }] } } });
  });
  const { form, hire } = await desk();
  await page.keyboard.type("Hong Gildong");
  await hire.fill("2027-01-04");
  await page.keyboard.press("Control+Enter");
  const answers = form.getByRole("radiogroup", { name: new RegExp(`^${t("register.dup.choice")}`) });
  await element(answers.getByRole("radio").first()).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await element(answers.getByRole("radio").nth(1)).toBeChecked();
  release();
  await element(form.getByRole("textbox", { name: new RegExp(`^${t("people.duplicate.note")}`) })).toHaveValue(t("register.dup.noteDefault"));
  await page.keyboard.press("Control+Enter");
  await element(form.getByRole("status").filter({ hasText: "Hong Gildong" })).toBeVisible();
  await element(answers).toHaveCount(0);
  expect(bodies).toHaveLength(2);
  expect(bodies[1]).toMatchObject({ duplicate_override: { candidate_ids: ["held"], reason_code: "OTHER", note: t("register.dup.noteDefault") } });
});

test("on the page, a refused field is named in a summary that keeps the focus, and its link leads to the field", async () => {
  await page.route("**/api/v1/employees", route => route.request().method() === "POST"
    ? route.fulfill({ status: 422, json: { error: { code: "validation", message: "", errors: [{ field: "name", code: "validation" }] } } })
    : route.fallback());
  const { form, name, hire } = await desk();
  await page.keyboard.type("Hong Gildong");
  await hire.fill("2027-01-04");
  await page.keyboard.press("Control+Enter");
  const summary = form.locator('[data-component="error-summary"]');
  await element(summary).toBeFocused();
  await summary.getByRole("link").click();
  await element(name).toBeFocused();
  await element(name).toHaveValue("Hong Gildong");
});
