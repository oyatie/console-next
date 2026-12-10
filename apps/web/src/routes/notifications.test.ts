// SPDX-License-Identifier: LicenseRef-Proprietary
import { isNotFound } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";

/** The route over a fresh toggle list: the list is read once, when the module is first imported. */
async function gate(enabled: readonly string[]) {
  vi.resetModules();
  vi.stubGlobal("fetch", vi.fn(async () => Response.json({ enabled })));
  const { notificationsRoute } = await import("./notifications");
  return (notificationsRoute.options.beforeLoad as () => Promise<void>)().then(() => "page", (error: unknown) => isNotFound(error) ? "not found" : error);
}
afterEach(() => vi.unstubAllGlobals());

test("the notification center is no page until a deployment releases it", async () => {
  expect(await gate([])).toBe("not found");
  expect(await gate(["approvals"])).toBe("not found");
  expect(await gate(["notification-center"])).toBe("page");
});
