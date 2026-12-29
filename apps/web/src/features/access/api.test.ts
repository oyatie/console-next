// SPDX-License-Identifier: LicenseRef-Proprietary
import { configure } from "@console/api";
import { afterEach, expect, test, vi } from "vitest";
import { keepRoles } from "./api";

afterEach(() => vi.unstubAllGlobals());

test("keeping the roles from before is one call that names the account", async () => {
  const sent: string[] = [];
  vi.stubGlobal("fetch", async (request: Request) => {
    sent.push(`${request.method} ${new URL(request.url).pathname}`);
    return Response.json({ account_id: "a", as_of: "2026-12-28T00:00:00Z" });
  });
  configure({ baseUrl: "https://console.test", refresh: { kind: "cookie" }, passkeys: { get: async () => null, create: async () => null } });
  await keepRoles("a");
  expect(sent).toEqual(["POST /api/v1/access/accounts/a/keep-roles"]);
});
