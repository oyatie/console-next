// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { configure, finishSignOut, loginWithPasskey, logout, redeemOtp, refresh, session, type Platform } from "./index";
import { redeemRecoveryCode } from "./recovery";
import { webPlatform } from "./web";

const LOGOUT = "/api/v1/auth/logout";
const RENEW = "/api/v1/auth/token/refresh";
const pair = { access_token: `h.${btoa(JSON.stringify({ sub: "user", org: "tenant" }))}.s`, token_type: "Bearer", refresh_expires_at: "2027-01-01T00:00:00Z", requires_passkey_setup: false } as const;

type Answer = () => Response | Promise<Response>;
const gone: Answer = () => new Response(null, { status: 204 });
const down: Answer = () => Response.json({ error: { code: "internal", message: "down" } }, { status: 500 });
const refused: Answer = () => Response.json({ error: { code: "session_revoked", message: "revoked" } }, { status: 401 });
const cut: Answer = () => Promise.reject(new TypeError("Failed to fetch"));

let owed = false;
let paths: string[] = [];
let answers: Record<string, Answer> = {};
beforeEach(() => {
  owed = false;
  paths = [];
  answers = {
    [LOGOUT]: gone,
    [RENEW]: () => Response.json(pair),
    "/api/v1/auth/passkey/login/start": () => Response.json({ ceremony_id: "ceremony", challenge: { publicKey: {} } }),
    "/api/v1/auth/passkey/login/finish": () => Response.json(pair),
    "/api/v1/auth/otp/redeem": () => Response.json(pair),
    "/api/v1/auth/recovery/redeem": () => Response.json(pair),
  };
  vi.stubGlobal("fetch", async (input: string) => {
    const path = new URL(input).pathname;
    paths.push(path);
    return answers[path]!();
  });
  const platform: Platform = {
    baseUrl: "https://console.example", refresh: { kind: "cookie" }, passkeys: { get: async () => ({}), create: async () => null },
    owedSignOut: { get: () => owed, set: (on) => void (owed = on) },
  };
  configure(platform);
  session.set(pair);
});
afterEach(() => { session.set(null); vi.unstubAllGlobals(); });

test("a sign-out is owed before it is sent, and no longer once the server answered", async () => {
  let before = false;
  answers[LOGOUT] = () => { before = owed; return gone(); };
  await logout();
  expect(await finishSignOut()).toBe(true);
  expect(before).toBe(true);
  expect(paths).toEqual([LOGOUT]);
  expect(owed).toBe(false);
});

test("the page forgets the person at once, while the sign-out hangs", async () => {
  let release = () => {};
  answers[LOGOUT] = () => new Promise((answer) => { release = () => answer(new Response(null, { status: 204 })); });
  void logout();
  await vi.waitFor(() => expect(session.token).toBeNull());
  expect(owed).toBe(true);
  release();
  expect(await finishSignOut()).toBe(true);
  expect(paths).toEqual([LOGOUT]);
});

test.each([["the network is cut", cut], ["the server fails", down]])("when %s, the page forgets the person and the sign-out stays owed until a retry goes through", async (_, answer) => {
  answers[LOGOUT] = answer;
  await logout();
  expect(session.token).toBeNull();
  expect(owed).toBe(true);
  expect(await finishSignOut()).toBe(false);
  expect(owed).toBe(true);

  answers[LOGOUT] = gone;
  expect(await finishSignOut()).toBe(true);
  expect(owed).toBe(false);
  const sent = paths.length;
  expect(await finishSignOut()).toBe(true);
  expect(paths).toHaveLength(sent);
});

test("a server that no longer knows the session has signed it out", async () => {
  answers[LOGOUT] = refused;
  await logout();
  expect(await finishSignOut()).toBe(true);
  expect(owed).toBe(false);
});

test("a new start sends the owed sign-out first and restores nobody", async () => {
  session.set(null);
  owed = true;
  answers[LOGOUT] = cut;
  expect(await refresh()).toBe(false);
  answers[LOGOUT] = gone;
  expect(await refresh()).toBe(false);
  expect(paths).toEqual([LOGOUT, LOGOUT]);
  expect(session.token).toBeNull();
  // Nothing is owed any more: the next start asks the server as ever.
  expect(await refresh()).toBe(true);
  expect(paths.at(-1)).toBe(RENEW);
});

