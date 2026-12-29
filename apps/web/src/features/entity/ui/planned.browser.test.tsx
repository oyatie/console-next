// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect as dom, type Browser, type Page } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { afterAll, beforeAll, beforeEach, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { browserEngine, browserTestOptimizeDeps, openBrowserTestPage } from "../../../lib/browser-test";
import { INFO_LABEL } from "../present";

const DAY = "2099-03-01";
const [MOVE, FIRST] = ["2099-06-01", "2026-01-01"];
type State = { version: number; effective_from: string; [k: string]: unknown };
type Dated = { current: State; scheduled: State[]; newest_version: number };
const state = (version: number, effective_from: string, over: object = {}): State => ({ version, effective_from, status: "CONTINUING", ...over });
const phone = (display: string) => ({ value: `+82${display.replaceAll("-", "").slice(1)}`, display });
/** A company, its certificate and its workplace, each with what `planned` gives it ahead. */
const record = (planned: { entity?: State[]; registration?: State[]; workplace?: State[] }, manage = true) => {
  const dated = (current: State, scheduled: State[] = []): Dated => ({ current, scheduled, newest_version: 1 + scheduled.length });
  return {
    id: "e", biz_kind: "CORPORATION", can_manage: manage, as_of: FIRST, identity_problems: [], name_reviews: [],
    regular_workers: { value: null, status: "HOLD", live_headcount: 0, missing: [], basis: "LSA_DECREE_7_2" },
    ...dated(state(1, FIRST, { name: "Nuri", representatives: ["R"], directors: [], main_phone: phone("02-555-0100") }), planned.entity),
    registrations: [{ id: "r", closed_on: null, brn: null, verification: { status: "UNVERIFIED" }, ...dated(state(1, FIRST, { business_types: [] }), planned.registration) }],
    workplaces: [{ id: "w", registration_id: null, is_abstract: false, can_manage: manage, withholding: {}, insurance: [], opened_on_basis: "ENTERED", ...dated(state(1, FIRST, { name: "HQ", opened_on: FIRST, phone: phone("02-555-0177") }), planned.workplace) }],
  };
};

let server: ViteDevServer;
let browser: Browser;
let page: Page;
let e: ReturnType<typeof record>;
let refusal: string | null = null;
const sent: { path: string; body: { effective_from: string; [k: string]: unknown } }[] = [];

/** What the server does with a press: the day goes and the state that stands is written again; a change is planned. */
function write(path: string, body: { effective_from: string }) {
  const of = (path.includes("workplaces") ? e.workplaces[0] : path.includes("registrations") ? e.registrations[0] : e) as Dated;
  of.newest_version += 1;
  if (path.endsWith("withdraw")) of.scheduled = of.scheduled.filter((x) => x.effective_from !== body.effective_from);
  else of.scheduled = [...of.scheduled, { ...of.current, ...body, phone: phone("02-555-0178"), version: of.newest_version }];
}

beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({
    configFile: false, cacheDir: ".cache/use-planned-test", logLevel: "error",
    optimizeDeps: browserTestOptimizeDeps, resolve: { dedupe: ["react", "react-dom"] },
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false },
    plugins: [{
      name: "use-planned-test",
      resolveId: (id) => id === "/planned-test.tsx" ? "\0planned-test.tsx" : undefined,
      load: (id) => id === "\0planned-test.tsx" ? `
        import { createElement as h } from 'react';
        import { createRoot } from 'react-dom/client';
        import { QueryClient, QueryClientProvider, useQuery } from '@tanstack/react-query';
        import { createRootRoute, createRouter, RouterProvider } from '@tanstack/react-router';
        import { loadCatalog } from '@console/i18n';
        import { entityQuery } from '/apps/web/src/features/entity/api.ts';
        import { CertCard } from '/apps/web/src/features/entity/ui/record-cert-card.tsx';
        import { RegistryCard } from '/apps/web/src/features/entity/ui/record-registry-card.tsx';
        import { VatCard } from '/apps/web/src/features/entity/ui/record-vat-card.tsx';
        import { lockOf, RecordLockProvider } from '/apps/web/src/features/entity/ui/use-record-lock.ts';
        import { EntityPlanProvider } from '/apps/web/src/features/entity/ui/entity-plan.tsx';
        import { WorkplaceFacts } from '/apps/web/src/features/entity/ui/workplace-facts.tsx';
        import '/apps/web/src/app.css';
        await loadCatalog('ko');
        function Record() {
          const e = useQuery(entityQuery('e')).data;
          return e && h(RecordLockProvider, { value: lockOf(e) }, h(EntityPlanProvider, { e },
            h('main', null, h('section', { 'aria-label': 'workplace' }, h(WorkplaceFacts, { e, w: e.workplaces[0] })),
              h(CertCard, { e, r: e.registrations[0], act: {}, operating: true }), h(RegistryCard, { e, act: {} }), h(VatCard, { e, act: {} }))));
        }
        const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
        const router = createRouter({ routeTree: createRootRoute({ component: Record }) });
        createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client }, h(RouterProvider, { router })));
      ` : undefined,
    }],
  });
  await server.listen();
  browser = await browserEngine().launch();
  page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  await page.route((url) => !url.pathname.includes(".") && !url.pathname.startsWith("/@"), (route) => route.fulfill({
    contentType: "text/html", body: '<html lang="ko"><title>Record</title><div id="root"></div><script type="module" src="/planned-test.tsx"></script></html>',
  }));
  await page.route((url) => url.pathname.startsWith("/api/"), (route) => {
    const [path, method] = [new URL(route.request().url()).pathname, route.request().method()];
    if (method === "GET") return path === "/api/v1/legal-entities/e" ? route.fulfill({ json: e }) : route.fulfill({ status: 404, json: { error: { code: "not_found", message: "" } } });
    const body = route.request().postDataJSON();
    sent.push({ path, body });
    if (refusal) return route.fulfill({ status: 409, json: { error: { code: refusal, message: "refused" } } });
    write(path, body);
    return path.endsWith("withdraw") ? route.fulfill({ status: 204 }) : route.fulfill({ json: {} });
  });
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });
beforeEach(() => { sent.length = 0; refusal = null; });

const open = async (planned: Parameters<typeof record>[0], manage?: boolean) => {
  e = record(planned, manage);
  await openBrowserTestPage(page, server.resolvedUrls!.local[0]!, page.getByRole("heading", { name: t("entityRecord.registry.title") }));
};
const line = (day: string, value: string) => page.getByText(t("entityRecord.planned.value", { date: fmtDate(day), value }), { exact: true });
const verb = (count: number) => t("entityRecord.planned.withdraw", { count });
const press = (day: string, count = 1) => page.getByRole("button", { name: t("entityRecord.planned.withdrawOf", { date: fmtDate(day), verb: verb(count) }), exact: true });
const toast = () => page.getByRole("status");
const renamed = { name: "New HQ", opened_on: FIRST, phone: phone("02-555-0178") };

test("a planned change stands under each value it changes, and one press takes its day back", async () => {
  await open({ workplace: [state(2, DAY, renamed)] });
  await dom(line(DAY, "New HQ")).toBeVisible();
  await dom(line(DAY, "02-555-0178")).toBeVisible();
  // Two facts change on that day, and the press says that both go.
  await dom(press(DAY, 2)).toHaveCount(2);
  await dom(press(DAY, 2).first()).toHaveText(verb(2));
  await press(DAY, 2).last().focus();
  await page.keyboard.press("Enter");
  await dom(toast()).toContainText(`${t("entityRecord.planned.withdrawn", { date: fmtDate(DAY) })} · ${INFO_LABEL.name()}, ${INFO_LABEL.phone()}`);
  await dom(line(DAY, "New HQ")).toHaveCount(0);
  await dom(page.getByRole("button", { name: t("uiRecordActions.of", { field: INFO_LABEL.phone(), verb: t("uiRecordActions.edit") }), exact: true })).toBeFocused();
  expect(sent).toEqual([{ path: "/api/v1/workplaces/w/planned-change/withdraw", body: { effective_from: DAY, expected_version: 2 } }]);
});

