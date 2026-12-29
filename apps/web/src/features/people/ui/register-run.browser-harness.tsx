// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, beforeEach } from "vitest";
import { expect as element } from "@playwright/test";
import { i18n, loadCatalog, t } from "@console/i18n";
import { type Page, platformFromAddress, startFixtureServer } from "../../../lib/browser-test";

const [fixture] = Object.values(import.meta.glob<string>("./register-keys.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
type Sent = { name: string; idempotency_key: string; org_unit_id?: string; base_pay_won?: number; contract_end_date?: string; duplicate_override?: { candidate_ids: string[]; reason_code?: string; note?: string } };
export type Reply = { status: number; json: unknown };
export const created = (sent: Sent): Reply => ({ status: 201, json: { employee: { id: sent.idempotency_key, name: sent.name, employee_number: "E-000001", updated_at: "2026-11-19T00:00:00Z" }, warnings: [] } });
export const refused = (status: number, code: string, rest: object = {}): Reply => ({ status, json: { error: { code, message: "", ...rest } } });
export const mayBe = (sent: Sent) => refused(409, "duplicate_candidate", { refusals: [{ employee_id: "held", status: "ACTIVE", employee_number: "7", name: sent.name, basis: "name_birth_date" }] });

/** One company with one workplace and two teams, as the three reads give it. */
const TEAMS = [{ id: "u1", name: "Assembly 1" }, { id: "u2", name: "Assembly 2" }, { id: "u3", name: "Quality" }];
const COMPANY: Record<string, object> = {
  "org-units": { items: [{ id: "s1", name: "Seoul office", kind: "SITE", status: "ACTIVE", headcount: 9, parentId: null }, ...TEAMS.map(team => ({ ...team, kind: "DEPARTMENT", status: "ACTIVE", headcount: 4, parentId: "s1" }))] },
  "legal-entities": { items: [{ id: "e1", current: { name: "Example Precision" }, workplaces: [{ id: "w1", default_branch_id: "b1", current: { name: "Seoul office" } }] }] },
  "org-structure": { entities: [{ id: "e1", kind: "LEGAL_ENTITY", children: [{ id: "w1", kind: "WORKPLACE", org_unit_id: "s1", children: TEAMS.map(({ id }) => ({ id, kind: "DEPARTMENT", org_unit_id: id, children: [] })) }] }] },
};
const WHOLE = { is_ops: true, entries: [] };
/** A registrar for one company of the tenant. */
export const PART = { is_ops: false, entries: [{ domain: "hr_basic", level: "edit", enforcement: "ENFORCED", scope: { kind: "LEGAL_ENTITY" } }] };

/** What the server says to the page, written by each test. */
export const api = {
  reply: created as (sent: Sent) => Reply | Promise<Reply>,
  /** Everyone sent to be registered, in order. */
  sent: [] as Sent[],
  /** `null`: the server never answers. */
  undo: (_id: string): Reply | null | Promise<Reply | null> => ({ status: 200, json: {} }),
  access: WHOLE as object, phase: "OPERATING", places: async () => 200,
};
beforeEach(async () => {
  Object.assign(api, { reply: created, sent: [], undo: () => ({ status: 200, json: {} }), access: WHOLE, phase: "OPERATING", places: async () => 200 });
  await loadCatalog("ko");
  i18n.set("ko");
});
export let page: Page, url: string;
let close: (() => Promise<void>) | undefined;
beforeAll(async () => {
  await loadCatalog("ko");
  // Files that run side by side each build their own cache.
  ({ url, page, close } = await startFixtureServer(`register-run-${process.env.VITEST_POOL_ID}`));
  await platformFromAddress(page);
  // `held`: a page still held as it opens, beside something else to focus.
  await page.route("**/register-run-test*", route => route.fulfill({ contentType: "text/html", body: `<!doctype html><html lang="ko"><title>Register</title><body>${route.request().url().includes("held") ? "<p tabindex=\"0\">Elsewhere</p><div id=\"root\" inert></div>" : "<div id=\"root\"></div>"}<script type="module" src="${fixture}"></script></body></html>` }));
  await page.route("**/api/v1/**", route => route.fulfill({ json: { items: [], entities: [], total: 0, limit: 100, offset: 0, next_cursor: null } }));
  await page.route("**/api/v1/access/me", route => route.fulfill({ json: api.access }));
  await page.route("**/api/v1/onboarding/checklist", route => route.fulfill({ json: { phase: api.phase, steps: [] } }));
  for (const [read, json] of Object.entries(COMPANY)) await page.route(`**/api/v1/${read}`, async route => route.fulfill({ status: await api.places(), json }));
  await page.route("**/api/v1/requests/*", route => route.fulfill(refused(404, "request_not_found")));
  await page.route("**/api/v1/employee-number-rules", route => route.fulfill({ json: [] }));
  await page.route("**/api/v1/employees/*", async route => {
    const reply = route.request().method() === "DELETE" ? await api.undo(route.request().url().split("/").at(-1)!) : { json: {} };
    return reply ? route.fulfill(reply) : route.abort();
  });
  await page.route("**/api/v1/employees", async route => {
    if (route.request().method() !== "POST") return route.fallback();
    const body = route.request().postDataJSON() as Sent;
    api.sent.push(body);
    return route.fulfill(await api.reply(body));
  });
}, 60_000);
afterAll(() => close?.());

export const cell = (n: number, field: "birth" | "hire" | "name" | "number" | "pay" | "phone" | "place" | "type") => page.getByLabel(t("register.run.cell", { n, field: t(`register.run.col.${field}`) }), { exact: true });
export const open = async (which = "run", lang = "ko", more = "") => {
  await page.goto(`${url}register-run-test?case=${which}&look=console&platform=Win32&lang=${lang}${more}`);
  const name = page.locator('input[name="name"]');
  await name.waitFor();
  await element(name).toBeFocused();
  return name;
};
export const send = () => page.keyboard.press("Control+Enter");
export const place = (n: number) => page.getByRole("combobox", { name: t("register.run.cell", { n, field: t("register.run.col.place") }), exact: true });
/** The page where the router went. */
export const at = () => page.evaluate(() => document.documentElement.dataset.at);
/** `count` people registered in a row, during setup. */
export const several = async (count: number, more?: () => Promise<void>) => {
  api.phase = "SETUP";
  await open("run", "ko", "&signed");
  for (let n = 1; n <= count; n += 1) {
    await cell(n, "name").fill(`Person ${n}`);
    await cell(n, "hire").fill("2027-01-04");
    await more?.();
    await send();
    await element(cell(n + 1, "name")).toBeFocused();
  }
};
export const total = (n: number) => element(page.locator("header, h1").locator("..").getByRole("status").filter({ hasText: t("register.run.sum", { n }) }).first()).toBeVisible();
export const undoOf = (n: number) => page.getByRole("button", { name: t("register.run.undoOf", { name: `Person ${n}` }), exact: true });
export const OK: Reply = { status: 200, json: {} };
export const undoAll = (n: number) => page.getByRole("button", { name: t("register.run.undoAll", { n }), exact: true });
/** What the page says of one person left registered. */
export const left = (n: number) => page.getByRole("alert").getByRole("listitem").filter({ hasText: `Person ${n}` });
/** Answers each undo by the number of the person; gives the numbers asked for, in order. */
export const undoing = (answer: (n: number) => ReturnType<typeof api.undo>) => {
  const asked: number[] = [];
  api.undo = id => {
    const n = api.sent.findIndex(person => person.idempotency_key === id) + 1;
    asked.push(n);
    return answer(n);
  };
  return asked;
};
/** An answer the test gives when it wants to. */
export const later = () => {
  let give!: (reply: Reply) => void;
  return { reply: new Promise<Reply>(done => { give = done; }), give: (reply: Reply) => give(reply) };
};
