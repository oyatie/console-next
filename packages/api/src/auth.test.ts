import { afterEach, expect, test, vi } from "vitest";
import { configure, lastSignInId, lastSignInProfile, loginWithPasskey, logout, noteServerDate, redeemOtp, registerPasskey, session, type Platform } from "./index";

afterEach(() => {
  vi.unstubAllGlobals();
  session.set(null);
});

test("an OTP response replaces concurrent autofill labels with its own session", async () => {
  configure({ baseUrl: "https://console.example", passkeys: { get: async () => ({}), create: async () => null }, refresh: { kind: "cookie" } });
  let deliverOtp!: (response: Response) => void;
  let started!: () => void;
  const otpStarted = new Promise<void>((resolve) => { started = resolve; });
  vi.stubGlobal("fetch", async (input: Request | string, init?: RequestInit) => {
    const path = new URL(new Request(input, init).url).pathname;
    if (path.endsWith("/otp/redeem")) {
      started();
      return new Promise<Response>((resolve) => { deliverOtp = resolve; });
    }
    return new Response(JSON.stringify(path.endsWith("/start")
      ? { ceremony_id: "ceremony", challenge: { publicKey: {} } }
      : { access_token: "passkey-token", token_type: "Bearer", passkey_profile: { user_id: "user-a", name: "hong@company-a", display_name: "Hong" } }));
  });
  const otp = redeemOtp("new-code");
  await otpStarted;
  await loginWithPasskey({ identifier: "hong@company-a" });
  expect(lastSignInProfile()?.name).toBe("hong@company-a");
  deliverOtp(new Response(JSON.stringify({ access_token: "otp-token", token_type: "Bearer", requires_passkey_setup: true })));
  await otp;
  expect(session.token).toBe("otp-token");
  expect(lastSignInProfile()).toBeUndefined();
  expect(lastSignInId()).toBeUndefined();
});

test.each(["cookie", "body"] as const)("%s logout uses only the refresh credential and never refreshes a refusal", async (kind) => {
  let stored: string | null = "refresh-token";
  configure({
    baseUrl: "https://console.example",
    passkeys: { get: async () => null, create: async () => null },
    refresh: kind === "cookie" ? { kind } : { kind, load: async () => stored, save: async (token) => void (stored = token) },
  });
  session.set({ access_token: "access-token", token_type: "Bearer", refresh_expires_at: "2027-01-01T00:00:00Z", requires_passkey_setup: false });
  const requests: Request[] = [];
  vi.stubGlobal("fetch", async (input: Request | string, init?: RequestInit) => {
    requests.push(new Request(input, init));
    return new Response(JSON.stringify({ error: { code: "unauthorized", message: "revoked" } }), { status: 401 });
  });

  await logout();

  expect(requests).toHaveLength(1);
  const request = requests[0]!;
  expect(request.url).toBe("https://console.example/api/v1/auth/logout");
  // A window closed right after the press must not stay signed in on the server.
  expect(request.keepalive).toBe(true);
  expect(request.headers.get("authorization")).toBeNull();
  expect(request.headers.get("x-auth-transport")).toBe(kind === "cookie" ? "cookie" : null);
  expect(request.credentials).toBe(kind === "cookie" ? "same-origin" : "omit");
  expect(await request.json()).toEqual(kind === "cookie" ? {} : { refresh_token: "refresh-token" });
  expect(session.token).toBeNull();
  if (kind === "body") expect(stored).toBeNull();
});

