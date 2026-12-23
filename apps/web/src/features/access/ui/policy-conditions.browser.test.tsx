// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { mountBrowserModule, type MountedGallery } from "../../../lib/gallery-browser-test";

let mounted: MountedGallery;

beforeAll(async () => {
  await loadCatalog("ko");
  mounted = await mountBrowserModule({
    slug: "policy-conditions-test",
    readySelector: '[data-editor] button',
    viewport: { width: 390, height: 844 },
    moduleCode: `
      import { createElement as h, useState } from "react";
      import { createRoot } from "react-dom/client";
      import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
      import { configure } from "@console/api";
      import { loadCatalog } from "@console/i18n";
      import "/apps/web/src/app.css";
      const log = window.scenarios = [];
      window.fetch = async (input, init) => {
        const req = input instanceof Request ? input : new Request(input, init);
        if (new URL(req.url).pathname === "/api/v1/me/authz") {
          return Response.json({ org_id: "tenant", user_id: "subject", capabilities: [] });
        }
        if (!req.url.endsWith("/policy/simulate")) return Response.json({});
        const body = await req.json();
        log.push(body);
        const id = body.request.resource.resource_id;
        const outcome = { effect: "allow", errors: [], determining_policies: ["draft:example"], reason: "owner" };
        if (id === "broken") Object.assign(outcome, { effect: "deny", errors: ["type error: expected bool"] });
        if (id === "legacy") return Response.json({ outcome });
        return Response.json({ outcome, draft_updated_at: id === "stale" ? "v2" : "v1",
          current_outcome: { effect: "deny", errors: [], determining_policies: [], reason: "default" } });
      };
      configure({ baseUrl: location.origin, refresh: { kind: "cookie" }, passkeys: { get: async () => null, create: async () => null } });
      await loadCatalog("ko");
      document.documentElement.dataset.experience = "console";
      const { PolicyConditions } = await import("/apps/web/src/features/access/ui/policy-conditions.tsx");
      const { PolicySimulation } = await import("/apps/web/src/features/access/ui/policy-simulation.tsx");
      function Editor() {
        const [rows, onChange] = useState([]);
        const draft = { id: "example", updated_at: "v1", normalized_row: { resource_type: "employee", action: "view" } };
        return h("main", null,
          h("div", { "data-editor": true }, h(PolicyConditions, { rows, onChange })),
          h("output", { hidden: true }, JSON.stringify(rows)),
          h("div", { "data-example": true }, h(PolicySimulation, { draft, account: "subject", disabled: false, reload: () => {} })));
      }
      const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
      createRoot(document.getElementById("root")).render(h(QueryClientProvider, { client }, h(Editor)));
    `,
  });
}, 90_000);

afterAll(async () => mounted?.close());

test("change condition type without retaining stale values, then remove one condition", async () => {
  const { page } = mounted;
  const add = page.getByRole("button", { name: t("accessPolicies.condition.add") });
  await add.click();
  const first = page.locator("[data-editor] select").first();
  await first.selectOption("branch");
  await page.locator("[data-editor] input").fill("branch-a");
  await first.selectOption("legal_hold");
  await page.locator("[data-editor] select").nth(1).selectOption("ne");
  await page.locator("[data-editor] select").nth(2).selectOption("false");
  await add.click();
  const read = async () => JSON.parse(await page.locator("output").textContent() ?? "[]");
  const hold = { attr: "legal_hold", op: "ne", value: { kind: "bool", value: false } };
  expect(await read()).toEqual([hold, { attr: "owner", op: "eq", value: { kind: "subject_attr", value: "user_id" } }]);
  await page.getByRole("button", { name: t("accessPolicies.condition.remove", { n: 2 }) }).click();
  expect(await read()).toEqual([hold]);
  // Focus stays in the conditions, whichever one goes and whatever follows it.
  const focused = () => page.evaluate(() => document.activeElement?.textContent);
  expect(await focused()).toBe(t("accessPolicies.condition.add"));
  await add.press("Enter");
  await page.getByRole("button", { name: t("accessPolicies.condition.remove", { n: 1 }) }).press("Enter");
  expect(await read()).toHaveLength(1);
  expect(await focused()).toBe(t("accessPolicies.condition.add"));
  for (const width of [390, 1280, 1440]) {
    await page.setViewportSize({ width, height: 844 });
    for (const theme of ["light", "dark"]) {
      await page.evaluate(next => { document.documentElement.dataset.theme = next; }, theme);
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    }
  }
}, 45_000);

test("compare the same tenant example, preserve false and retire results after an edit", async () => {
  const { page } = mounted;
  const sample = page.locator("[data-example]");
  await sample.locator("input").nth(1).fill("example-id");
  await sample.locator("input").nth(2).fill("hr, hr, finance");
  await sample.locator("input").nth(3).fill("restricted");
  await sample.locator("select").selectOption("false");
  await sample.getByRole("button", { name: t("accessPolicies.draft.simulate") }).click();
  const label = sample.getByText(t("accessPolicies.sim.proposed"), { exact: true });
  await label.waitFor({ timeout: 10_000 });
  const requests = await page.evaluate(() => (window as unknown as { scenarios: unknown[] }).scenarios);
  const request = {
    subject: { org: "tenant", user_id: "subject", roles: ["hr", "finance"], clearance_keys: ["restricted"] },
    action: "view", resource: { org: "tenant", resource_type: "employee", resource_id: "example-id", legal_hold: false },
  };
  expect(requests).toEqual([{ request, include_draft_id: "example" }]);
  expect(await sample.getByText(t("accessPolicies.sim.result", { effect: t("accessCheck.effect.deny") })).count()).toBe(1);
  expect(await sample.getByText(t("accessPolicies.sim.result", { effect: t("accessCheck.effect.allow") })).count()).toBe(1);
  await sample.locator("input").nth(1).fill("other");
  expect(await label.count()).toBe(0);
  await sample.locator("input").nth(1).fill("broken");
  await sample.getByRole("button", { name: t("accessPolicies.draft.simulate") }).click();
  await sample.getByText(t("accessPolicies.sim.inconclusive")).waitFor({ timeout: 10_000 });
  const technical = sample.getByText("type error: expected bool");
  expect(await technical.isVisible()).toBe(false);
  await sample.getByText(t("accessCheck.errors")).click();
  expect(await technical.isVisible()).toBe(true);
  for (const id of ["stale", "legacy"]) {
    await sample.locator("input").nth(1).fill(id);
    await sample.getByRole("button", { name: t("accessPolicies.draft.simulate") }).click();
    const reload = sample.getByRole("button", { name: t("accessPolicies.sim.reload") });
    await reload.waitFor({ timeout: 10_000 });
    expect(await label.count()).toBe(0);
    expect(await sample.getByText(t("accessPolicies.sim.current"), { exact: true }).count()).toBe(0);
    await reload.click();
    await reload.waitFor({ state: "detached", timeout: 5_000 });
  }
}, 45_000);
