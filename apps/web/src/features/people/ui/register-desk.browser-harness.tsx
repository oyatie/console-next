// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect as element, type Locator } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { platformFromAddress, startFixtureServer } from "../../../lib/browser-test";

const [fixture] = Object.values(import.meta.glob<string>("./register-keys.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
export type Sent = { name: string; duplicate_override?: unknown };
type Reply = { status: number; json: unknown };
/** What the server says to a registration. */
export type Answer = (sent: Sent) => Reply | Promise<Reply>;
/** The registration taken as sent. */
export const created = (sent: Sent): Reply => ({ status: 201, json: { employee: { id: "e1", name: sent.name, employee_number: "1", updated_at: "2026-11-19T00:00:00Z" }, warnings: [] } });
export const refused = (status: number, code: string, rest: object = {}): Reply => ({ status, json: { error: { code, message: "", ...rest } } });
/** One person on file the server takes for the one being registered. */
export const held = (name: string, employee_id = "held", rest: object = {}) => ({ employee_id, status: "ACTIVE", employee_number: "7", name, basis: "name_birth_date", ...rest });
export const mayBe = (...refusals: object[]) => refused(409, "duplicate_candidate", { refusals });

/** A field by the start of its name, whose end is the required or optional mark. */
export const named = (...keys: Parameters<typeof t>[0][]) => new RegExp(`^(${keys.map(key => t(key).replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join("|")})`);
export const question = (form: Locator) => form.getByRole("radiogroup", { name: named("register.dup.choice") });

type Where = "desk" | "sheet" | "run";
/** The registration form in a browser, every read empty and each registration answered by `reply`. `name` keys the dependency cache. */
export async function openRegisterDesk(name: string, reply: Answer) {
  await loadCatalog("ko");
  const { url, page, close } = await startFixtureServer(name);
  await platformFromAddress(page);
  await page.route("**/register-desk-test*", route => route.fulfill({ contentType: "text/html", body: `<html lang="ko"><title>Register</title><div id="root"></div><script type="module" src="${fixture}"></script></html>` }));
  await page.route("**/api/v1/**", route => route.fulfill({ json: { items: [], entities: [], total: 0, limit: 100, offset: 0, next_cursor: null } }));
  await page.route("**/api/v1/access/me", route => route.fulfill({ json: { is_ops: true, entries: [] } }));
  await page.route("**/api/v1/employee-number-rules", route => route.fulfill({ json: [] }));
  await page.route("**/api/v1/employees", async route => route.request().method() === "POST" ? route.fulfill(await reply(route.request().postDataJSON() as Sent)) : route.fallback());
  const said = (what: string) => page.evaluate(w => document.documentElement.dataset[w], what);
  /** A field of the run's entry row, before anyone is registered. */
  const cell = (field: "birth" | "hire" | "name") => page.getByLabel(t("register.run.cell", { n: 1, field: t(`register.run.col.${field}`) }), { exact: true });
  /** The form on the page a desktop gives it, in the sheet over the roster, or as a row of the run. */
  const open = async (which: Where = "desk") => {
    await page.goto(`${url}register-desk-test?case=${which}&look=console&platform=Win32`);
    const form = which === "run" ? page.locator("#root") : page.getByRole(which === "desk" ? "region" : "dialog", { name: t("register.title"), exact: true });
    const name = form.locator(which === "run" ? '[data-run="name"]' : 'input[name="name"]');
    await element(name).toBeFocused();
    return { form, name, hire: which === "run" ? cell("hire") : form.getByRole("textbox", { name: named("register.hire") }) };
  };
  /** One person typed and sent. */
  const typed = async (which: Where, who: string) => {
    const { form, name: field, hire } = await open(which);
    await field.fill(who);
    await hire.fill("2027-01-04");
    // The key every register button shows.
    const send = () => page.keyboard.press("Control+Enter");
    await send();
    return { form, field, send, answers: question(form) };
  };
  return { page, url, said, open, typed, cell, close };
}