test("another window of the same browser ends as after any sign-out", async () => {
  owed = true;
  answers[LOGOUT] = down;
  expect(await refresh()).toBe(false);
  expect(paths).toEqual([LOGOUT]);
  expect(session.lost).toBe(true);
  expect(session.ended).toBe("session_signed_out_elsewhere");
});

test("a renewal that was under way at the sign-out neither writes it off nor signs anybody in again", async () => {
  answers[LOGOUT] = down;
  answers[RENEW] = () => { owed = true; return Response.json(pair); };
  expect(await refresh()).toBe(false);
  expect(owed).toBe(true);
  expect(session.token).toBeNull();
});

test.each([
  ["passkey", () => loginWithPasskey(), "/api/v1/auth/passkey/login/start"],
  ["code", () => redeemOtp("code"), "/api/v1/auth/otp/redeem"],
  ["recovery code", () => redeemRecoveryCode("code", "contact"), "/api/v1/auth/recovery/redeem"],
] as const)("a new sign-in with a %s sends the owed sign-out before itself, and takes its place even when that fails", async (_, signIn, first) => {
  session.set(null);
  owed = true;
  answers[LOGOUT] = down;
  await signIn();
  expect(paths.slice(0, 2)).toEqual([LOGOUT, first]);
  expect(owed).toBe(false);
  expect(session.token).toBe(pair.access_token);
});

describe("a renewal answered only after the sign-out was", () => {
  const next = { ...pair, access_token: `h.${btoa(JSON.stringify({ sub: "next", org: "tenant" }))}.s` };
  /** The renewal is on its way; the call lets its answer in. */
  async function underWay(answer: Answer, options?: Parameters<typeof refresh>[0]) {
    let arrive = () => {};
    answers[RENEW] = () => new Promise((resolve) => { arrive = () => resolve(answer()); });
    const renewal = refresh(options);
    await vi.waitFor(() => expect(paths).toEqual([RENEW]));
    return () => (arrive(), renewal);
  }
  const signedOut = async () => { await logout(); expect(await finishSignOut()).toBe(true); };
  const renewed: Answer = () => Response.json(pair);

  test("signs nobody in again", async () => {
    const arrives = await underWay(renewed);
    await signedOut();
    expect(await arrives()).toBe(false);
    expect(session.token).toBeNull();
  });

  test("signs nobody in again who signed out on the locked screen", async () => {
    session.expire("session_idle_expired");
    const arrives = await underWay(renewed, { resumed: true });
    await signedOut();
    expect(await arrives()).toBe(false);
    expect(session.token).toBeNull();
  });

  test.each([["renewed", renewed], ["refused", refused]])("leaves the next person signed in when it was %s", async (_, answer) => {
    answers["/api/v1/auth/passkey/login/finish"] = () => Response.json(next);
    const arrives = await underWay(answer);
    await signedOut();
    await loginWithPasskey();
    expect(await arrives()).toBe(false);
    expect(session.token).toBe(next.access_token);
    expect(session.lost).toBe(false);
  });
});

test("the browser keeps the debt over a reload, and in memory where it keeps nothing", () => {
  const kept = new Map<string, string>();
  vi.stubGlobal("localStorage", { getItem: (key: string) => kept.get(key) ?? null, setItem: (key: string, value: string) => kept.set(key, value), removeItem: (key: string) => kept.delete(key) });
  const debt = webPlatform.owedSignOut!;
  debt.set(true);
  expect(debt.get()).toBe(true);
  expect([...kept.values()]).toEqual(["1"]);
  // Another window's sign-in wrote it off.
  kept.clear();
  expect(debt.get()).toBe(false);

  const blocked = () => { throw new DOMException("blocked", "SecurityError"); };
  vi.stubGlobal("localStorage", { getItem: blocked, setItem: blocked, removeItem: blocked });
  debt.set(true);
  expect(debt.get()).toBe(true);
  debt.set(false);
  expect(debt.get()).toBe(false);
});
