// SPDX-License-Identifier: LicenseRef-Proprietary
import type { Route } from "@playwright/test";
import { afterAll, beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { startHarness } from "../../../lib/browser-test";

let harness: Awaited<ReturnType<typeof startHarness>>;
beforeAll(async () => {
  await loadCatalog("ko");
  harness = await startHarness("register-export", `
    import { createElement } from "react"; import { createRoot } from "react-dom/client";
    import { QueryClient, QueryClientProvider } from "@tanstack/react-query"; import { configure } from "@console/api";
    import { loadCatalog } from "@console/i18n";
    import { bindAnnouncer } from "/apps/web/src/lib/react/announce.ts";
    import { RegisterExport } from "/apps/web/src/features/people/ui/register-export.tsx";
    import "/apps/web/src/app.css";
    configure({ baseUrl: location.origin });
    await loadCatalog("ko");
    window.said = []; bindAnnouncer((message) => window.said.push(message));
    createRoot(document.getElementById("root")).render(createElement(QueryClientProvider, { client: new QueryClient({ defaultOptions: { queries: { retry: false } } }) },
      createElement(RegisterExport, { onClose: () => undefined })));
  `);
}, 60_000);
afterAll(() => harness?.close());

// A register is a legal document: the staff of one workplace under the name of another must never leave the page.
test("a register that arrives after another workplace was chosen keeps the name and the count it was asked for", async () => {
  const { page, url } = harness;
  let asked: Route | undefined;
  await page.route("**/api/v1/**", (route) => {
    const { pathname, searchParams } = new URL(route.request().url());
    if (pathname.endsWith("/export.csv")) return void (asked = route);
    if (pathname.endsWith("/legal-entities")) return route.fulfill({ json: { items: [{ id: "entity", current: { name: "Example" }, workplaces: [{ id: "a", current: { name: "Plant A" } }, { id: "b", current: { name: "Plant B" } }] }] } });
    if (pathname.endsWith("/facets")) {
      const exited = searchParams.getAll("status").includes("EXITED");
      return route.fulfill({ json: { workplace: [{ value: "a", count: exited ? 1 : 2 }, { value: "b", count: exited ? 10 : 20 }] } });
    }
    return route.fulfill({ json: { items: [] } });
  });
  await page.goto(url);
  const pick = (name: RegExp | string) => page.getByRole("radio", { name }).check({ force: true });
  await page.getByRole("radio", { name: /Plant A · .*2.*1/ }).waitFor();
  await pick(/Plant A/);
  await pick(t("roster.export.purpose.INTERNAL_REVIEW"));
  await pick(new RegExp(`^${t("empDoc.reg.privacy.all")}`));
  const save = page.getByRole("button", { name: t("empDoc.reg.commit") });
  await save.click();
  await expect.poll(() => asked).toBeDefined();
  // It is being made, and the page says so; the next workplace can be chosen meanwhile.
  await expect.poll(() => save.getAttribute("data-pending")).toBe("true");
  await pick(/Plant B/);
  expect(new URL(asked!.request().url()).searchParams.get("workplace_id")).toBe("a");

  const download = page.waitForEvent("download");
  await asked!.fulfill({ body: "synthetic", contentType: "text/csv" });
  const name = (await download).suggestedFilename();
  expect(name).toBe(t("empDoc.reg.file", { site: "Plant A", date: name.slice(-14, -4) }));
  await expect.poll(() => page.evaluate(() => (window as unknown as { said: string[] }).said)).toEqual([t("empDoc.reg.done", { count: 3 })]);
  await expect.poll(() => save.getAttribute("data-pending")).toBeNull();
});