test.each(["cookie", "body"] as const)("%s initial enrollment logs out without a bearer before passkey sign-in", async (kind) => {
  let stored: string | null = "enrollment-refresh";
  const passkeys: Platform["passkeys"] = { get: async () => ({}), create: async () => ({}) };
  configure({
    baseUrl: "https://console.example",
    passkeys,
    refresh: kind === "cookie" ? { kind } : { kind, load: async () => stored, save: async (token) => void (stored = token) },
  });
  session.set({ access_token: "enrollment-token", token_type: "Bearer", refresh_expires_at: "2027-01-01T00:00:00Z", requires_passkey_setup: true });
  const paths: string[] = [];
  vi.stubGlobal("fetch", async (input: Request | string, init?: RequestInit) => {
    const request = new Request(input, init);
    const path = new URL(request.url).pathname;
    paths.push(path);
    if (path.endsWith("/logout")) {
      expect(request.headers.get("authorization")).toBeNull();
      expect(await request.json()).toEqual(kind === "cookie" ? {} : { refresh_token: "enrollment-refresh" });
      return new Response(null, { status: 204 });
    }
    if (path.includes("/register/")) expect(request.headers.get("authorization")).toBe("Bearer enrollment-token");
    if (path.endsWith("/register/finish")) return new Response(JSON.stringify({
      passkey_id: "passkey", user_id: "user", credential_id: "credential", sign_in_id: "kim.id@acme",
    }), { status: 201 });
    if (path.endsWith("/login/start")) expect(await request.json()).toEqual({ identifier: "kim.id@acme" });
    const body = path.endsWith("/start")
      ? { ceremony_id: "ceremony", challenge: { publicKey: {} } }
      : { access_token: "passkey-token", refresh_token: kind === "body" ? "passkey-refresh" : null, token_type: "Bearer", requires_passkey_setup: false };
    return new Response(JSON.stringify(body), { status: 200 });
  });

  expect(await registerPasskey()).toBe("kim.id@acme");

  expect(paths).toEqual([
    "/api/v1/auth/passkey/register/start",
    "/api/v1/auth/passkey/register/finish",
    "/api/v1/auth/logout",
    "/api/v1/auth/passkey/login/start",
    "/api/v1/auth/passkey/login/finish",
  ]);
  expect(session.token).toBe("passkey-token");
  if (kind === "body") expect(stored).toBe("passkey-refresh");
});

test("a recovery redemption never retains a reusable-code expiry receipt", async () => {
  const { bootstrapCodeExpiresAt } = await import("./auth");
  configure({ baseUrl: "https://console.example", passkeys: { get: async () => null, create: async () => null }, refresh: { kind: "cookie" } });
  vi.stubGlobal("fetch", async () => new Response(JSON.stringify({ access_token: "otp-token", token_type: "Bearer", requires_passkey_setup: true, otp_expires_at: "2026-10-26T00:00:00Z", otp_reusable: false })));
  await redeemOtp("recovery-code");
  expect(bootstrapCodeExpiresAt()).toBeUndefined();
});

test("a refused registration name never creates an authenticator credential", async () => {
  const create = vi.fn(async () => ({}));
  configure({ baseUrl: "https://console.example", passkeys: { get: async () => ({}), create }, refresh: { kind: "cookie" } });
  vi.stubGlobal("fetch", async (input: Request | string, init?: RequestInit) => {
    const request = new Request(input, init);
    if (request.url.endsWith("/register/start")) {
      expect(await request.json()).toMatchObject({ label: "거절할 이름" });
      return new Response(JSON.stringify({ error: { code: "passkey_label_invalid", message: "refused" } }), { status: 422 });
    }
    return new Response(JSON.stringify({ ceremony_id: "ceremony", challenge: { publicKey: {} } }));
  });
  await expect(registerPasskey({ stepUp: true, label: "거절할 이름" })).rejects.toMatchObject({ code: "passkey_label_invalid" });
  expect(create).not.toHaveBeenCalled();
});


test.each(["cancelled", "refused"])("%s sign-in after enrollment retains the draft principal", async failure => {
  configure({ baseUrl: "https://console.example", passkeys: { get: async () => failure === "cancelled" ? null : {}, create: async () => ({}) }, refresh: { kind: "cookie" } });
  session.set({ access_token: `h.${btoa(JSON.stringify({ sub: "user", org: "tenant", enrollment: true }))}.s`, token_type: "Bearer", refresh_expires_at: "2027-01-01T00:00:00Z", requires_passkey_setup: true });
  const owner = session.principal;
  vi.stubGlobal("fetch", async (input: Request | string, init?: RequestInit) => {
    const path = new URL(new Request(input, init).url).pathname;
    if (path.endsWith("/login/finish")) return new Response(JSON.stringify({ error: { code: "rate_limited" } }), { status: 429 });
    return new Response(JSON.stringify(path.endsWith("/start") ? { ceremony_id: "ceremony", challenge: { publicKey: {} } } : { sign_in_id: "kim@company" }));
  });
  await expect(registerPasskey()).rejects.toThrow("passkey_enrolled_signin_failed");
  expect(session.token).toBeNull();
  expect(session.principal).toBe(owner);
  expect(session.lost).toBe(true);
  session.set({ access_token: `h.${btoa(JSON.stringify({ sub: "user", org: "tenant" }))}.s`, token_type: "Bearer", refresh_expires_at: "2027-01-01T00:00:00Z", requires_passkey_setup: false });
  expect(session.principal).toBe(owner);
  expect(session.lost).toBe(false);
});


