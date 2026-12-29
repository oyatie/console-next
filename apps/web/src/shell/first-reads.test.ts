// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterEach, expect, test, vi } from "vitest";
import { QueryClient } from "@tanstack/react-query";
import { configure, session } from "@console/api";
import { myAccessQuery } from "../reference/authz/api";
import { firstReads } from "./first-reads";

const signIn = (platform: boolean) => session.set({ access_token: `h.${btoa(JSON.stringify({ sub: "u", org: "o", platform, roles: [] }))}.s`, token_type: "Bearer", refresh_expires_at: "2027-01-01T00:00:00Z", requires_passkey_setup: false, privacy_consent_accepted: true });
afterEach(() => { session.set(null); vi.unstubAllGlobals(); });

test("a tenant account's first reads are sent once and shared; nobody else sends any", async () => {
  configure({ baseUrl: "https://console.example", refresh: { kind: "cookie" }, passkeys: { get: async () => null, create: async () => null } });
  const asked: string[] = [];
  vi.stubGlobal("fetch", vi.fn(async (request: Request) => { asked.push(new URL(request.url).pathname); return Response.json({}); }));
  const client = new QueryClient();
  try {
    firstReads(client);
    signIn(true);
    firstReads(client);
    expect(client.getQueryCache().getAll()).toEqual([]);
    signIn(false);
    firstReads(client);
    await client.ensureQueryData(myAccessQuery);
    await vi.waitFor(() => expect(client.isFetching()).toBe(0));
    expect(asked.sort()).toEqual(["/api/v1/access/me", "/api/v1/me/authz", "/api/v1/settings", "/api/v1/users/me"]);
  } finally { client.clear(); }
});
