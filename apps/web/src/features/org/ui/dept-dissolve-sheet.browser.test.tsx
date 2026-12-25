// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { dirname } from "node:path";
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { loadCatalog, t } from "@console/i18n";
import { commitLabel } from "../../../ui/composer/actions";
import { browserTestOptimizeDeps, chromium, type Browser, type Page } from "../../../lib/browser-test";

const [fixture] = Object.values(import.meta.glob<string>("./dept-dissolve-sheet.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  await loadCatalog("en");
  server = await createServer({ configFile: false, cacheDir: ".cache/dept-dissolve-test", logLevel: "error",
    optimizeDeps: browserTestOptimizeDeps,
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [process.cwd(), dirname(realpathSync("node_modules/pretendard"))] } },
  });
  await server.listen();
  browser = await chromium.launch();
  page = await browser.newPage();
  await page.route("**/dept-dissolve-test*", route => route.fulfill({ contentType: "text/html", body: `<html lang="en"><title>Dissolve</title><div id="root"></div><script type="module" src="${fixture}"></script></html>` }));
  await page.route("**/api/v1/org-units/packing", route => route.fulfill({ json: { members: { items: [{ employeeId: "kim", name: "Kim Mina" }, { employeeId: "lee", name: "Lee Jun" }] } } }));
  await page.route("**/api/v1/access/grants", route => route.fulfill({ json: [] }));
  await page.route("**/api/v1/auth/passkey/login/start", (route) => route.fulfill({ json: { ceremony_id: "ceremony", expires_at: "2099-01-01T00:00:00Z", challenge: { publicKey: { challenge: "dGVzdA", rpId: "localhost" } } } }));
  await page.route("**/api/v1/settings", route => route.fulfill({ json: { items: [] } }));
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

const group = (to: string, count: number) => page.getByRole("region", { name: t("orgUnit.dissolve.group", { to, count }), exact: true });
const row = (name: string) => page.getByRole("row", { name: new RegExp(`^${name} `) });
const unsaved = () => page.getByRole("status").filter({ hasText: t("composer.unsaved") });
const open = () => page.locator("#open");
const load = async (hash = "") => {
  await page.goto("about:blank");
  await page.goto(`${server.resolvedUrls!.local[0]}dept-dissolve-test${hash}`);
  await element(group("Seoul office › Operations", 2)).toBeVisible();
};
const button = (name: string) => page.getByRole("button", { name, exact: true });

test("Escape closes the dissolve sheet when no one has changed where the members go", async () => {
  await load();
  await page.keyboard.press("Escape");
  await element(open()).toHaveText("closed");
});