test.each(["selected", "cancelled"])("%s passkey calls back only after selection and before server verification", async outcome => {
  let select!: (credential: Record<string, unknown> | null) => void;
  const picked = new Promise<Record<string, unknown> | null>(resolve => { select = resolve; });
  const get = vi.fn(() => picked);
  configure({ baseUrl: "https://console.example", passkeys: { get, create: async () => null }, refresh: { kind: "cookie" } });
  const onAsserted = vi.fn();
  vi.stubGlobal("fetch", async (input: Request | string, init?: RequestInit) => {
    const path = new URL(new Request(input, init).url).pathname;
    if (path.endsWith("/start")) return new Response(JSON.stringify({ ceremony_id: "ceremony", challenge: { publicKey: {} } }));
    expect(onAsserted).toHaveBeenCalledOnce();
    return new Response(JSON.stringify({ access_token: "passkey-token", token_type: "Bearer" }));
  });
  const signingIn = loginWithPasskey({ onAsserted });
  await vi.waitFor(() => expect(get).toHaveBeenCalledOnce());
  expect(onAsserted).not.toHaveBeenCalled();
  expect(get).toHaveBeenCalledWith({}, {});
  if (outcome === "cancelled") {
    select(null);
    await expect(signingIn).rejects.toThrow("passkey_cancelled");
    expect(onAsserted).not.toHaveBeenCalled();
  } else {
    select({ id: "credential" });
    await signingIn;
    expect(onAsserted).toHaveBeenCalledOnce();
  }
});

test.each(["challenge", "credential"])("aborting autofill during the %s discards its late answer", async stage => {
  const controller = new AbortController();
  const get = vi.fn(async () => {
    controller.abort();
    return { id: "autofill" };
  });
  configure({ baseUrl: "https://console.example", passkeys: { get, create: async () => null }, refresh: { kind: "cookie" } });
  const fetch = vi.fn(async () => {
    if (stage === "challenge") controller.abort();
    return Response.json({ ceremony_id: "ceremony", challenge: { publicKey: {} } });
  });
  vi.stubGlobal("fetch", fetch);
  const onStart = vi.fn();
  const onAsserted = vi.fn();
  await expect(loginWithPasskey({ mediation: "conditional", signal: controller.signal, onStart, onAsserted })).rejects.toMatchObject({ name: "AbortError" });
  expect(get).toHaveBeenCalledTimes(stage === "challenge" ? 0 : 1);
  expect(onStart).toHaveBeenCalledTimes(stage === "challenge" ? 0 : 1);
  expect(onAsserted).not.toHaveBeenCalled();
  expect(fetch).toHaveBeenCalledOnce();
});

// The browser's passkey autofill renews its challenge on this: a PC clock minutes fast once renewed at once, in a loop.
test("a passkey challenge is renewed 15 s before it expires on the server's clock, whatever this PC's clock says", async () => {
  vi.useFakeTimers({ now: 1_800_000_000_000 });
  const serverNow = Date.now() - 10 * 60_000;
  configure({ baseUrl: "https://console.example", passkeys: { get: async () => null, create: async () => null }, refresh: { kind: "cookie" } });
  vi.stubGlobal("fetch", async () => Response.json(
    { ceremony_id: "ceremony", challenge: { publicKey: {} }, expires_at: new Date(serverNow + 5 * 60_000).toISOString() },
    { headers: { date: new Date(serverNow).toUTCString() } },
  ));
  const onStart = vi.fn();
  try {
    await loginWithPasskey({ mediation: "conditional", onStart }).catch(() => undefined);
    expect(onStart).toHaveBeenCalledWith(5 * 60_000 - 15_000);
  } finally {
    noteServerDate(new Response(null, { headers: { date: new Date(Date.now()).toUTCString() } }));
    vi.useRealTimers();
  }
});
