// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterEach, beforeEach, expect, test, vi } from "vitest";

const pair = { access_token: `h.${btoa(JSON.stringify({ sub: "u", org: "o", platform: false, roles: [] }))}.s`, token_type: "Bearer", refresh_expires_at: "2027-01-01T00:00:00Z", requires_passkey_setup: false, privacy_consent_accepted: true };
const people = { location: { pathname: "/people", state: {} } };
let answer: PromiseWithResolvers<Response>;
const fetch = vi.fn(() => answer.promise);

beforeEach(() => { answer = Promise.withResolvers(); vi.resetModules(); fetch.mockClear(); vi.stubGlobal("fetch", fetch); });
afterEach(() => { vi.unstubAllGlobals(); });

/** A page as it opens: a session of its own, and nothing renewed yet. */
async function opening() {
  const [api, start, guards] = await Promise.all([import("@console/api"), import("./session-start"), import("./react/session")]);
  api.configure({ baseUrl: "https://console.example", refresh: { kind: "cookie" }, passkeys: { get: async () => null, create: async () => null } });
  return { ...start, guards, session: api.session };
}

test("the guards wait for the renewal the opening page began, and nobody renews again", async () => {
  const page = await opening();
  page.startSession();
  const passed = vi.fn(), guard = page.guards.ensureSession(people).then(passed);
  await Promise.resolve();
  expect(passed).not.toHaveBeenCalled();
  answer.resolve(new Response(JSON.stringify(pair)));
  await guard;
  expect(page.session.claims?.sub).toBe("u");
  expect(fetch).toHaveBeenCalledOnce();
  expect(page.takeStart()).toBeUndefined();
});

test.each([["refused", () => answer.resolve(new Response("{}", { status: 401 }))], ["failed", () => answer.reject(new TypeError("offline"))]])("a renewal that is %s lets the guards pass, and the shell reads its answer once", async (how, end) => {
  const page = await opening();
  page.startSession();
  const guard = page.guards.ensureSession(people);
  end();
  await expect(guard).resolves.toBeUndefined();
  const taken = page.takeStart();
  if (how === "refused") await expect(taken).resolves.toBe(false);
  else await expect(taken).rejects.toThrow();
  expect(page.takeStart()).toBeUndefined();
  expect(fetch).toHaveBeenCalledOnce();
});
