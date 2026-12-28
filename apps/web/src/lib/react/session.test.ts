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

test("somebody who has left has one page, whatever address they open", async () => {
  const token = `h.${btoa(JSON.stringify({ sub: "u", org: "o", platform: false, roles: [], former_until: 1 }))}.s`;
  session.set({ access_token: token, token_type: "Bearer", refresh_expires_at: "2027-01-01T00:00:00Z", requires_passkey_setup: false, privacy_consent_accepted: true });
  for (const pathname of ["/", "/people", "/account", "/me/desk", "/platform"]) {
    await expect(ensureSession({ location: { pathname } })).rejects.toMatchObject({ options: { to: "/payslips" } });
  }
  await expect(ensureSession({ location: { pathname: "/payslips" } })).resolves.toBeUndefined();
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

test("another person gets a new document, and none of the addresses of the one before", async () => {
  const pair = (sub: string) => ({ access_token: `h.${btoa(JSON.stringify({ sub, org: "o", platform: false, roles: [] }))}.s`, token_type: "Bearer" as const, refresh_expires_at: "2027-01-01T00:00:00Z", requires_passkey_setup: false, privacy_consent_accepted: true });
  vi.resetModules();
  const [api, first] = await Promise.all([import("@console/api"), import("./session")]);
  const reload = vi.fn();
  vi.stubGlobal("location", { reload });
  api.session.set(pair("x"));
  await first.ensureSession({ location: { pathname: "/people", state: {} } });
  api.session.set(null);
  api.session.set(pair("y"));
  void first.ensureSession({ location: { pathname: "/people", state: {} } });
  await vi.waitFor(() => expect(reload).toHaveBeenCalledOnce());

  vi.resetModules();
  const [fresh, second] = await Promise.all([import("@console/api"), import("./session")]);
  fresh.session.set(pair("y"));
  const back = (person: string) => second.ensureSession({ location: { pathname: "/audit", href: "/audit?actor=typed", state: { person: JSON.stringify(["o", person]) } as object } });
  await expect(back("x")).rejects.toMatchObject({ options: { href: "/audit", replace: true } });
  await expect(back("y")).resolves.toBeUndefined();
});
