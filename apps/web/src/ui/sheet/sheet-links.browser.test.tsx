// SPDX-License-Identifier: LicenseRef-Proprietary
import { chromium, expect as element, type Browser, type Locator, type Page } from "@playwright/test";
import { afterAll, afterEach, beforeAll, beforeEach, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { pickerTestServer } from "../server-picker/browser-test";

let server: Awaited<ReturnType<typeof pickerTestServer>>;
let browser: Browser;
let page: Page;
/** One for each test, still empty. */
let windows: Page[];
beforeAll(async () => {
  await loadCatalog("ko");
  server = await pickerTestServer("sheet-links", `
    import { createElement as h, useState } from 'react';
    import { createRoot } from 'react-dom/client';
    import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
    import { Link, createMemoryHistory, createRootRoute, createRouter, RouterProvider, useLocation } from '@tanstack/react-router';
    import { loadCatalog } from '@console/i18n';
    import { AssignSheet } from '/apps/web/src/features/attendance/ui/assign-sheet.tsx';
    import { IdentifierSheet } from '/apps/web/src/features/entity/ui/record-identifier-sheet.tsx';
    import { RunExportsSheet } from '/apps/web/src/features/payroll/ui/run-exports-sheet.tsx';
    import { InviteSheet } from '/apps/web/src/features/people/ui/account-invite-sheet.tsx';
    import { DockSheet } from '/apps/web/src/ui/dock-sheet/dock-sheet.tsx';
    import { Sheet } from '/apps/web/src/ui/sheet/sheet.tsx';
    import '/apps/web/src/app.css';
    await loadCatalog('ko');
    const kind = new URLSearchParams(location.search).get('kind');
    function Form({ onClose }) {
      const [pending, setPending] = useState(false);
      const [typed, setTyped] = useState('');
      window.send = setPending;
      return h(kind === 'dock' ? DockSheet : Sheet, { open: true, title: 'Form', onClose, pending, dirty: typed !== '', consequence: 'Saved at once', actions: null,
        notice: h('p', null, h(Link, { to: '/elsewhere' }, 'Elsewhere'), h('a', { href: '/elsewhere', target: '_blank', rel: 'noopener' }, 'New tab'), h('a', { href: '/sheet-links', download: 'file.html' }, 'File')) },
        h('input', { 'aria-label': 'Reason', value: typed, onChange: e => setTyped(e.target.value) }));
    }
    const none = () => {};
    const entity = { id: 'entity', current: { name: 'Example Corp' }, crn: { value: '0002110006241', display: '000211-0006241' }, registrations: [], workplaces: [] };
    function Page() {
      const { pathname } = useLocation();
      const [open, setOpen] = useState(true);
      const onClose = () => setOpen(false);
      return h('main', null, h('output', { id: 'at' }, pathname), pathname !== '/' || !open ? null
        : kind === 'identifier' ? h(IdentifierSheet, { e: entity, field: 'crn', operating: false, onClose })
        : kind === 'exports' ? h(RunExportsSheet, { detail: { run: { id: 'run', status: 'APPROVED' } }, entityLabel: 'Entity', visibleLines: [], onClose })
        : kind === 'invite' ? h(InviteSheet, { onClose, onIssued: none, onOpenAccount: none })
        : kind === 'assign' ? h(AssignSheet, { targets: [{ kind: 'LEGAL_ENTITY', id: 'entity', name: 'Entity' }], patterns: [{ id: 'office', name: 'Office', kind: 'FIXED', status: 'ACTIVE' }], onClose() {}, onAssigned() {} })
        : h(Form, { onClose }));
    }
    const router = createRouter({ routeTree: createRootRoute({ component: Page, notFoundComponent: () => null }), history: createMemoryHistory({ initialEntries: ['/'] }) });
    createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client: new QueryClient() }, h(RouterProvider, { router })));
  `);
  browser = await chromium.launch();
  windows = await Promise.all(Array.from({ length: 10 }, () => browser.newPage({ viewport: { width: 1280, height: 900 } })));
}, 60_000);
beforeEach(() => { page = windows.pop()!; });
afterEach(async () => { await page.close(); });
afterAll(async () => { await browser?.close(); await server?.close(); });

const open = (kind: string) => page.goto(`${server.resolvedUrls!.local[0]}sheet-links?kind=${kind}`);
const at = () => page.locator("#at");
/** Escape once the sheet may close: a receipt can stand a moment before the sending has ended. */
const escape = async () => {
  await element(page.getByRole("button", { name: t("uiSheet.close"), exact: true }).first()).toBeEnabled();
  await page.keyboard.press("Escape");
};
const said = (id: "composer.unsaved" | "composer.held") => page.getByText(t(id), { exact: true });

test("what became of an assignment with an unknown outcome opens at once", async () => {
  await page.route("**/api/v1/attendance/schedule/layers/preview", route => route.fulfill({ json: { people_in_scope: 1, people_changed: 1, kept: [], closed_months: [], past_from: false, night_work: false, weekly_minutes: 2400, unscheduled_after: 0, refusals: [] } }));
  await page.route("**/api/v1/attendance/schedule/layers", route => route.fulfill({ status: 500, json: { error: { code: "internal", message: "" } } }));
  await open("assign");
  const sheet = page.getByRole("dialog");
  await sheet.getByLabel(t("attendanceSchedule.assign.pattern")).selectOption("office");
  await sheet.getByRole("textbox", { name: t("attendanceSchedule.assign.from") }).fill("2030-01-07");
  await sheet.getByRole("radio", { name: new RegExp(`^${t("attendance.reason.STANDARD")}`) }).press("Space");
  await sheet.getByRole("button", { name: /1/ }).last().click();
  await sheet.getByRole("link", { name: t("requestOutcome.open"), exact: true }).click();
  await element(at()).toHaveText(/^\/requests\//);
});

test.each(["sheet", "dock"])("a link pressed while a save is under way says when it can be followed (%s)", async kind => {
  await open(kind);
  const link = page.getByRole("link", { name: "Elsewhere", exact: true });
  await element(link).toBeVisible();
  await page.evaluate(() => (window as unknown as { send: (on: boolean) => void }).send(true));
  await element(page.getByRole("button", { name: t("uiSheet.close"), exact: true })).toBeDisabled();
  await element(said("composer.held")).toHaveCount(0);
  await link.click();
  await element(said("composer.held")).toBeVisible();
  await element(at()).toHaveText("/");
  await page.evaluate(() => (window as unknown as { send: (on: boolean) => void }).send(false));
  await element(said("composer.held")).toHaveCount(0);
  await link.click();
  await element(at()).toHaveText("/elsewhere");
});

test.each(["sheet", "dock"])("a sheet that stays open after a save hears Escape again (%s)", async kind => {
  await open(kind);
  const field = page.getByLabel("Reason");
  await field.focus();
  // React Aria looks after the focus once, half a second after a dialog opened. A save comes later than that.
  await page.waitForTimeout(700);
  const send = (on: boolean) => page.evaluate(on => (window as unknown as { send: (on: boolean) => void }).send(on), on);
  await send(true);
  // The browser lets go of what the form no longer lets it reach.
  await page.waitForFunction(() => document.activeElement === document.body);
  await send(false);
  await escape();
  await element(field).toHaveCount(0);
});

test("a docked sheet hears Escape from the very moment its close button can be pressed again", async () => {
  await open("dock");
  const button = page.getByRole("button", { name: t("uiSheet.close"), exact: true });
  await element(button).toBeEnabled();
  const send = (on: boolean) => page.evaluate(on => (window as unknown as { send: (on: boolean) => void }).send(on), on);
  await send(true);
  await element(button).toBeDisabled();
  await button.evaluate(node => new MutationObserver(() => node.closest("aside")!.querySelector("h2")!
    .dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }))).observe(node, { attributeFilter: ["disabled"] }));
  await send(false);
  await element(button).toHaveCount(0);
});

