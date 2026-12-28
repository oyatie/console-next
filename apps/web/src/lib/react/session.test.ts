// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterEach, expect, test, vi } from "vitest";
import { configure, consentStatus, session } from "@console/api";
import { ensureSession, whenSignedIn } from "./session";
vi.mock("@console/api", async original => ({ ...await original<typeof import("@console/api")>(), consentStatus: vi.fn(async () => ({ accepted: true })) }));

afterEach(() => { session.set(null); vi.unstubAllGlobals(); });
test("cold restoration belongs inside the shell, never in a blocking route guard", async () => {
  configure({ baseUrl: "https://console.example", refresh: { kind: "cookie" }, passkeys: { get: async () => null, create: async () => null } });
  const fetch = vi.fn(async () => { throw new TypeError("offline"); });
  vi.stubGlobal("fetch", fetch);
  await expect(ensureSession({ location: { pathname: "/org/entities" } })).resolves.toBeUndefined();
  expect(fetch).not.toHaveBeenCalled();
});

test("tenant admins receive not-found at /platform", async () => {
  const token = `h.${btoa(JSON.stringify({ sub: "u", org: "o", platform: false, roles: ["ADMIN"] }))}.s`;
  session.set({ access_token: token, token_type: "Bearer", refresh_expires_at: "2027-01-01T00:00:00Z", requires_passkey_setup: false, privacy_consent_accepted: true });
  await expect(ensureSession({ location: { pathname: "/platform" } })).rejects.toMatchObject({ isNotFound: true });
  expect(consentStatus).not.toHaveBeenCalled();
});

test("work for a signed-in reader runs once: at once with a session, otherwise when one arrives", () => {
  const pair = (sub: string) => ({ access_token: `h.${btoa(JSON.stringify({ sub, org: "o", platform: false }))}.s`, token_type: "Bearer" as const, refresh_expires_at: "2027-01-01T00:00:00Z", requires_passkey_setup: false, privacy_consent_accepted: true });
  const early = vi.fn(), late = vi.fn();
  whenSignedIn(early);
  session.expire();
  expect(early).not.toHaveBeenCalled();
  session.set(pair("first"));
  expect(early).toHaveBeenCalledTimes(1);
  whenSignedIn(late);
  expect(late).toHaveBeenCalledTimes(1);
  session.set(pair("second"));
  expect(early).toHaveBeenCalledTimes(1);
  expect(late).toHaveBeenCalledTimes(1);
});