test("the undo plans the same change again, against the version the press left", async () => {
  await open({ workplace: [state(2, DAY, renamed)] });
  await press(DAY, 2).first().click();
  await toast().getByRole("button", { name: t("uiReceipt.undoApplied") }).click();
  await dom(toast()).toContainText(t("entityRecord.planned.restored", { date: fmtDate(DAY) }));
  await dom(toast().getByRole("button", { name: t("uiReceipt.undoApplied") })).toHaveCount(0);
  await dom(line(DAY, "New HQ")).toBeVisible();
  expect(sent[1]).toEqual({ path: "/api/v1/workplaces/w", body: expect.objectContaining({ name: "New HQ", phone: "+8225550178", effective_from: DAY, expected_version: 3, reason_code: "CHANGE" }) });
});

test("of two planned days only the last can be taken back, and then the other", async () => {
  await open({ workplace: [state(2, DAY, { ...renamed, phone: phone("02-555-0177") }), state(3, MOVE, renamed)] });
  await dom(line(DAY, "New HQ")).toBeVisible();
  await dom(press(DAY)).toHaveCount(0);
  await press(MOVE).click();
  await dom(line(MOVE, "02-555-0178")).toHaveCount(0);
  await dom(press(DAY)).toHaveCount(1);
});

test("a day that has come is refused in its own words", async () => {
  await open({ workplace: [state(2, DAY, renamed)] });
  refusal = "planned_change_gone";
  await press(DAY, 2).first().click();
  await dom(page.getByRole("alert")).toContainText(t("entity.refused.planned_change_gone"));
  await dom(toast().filter({ hasText: t("entityRecord.planned.withdrawn", { date: fmtDate(DAY) }) })).toHaveCount(0);
});

test("the company's and the certificate's planned changes are taken back the same way", async () => {
  await open({
    entity: [state(2, DAY, { name: "Nuri", representatives: ["R"], directors: [], main_phone: phone("02-555-0101"), vat_unit_mode: "UNIT_TAXATION", vat_unit_mode_basis: "SINGLE" })],
    registration: [state(2, DAY, { business_types: [], e_invoice_email: "tax@nuri.example" })],
  });
  // The filing unit follows from the certificate: it is shown, and counts for no press of its own.
  await dom(line(DAY, t("entity.vat.UNIT_TAXATION"))).toBeVisible();
  await dom(press(DAY)).toHaveCount(2);
  for (const value of ["02-555-0101", "tax@nuri.example"]) await page.locator(".row").filter({ has: line(DAY, value) }).getByRole("button").click();
  await dom(line(DAY, "tax@nuri.example")).toHaveCount(0);
  await dom(press(DAY)).toHaveCount(0);
  expect(sent.map((x) => x.path)).toEqual(["/api/v1/legal-entities/e/planned-change/withdraw", "/api/v1/business-registrations/r/planned-change/withdraw"]);
});

test("what has no row of its own is said in one more", async () => {
  await open({ registration: [state(2, DAY, { business_types: [], status: "SUSPENDED" })], workplace: [state(2, DAY, { name: "HQ", opened_on: FIRST, phone: phone("02-555-0177"), main_product: null, is_construction_site: true })] });
  const from = t("entityRecord.history.from", { date: fmtDate(DAY) });
  await dom(page.getByText(from, { exact: true })).toBeVisible();
  await dom(page.getByText(from).filter({ hasText: t("workplace.field.status") })).toBeVisible();
  await dom(press(DAY)).toHaveCount(2);
});

test("a reader who may not change the record sees the plan without its press", async () => {
  await open({ workplace: [state(2, DAY, renamed)] }, false);
  await dom(line(DAY, "New HQ")).toBeVisible();
  await dom(press(DAY, 2)).toHaveCount(0);
});