test("a new tab, a download and a press with Alt keep the form, so none of them asks", async () => {
  await open("sheet");
  await page.getByLabel("Reason").fill("Typed");
  const [tab] = await Promise.all([page.waitForEvent("popup"), page.getByRole("link", { name: "New tab", exact: true }).click()]);
  await tab.close();
  await Promise.all([page.waitForEvent("download"), page.getByRole("link", { name: "File", exact: true }).click()]);
  const link = page.getByRole("link", { name: "Elsewhere", exact: true });
  await link.click({ modifiers: ["Alt"] });
  await element(said("composer.unsaved")).toHaveCount(0);
  await element(page.getByLabel("Reason")).toHaveValue("Typed");
  await link.click();
  await element(said("composer.unsaved")).toBeVisible();
  await element(at()).toHaveText("/");
  await link.click();
  await element(at()).toHaveText("/elsewhere");
});

// The request is in, so what is typed there is no longer only in the form.
const closes = async (sheet: Locator) => {
  await escape();
  await element(sheet).toHaveCount(0);
  await element(said("composer.unsaved")).toHaveCount(0);
};

test("the receipt of an accepted request opens what it names at once, and Escape closes the sheet without asking", async () => {
  await page.route("**/api/v1/legal-entities/**", route => route.fulfill({ status: 202, json: { status: "PENDING", exception_id: "exception", payload_hash: "hash" } }));
  // The receipt shows once the reads it may change are in again.
  await page.route("**/api/v1/legal-entities", route => route.fulfill({ json: { items: [], total: 0 } }));
  await open("identifier");
  const sheet = page.getByRole("dialog");
  const send = async () => {
    await sheet.getByRole("textbox", { name: t("entityRecord.id.right") }).fill("0002119999926");
    await sheet.getByRole("button", { name: t("entityRecord.id.save"), exact: true }).click();
  };
  const track = sheet.getByRole("link", { name: t("entityRecord.corrections.track"), exact: true });
  await send();
  await track.click();
  await element(at()).toHaveText("/org/entities");
  await page.reload();
  await send();
  await element(track).toBeVisible();
  await escape();
  await element(sheet).toHaveCount(0);
});