test.each([
  ["a new destination for everyone", async () => {
    await button(t("orgUnit.dissolve.changeTo")).click();
    await row("Support").click();
    await element(group("Seoul office › Support", 2)).toBeVisible();
  }],
  ["one person sent elsewhere", async () => {
    await button(t("orgUnit.dissolve.elsewhere", { name: "Kim Mina" })).click();
    await row("Support").click();
    await element(group("Seoul office › Support", 1)).toBeVisible();
  }],
])("%s is unsaved once the tree closes: Escape warns first, then closes the dissolve sheet", async (_, change) => {
  await load();
  await change();
  await element(page.getByRole("treegrid")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await element(unsaved()).toBeVisible();
  await element(open()).toHaveText("open");
  await page.keyboard.press("Escape");
  await element(open()).toHaveText("closed");
});

test("a person sent elsewhere stays unsaved while another person's tree is open", async () => {
  await load();
  await button(t("orgUnit.dissolve.elsewhere", { name: "Kim Mina" })).click();
  await row("Support").click();
  await button(t("orgUnit.dissolve.elsewhere", { name: "Lee Jun" })).click();
  await element(page.getByRole("treegrid")).toHaveCount(1);
  await page.keyboard.press("Escape");
  await element(unsaved()).toBeVisible();
  await element(open()).toHaveText("open");
});

test.each([
  ["a person put back with everyone", async () => {
    await button(t("orgUnit.dissolve.elsewhere", { name: "Kim Mina" })).click();
    await row("Support").click();
    await button(t("orgUnit.dissolve.backToAll")).click();
    await element(button(t("orgUnit.dissolve.elsewhere", { name: "Kim Mina" }))).toBeFocused();
  }],
  ["everyone sent back to where one person was sent", async () => {
    await button(t("orgUnit.dissolve.changeTo")).click();
    await row("Support").click();
    await button(t("orgUnit.dissolve.elsewhere", { name: "Kim Mina" })).click();
    await row("Operations").click();
    await button(t("orgUnit.dissolve.changeTo")).click();
    await row("Operations").click();
  }],
])("%s leaves nothing unsaved, so Escape closes the dissolve sheet", async (_, change) => {
  await load();
  await change();
  await element(group("Seoul office › Operations", 2)).toBeVisible();
  await page.keyboard.press("Escape");
  await element(open()).toHaveText("closed");
});

test.each([
  ["a new destination for everyone", () => t("orgUnit.dissolve.changeTo"), 2],
  ["one person sent elsewhere", () => t("orgUnit.dissolve.elsewhere", { name: "Kim Mina" }), 1],
])("%s picked by Enter returns focus to the button that opened the tree, and the tree stays closed", async (_, opener, count) => {
  await load();
  await button(opener()).focus();
  await page.keyboard.press("Enter");
  await row("Support").focus();
  // Held, as a person holds a key: the button is focused before the key is let go.
  await page.keyboard.down("Enter");
  await element(button(opener())).toBeFocused();
  await page.keyboard.up("Enter");
  await element(group("Seoul office › Support", count)).toBeVisible();
  await element(page.getByRole("treegrid")).toHaveCount(0);
});

test("a person put back with everyone by Enter leaves focus on sending them elsewhere, with no tree open", async () => {
  await load();
  const elsewhere = button(t("orgUnit.dissolve.elsewhere", { name: "Kim Mina" }));
  await elsewhere.click();
  await row("Support").click();
  await element(elsewhere).toBeFocused();
  await page.keyboard.press("Shift+Tab");
  await element(button(t("orgUnit.dissolve.backToAll"))).toBeFocused();
  await page.keyboard.press("Enter");
  await element(group("Seoul office › Operations", 2)).toBeVisible();
  await element(elsewhere).toBeFocused();
  await element(page.getByRole("treegrid")).toHaveCount(0);
});

/** The sheet with one access on the department, its choice made and the reason given; `sent` fills with what is written. */
async function chosen(proves: boolean) {
  const sent: { path: string; body: unknown }[] = [];
  const grant = { id: "g1", account_display_name: "Park Jun", role_name_ko: "Approver", scope: { kind: "DEPARTMENT", node_id: "packing" } };
  const change = { id: "c1", code: "OC-1", status: "APPLIED" };
  const answers: Record<string, unknown> = {
    "/api/v1/org-changes": { ...change, status: "DRAFT" },
    "/api/v1/org-changes/c1": change,
    "/api/v1/org-changes/c1/access-moves": { moves: [] },
    "/api/v1/org-changes/c1/preflight": { ...change, status: "DRAFT", preflight: { blockers: [], receipt: "r1", warnings: [] } },
    "/api/v1/org-changes/c1/submit": change,
  };
  await page.route(/\/api\/v1\/org-changes/, (route) => {
    const path = new URL(route.request().url()).pathname;
    if (route.request().method() !== "GET") sent.push({ path, body: route.request().postDataJSON() });
    return route.fulfill({ json: answers[path] });
  });
  await page.route("**/api/v1/access/grants", (route) => route.fulfill({ json: [grant] }));
  await load(proves ? "" : "#cancelled");
  await page.getByText(t("orgUnit.dissolve.grantRescope", { to: "Operations" }), { exact: true }).click();
  await page.getByRole("textbox", { name: new RegExp(`^${t("orgUnit.gov.reason")}`) }).fill("Merge");
  await page.getByRole("button", { name: commitLabel({ kind: "orgDissolve", mode: "apply", count: 1 }) }).click();
  return sent;
}

test("what was chosen for the access is kept with the change before it is submitted", async () => {
  const sent = await chosen(true);
  await element.poll(() => sent.map((x) => x.path)).toEqual(["/api/v1/org-changes", "/api/v1/org-changes/c1/access-moves", "/api/v1/org-changes/c1/preflight", "/api/v1/org-changes/c1/submit"]);
  expect(sent[1]!.body).toMatchObject({ moves: [{ grantId: "g1", to: { kind: "DEPARTMENT", nodeId: "operations" } }], step_up: { ceremony_id: "ceremony" } });
});

test("a passkey put aside leaves the sheet as it was and writes nothing", async () => {
  const sent = await chosen(false);
  await element(page.getByRole("button", { name: commitLabel({ kind: "orgDissolve", mode: "apply", count: 1 }) })).toBeEnabled();
  await element(page.getByRole("alert")).toBeVisible();
  expect(sent).toEqual([]);
});

test("what is still missing is said once, beside the button it holds back", async () => {
  await load();
  const missing = page.getByText(t("orgUnit.gov.missingReason"));
  await element(missing).toHaveCount(1);
  const press = page.getByRole("button", { name: commitLabel({ kind: "orgDissolve", mode: "apply", count: 1 }) });
  const at = (await press.boundingBox())!, said = (await missing.boundingBox())!;
  expect(Math.abs(said.y - at.y - at.height)).toBeLessThan(24);
});

test("the inbox task saves only what was chosen, and closes when it is kept", async () => {
  const ops = { kind: "DEPARTMENT", nodeId: "operations", name: "Operations" };
  const move = { state: "NOT_MOVED", code: "undecided", accountId: "a1", roleName: "Approver", unitId: "packing", unitName: "Packing", suggested: ops, mayChoose: true };
  const moves = [{ ...move, grantId: "g1", accountName: "Park Jun" }, { ...move, grantId: "g2", accountName: "Kim Mina" }];
  const sent: unknown[] = [];
  await page.route("**/api/v1/org-changes/c1/access-moves", (route) => {
    if (route.request().method() === "PUT") sent.push(route.request().postDataJSON());
    return route.fulfill({ json: { moves } });
  });
  await page.goto("about:blank");
  await page.goto(`${server.resolvedUrls!.local[0]}dept-dissolve-test#task`);
  const verb = commitLabel({ kind: "orgAccess", mode: "assign" });
  await page.getByRole("button", { name: verb }).click();
  const dialog = page.getByRole("dialog", { name: t("orgChangeAccess.title") });
  await element(dialog.getByRole("button", { name: verb })).toBeDisabled();
  // As tall as what it holds: the actions follow the last row.
  const last = (await dialog.getByRole("listitem").last().boundingBox())!, foot = (await dialog.getByRole("button", { name: verb }).boundingBox())!;
  expect(foot.y - last.y - last.height).toBeLessThan(40);
  await dialog.getByRole("group", { name: "Kim Mina · Approver" }).getByRole("button", { name: t("orgUnit.dissolve.grantRescope", { to: "Operations" }) }).click();
  await dialog.getByRole("button", { name: verb }).click();
  await element(dialog).toHaveCount(0);
  expect(sent).toMatchObject([{ moves: [{ grantId: "g2", to: { kind: "DEPARTMENT", nodeId: "operations" } }] }]);
});
