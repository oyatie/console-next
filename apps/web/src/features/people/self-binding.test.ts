// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterEach, expect, test, vi } from "vitest";
import { api, configure, session, unwrap } from "@console/api";
import { createOwnRecord } from "../../reference/person/api";
import { bindOwnAccount, withdrawOwnBinding } from "./api/self-binding";

const json = (status: number, body: unknown) => new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });
const pair = (access_token: string) => ({ access_token, token_type: "Bearer" as const, refresh_expires_at: "2027-01-01T00:00:00Z", requires_passkey_setup: false });
const challenge = { ceremony_id: "c1", challenge: { publicKey: { challenge: "AAAA" } } };

afterEach(() => {
  vi.unstubAllGlobals();
  session.set(null);
});

test.each([
  ["creating one's own record", () => createOwnRecord("Kim Owner", "key-1")],
  ["linking to one's record", () => bindOwnAccount("e1", "Kim Owner")],
  ["withdrawing the link", () => withdrawOwnBinding("a1")],
] as const)("%s renews the session, so the next press is not refused", async (_, change) => {
  configure({ baseUrl: "https://console.example", refresh: { kind: "cookie" }, passkeys: { get: async () => ({ id: "passkey" }), create: async () => null } });
  session.set(pair("before"));
  // As the server does: the change voids the token it was sent with.
  let valid = "before";
  const refused: string[] = [];
  vi.stubGlobal("fetch", async (input: Request | string, init?: RequestInit) => {
    const request = new Request(new URL(input instanceof Request ? input.url : input, "https://console.example"), input instanceof Request ? input : init);
    const path = new URL(request.url).pathname;
    if (path === "/api/v1/auth/token/refresh") return json(200, pair((valid = "after")));
    if (request.headers.get("authorization") !== `Bearer ${valid}`) {
      refused.push(path);
      return json(401, { error: { code: "unauthorized", message: "" } });
    }
    if (path.endsWith("/prepare")) return json(200, { object_id: "o1", payload_hash: "0".repeat(64) });
    if (path.startsWith("/api/v1/auth/")) return json(200, challenge);
    if (request.method === "POST") valid = "voided";
    return json(200, {});
  });
  await change();
  await unwrap(api.GET("/api/v1/users/me"));
  expect(refused).toEqual([]);
});