test("a downloaded file closes its sheet without asking about the purpose it was taken for", async () => {
  await page.route("**/api/v1/access/me", route => route.fulfill({ json: { is_ops: false, entries: ["view", "export"].map(level => ({ domain: "pay", enforcement: "ENFORCED", level, scope: { kind: "TENANT" } })) } }));
  await page.route("**/api/v1/payroll/runs/*/wage-ledger*", route => route.fulfill({ contentType: "text/csv", body: "a,b" }));
  await open("exports");
  const sheet = page.getByRole("dialog");
  await sheet.getByRole("textbox", { name: t("payroll.exports.purposeLabel") }).fill("Monthly close");
  await Promise.all([page.waitForEvent("download"), sheet.getByRole("button", { name: t("payroll.exports.downloadCsv"), exact: true }).click()]);
  await element(sheet.getByRole("status")).toBeVisible();
  await closes(sheet);
});

test("an account that was made closes its sheet without asking, also when its first code could not be issued", async () => {
  await page.route("**/api/v1/users", route => route.fulfill({ status: 201, json: { id: "account", display_name: "Hong", sign_in_id: "hong@example" } }));
  await page.route("**/api/v1/users/*/**", route => route.fulfill({ status: 409, json: { error: { code: "conflict", message: "" } } }));
  await open("invite");
  const sheet = page.getByRole("dialog");
  await sheet.getByRole("button", { name: t("accounts.invite.nonEmployee"), exact: true }).click();
  await sheet.getByRole("textbox", { name: t("accounts.invite.name") }).fill("Hong");
  await sheet.locator(".btn--primary").click();
  await element(sheet.getByText(t("accounts.invite.created", { name: "Hong" }))).toBeVisible();
  await closes(sheet);
});
