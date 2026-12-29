// SPDX-License-Identifier: LicenseRef-Proprietary
import { isNotFound } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";

const routes = {
  notifications: async () => (await import("./notifications")).notificationsRoute,
  rosterFields: async () => (await import("./people")).peopleRoutes.find(route => (route.options as { path?: string }).path === "/people/roster-fields")!,
};
/** The route over a fresh toggle list: the list is read once, when the module is first imported. */
async function gate(enabled: readonly string[], route: keyof typeof routes = "notifications") {
  vi.resetModules();
  vi.stubGlobal("fetch", vi.fn(async () => Response.json({ enabled })));
  const { options } = await routes[route]();
  return (options.beforeLoad as unknown as () => Promise<void>)().then(() => "page", (error: unknown) => isNotFound(error) ? "not found" : error);
}
afterEach(() => vi.unstubAllGlobals());

test("the notification center is no page until a deployment releases it", async () => {
  expect(await gate([])).toBe("not found");
  expect(await gate(["approvals"])).toBe("not found");
  expect(await gate(["notification-center"])).toBe("page");
});

test("the page that adds fields to the personnel card is no page until the card shows them", async () => {
  expect(await gate([], "rosterFields")).toBe("not found");
  expect(await gate(["notification-center"], "rosterFields")).toBe("not found");
  expect(await gate(["hr-custom-fields"], "rosterFields")).toBe("page");
});
