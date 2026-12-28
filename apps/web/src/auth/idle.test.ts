import { afterEach, expect, test, vi } from "vitest";
import type { QueryClient } from "@tanstack/react-query";
import { api, configure, interactionHeaders, lastTouch, session } from "@console/api";
import { ACTIVITY_REPORT_MS, idleCutoff, lastActive, noAnswer, watchSession } from "./idle";
import { registerDraft } from "../lib/react/draft-owner";
import { draftKey, readDraft, syncDraftPrincipal } from "../lib/react/use-draft";
import { readRecentDestinations } from "../shell/recent-destinations";
import { recordRecentDestination } from "../shell/record-destination";

const MIN = 60_000;
const jwt = (sub: string) => `h.${btoa(JSON.stringify({ sub, org: "o1", roles: ["HR_ADMIN"], platform: false, read_only: false })).replace(/=+$/, "")}.s`;
const pair = (sub: string) => ({ access_token: jwt(sub), token_type: "Bearer" as const, refresh_expires_at: "2027-01-01T00:00:00Z", requires_passkey_setup: false });
configure({ baseUrl: "https://console.example", refresh: { kind: "cookie" }, passkeys: { get: async () => null, create: async () => null, autofill: async () => false } });
afterEach(() => vi.unstubAllGlobals());

test("the warning shows from the lead before the server's cut-off, and only with a known input and timeout", () => {
  const last = 1_000_000;
  const at = last + 30 * MIN;
  // Before the lead: nothing. Inside it, to the last millisecond: the cut-off the warning names.
  expect(idleCutoff(last, 30 * MIN, at - 2 * MIN - 1, 2 * MIN)).toBeNull();
  expect(idleCutoff(last, 30 * MIN, at - 2 * MIN, 2 * MIN)).toBe(at);
  expect(idleCutoff(last, 30 * MIN, at - 1, 2 * MIN)).toBe(at);
  // At the cut-off and past it (a tab resumed or reloaded hours later): never a time already gone, only "ended".
  expect(idleCutoff(last, 30 * MIN, at, 2 * MIN)).toBe("ended");
  expect(idleCutoff(last, 30 * MIN, at + 1, 2 * MIN)).toBe("ended");
  expect(idleCutoff(last, 30 * MIN, last + 3 * 60 * MIN, 2 * MIN)).toBe("ended");
  expect(idleCutoff(null, 30 * MIN, last, 2 * MIN)).toBeNull();
  expect(idleCutoff(last, null, last + 60 * MIN, 2 * MIN)).toBeNull();
});

test("input counts only when trusted, is shared with other tabs, and a lost session keeps cache and screen", () => {
  const handlers: Record<string, (e: Event) => void> = {};
  vi.stubGlobal("document", { addEventListener: (type: string, h: (e: Event) => void) => void (handlers[type] = h) });
  const store = new Map<string, string>();
  vi.stubGlobal("localStorage", { getItem: (k: string) => store.get(k) ?? null, setItem: (k: string, v: string) => void store.set(k, v) });
  const assign = vi.fn();
  vi.stubGlobal("location", { assign });
  const qc = { clear: vi.fn(), invalidateQueries: vi.fn(async () => undefined) };
  const signedOut = vi.fn();
  const empty = vi.fn(() => expect(qc.clear).not.toHaveBeenCalled());
  watchSession(qc as unknown as QueryClient, signedOut, empty);

  handlers.keydown!({ isTrusted: false } as Event); // a widget's synthetic key
  expect(lastTouch()).toBeNull();
  handlers.pointerdown!({ isTrusted: true } as Event);
  expect(lastTouch()).not.toBeNull();
  expect(Number(store.get("console.lastInteraction"))).toBe(lastTouch());
  store.set("console.lastInteraction", String(lastTouch()! + 60_000)); // another tab, later
  expect(lastActive()).toBe(lastTouch()! + 60_000);

  session.set(pair("u1"));
  expect(qc.clear).toHaveBeenCalledTimes(1);
  session.set(pair("u1")); // a token rotation is not a change of person
  session.expire();
  expect(session.lost).toBe(true);
  expect(qc.clear).toHaveBeenCalledTimes(1);
  expect(signedOut).not.toHaveBeenCalled();
  expect(qc.invalidateQueries).not.toHaveBeenCalled();

  session.set(pair("u1")); // the same person signs back in: shown data is re-read, nothing dropped
  expect(qc.invalidateQueries).toHaveBeenCalledTimes(1);
  expect(qc.clear).toHaveBeenCalledTimes(1);

  session.expire();
  qc.clear.mockClear();
  expect(empty).not.toHaveBeenCalled();
  session.set(pair("u2")); // someone else signs in over it: the screen is empty first, then a reload, so no draft of u1 survives
  expect(empty).toHaveBeenCalledExactlyOnceWith(false);
  empty.mockImplementation(() => undefined);
  expect(assign).toHaveBeenCalledWith("/");
  assign.mockClear();
  session.set(pair("u3")); // a changed refresh-cookie account also drops the mounted screen
  expect(assign).toHaveBeenCalledWith("/");

  session.set(null); // a sign-out
  expect(signedOut).toHaveBeenCalledTimes(1);
  expect(session.lost).toBe(false);
});

test.each(["session_deactivated", "tenant_inactive"])("%s leaves the screens at once; a closed company keeps them while something typed can still be copied", (reason) => {
  vi.stubGlobal("document", { addEventListener: vi.fn() });
  session.set(null);
  const qc = { clear: vi.fn(), invalidateQueries: vi.fn(async () => undefined) };
  const signedOut = vi.fn();
  watchSession(qc as unknown as QueryClient, signedOut);
  session.set(pair("u-gone"));
  const typed = registerDraft("typed", { principal: session.principal!, text: () => "half a report" });
  session.expire(reason);
  expect(session.lost).toBe(reason === "tenant_inactive");
  expect(signedOut).toHaveBeenCalledTimes(reason === "tenant_inactive" ? 0 : 1);
  typed();

  session.set(pair("u-gone"));
  qc.clear.mockClear();
  signedOut.mockClear();
  session.expire(reason);
  expect(signedOut).toHaveBeenCalledTimes(1);
  expect(qc.clear).toHaveBeenCalledTimes(1);
  expect([session.lost, session.principal, session.ended]).toEqual([false, null, reason]);
});

test("anonymous expiry keeps public screens, and sign-out is one principal transition", () => {
  vi.stubGlobal("document", { addEventListener: vi.fn() });
  session.set(null);
  const qc = { clear: vi.fn(), invalidateQueries: vi.fn(async () => undefined) };
  const signedOut = vi.fn();
  watchSession(qc as unknown as QueryClient, signedOut);

  session.expire();
  expect(signedOut).not.toHaveBeenCalled();
  expect(qc.clear).not.toHaveBeenCalled();
  session.set(pair("u-public"));
  session.set(null);
  expect(signedOut).toHaveBeenCalledTimes(1);
  expect(qc.clear).toHaveBeenCalledTimes(2);
  session.expire();
  expect(signedOut).toHaveBeenCalledTimes(1);
  expect(qc.clear).toHaveBeenCalledTimes(2);
});

test("recent destinations belong to one account: a sign-out or another account in this tab forgets them, a lapse does not", () => {
  vi.stubGlobal("document", { addEventListener: vi.fn() });
  vi.stubGlobal("location", { assign: vi.fn() });
  session.set(null);
  watchSession({ clear: vi.fn(), invalidateQueries: vi.fn(async () => undefined) } as unknown as QueryClient, vi.fn());

  session.set(pair("recent-1"));
  recordRecentDestination("/people/emp-1", "Employee card");
  session.expire();
  session.set(pair("recent-1")); // the same person signs back in
  expect(readRecentDestinations()).toEqual([{ path: "/people/emp-1", label: "Employee card" }]);

  session.set(null); // a sign-out
  expect(readRecentDestinations()).toEqual([]);

  session.set(pair("recent-1"));
  recordRecentDestination("/payroll", "Payroll");
  session.set(pair("recent-2")); // another account in the same tab
  expect(readRecentDestinations()).toEqual([]);
});

test("the windows of one person end and come back together, and another person empties them", async () => {
  const sent: unknown[] = [];
  let hear: (data: unknown) => void = () => undefined;
  vi.stubGlobal("document", { addEventListener: vi.fn() });
  vi.stubGlobal("window", { addEventListener: vi.fn() });
  vi.stubGlobal("BroadcastChannel", class {
    addEventListener(_: string, fn: (e: { data: unknown }) => void) { hear = (data) => fn({ data }); }
    postMessage(data: unknown) { sent.push(data); }
  });
  const fetch = vi.fn(async () => new Response(JSON.stringify(pair("w1")), { headers: { "content-type": "application/json" } }));
  vi.stubGlobal("fetch", fetch);
  session.set(null);
  const empty = vi.fn();
  watchSession({ clear: vi.fn(), invalidateQueries: vi.fn(async () => undefined) } as unknown as QueryClient, vi.fn(), empty);
  session.set(pair("w1"));
  const mine = session.principal;

  hear({ lost: JSON.stringify(["o1", "somebody"]), reason: "session_idle_expired" });
  hear({ lost: null, reason: "session_idle_expired" });
  expect(session.lost).toBe(false);
  sent.length = 0;
  hear({ lost: mine, reason: "session_idle_expired" });
  expect([session.lost, session.ended]).toEqual([true, "session_idle_expired"]);
  expect(sent).toEqual([{ lost: mine, reason: "session_idle_expired" }]);
  hear({ lost: mine, reason: "session_expired" }); // the answer of the other window
  expect(session.ended).toBe("session_idle_expired");
  expect(sent).toHaveLength(1);
  session.set(pair("w1"));
  expect(sent.at(-1)).toEqual({ resumed: mine });
  hear({ resumed: mine });
  expect(fetch).not.toHaveBeenCalled(); // nothing to bring back here

  // Signed out in the other window, then in again: this one comes back with it.
  hear({ previous: mine, principal: null, reason: null });
  expect([session.lost, session.ended]).toEqual([true, "session_signed_out_elsewhere"]);
  hear({ previous: null, principal: mine, reason: null });
  hear({ resumed: mine });
  await vi.waitFor(() => expect(session.lost).toBe(false));
  expect(fetch).toHaveBeenCalledOnce();

  // A sign-in with a code may only register a passkey: it opens nothing until the passkey has signed in.
  session.expire("session_passkey_reset");
  sent.length = 0;
  session.set({ ...pair("w1"), access_token: `h.${btoa(JSON.stringify({ sub: "w1", org: "o1", enrollment: true }))}.s`, requires_passkey_setup: true });
  expect(sent).toEqual([]);
  session.set(pair("w1"));
  expect(sent).toEqual([{ resumed: mine }]);

  // Another person in the other window: this one is empty before anything else, and says why.
  expect(empty).not.toHaveBeenCalled();
  hear({ previous: null, principal: JSON.stringify(["o1", "w2"]), reason: null });
  expect(empty).toHaveBeenCalledExactlyOnceWith(true);
  expect(session.principal).toBeNull();
});

test("a page kept for Back is hidden as it leaves, and shows again only once the server has named its person", async () => {
  const on: Record<string, (e: { persisted: boolean }) => void> = {};
  const dataset: Record<string, string> = {};
  const reload = vi.fn();
  vi.stubGlobal("BroadcastChannel", undefined);
  vi.stubGlobal("document", { addEventListener: vi.fn(), documentElement: { dataset }, body: { children: [] } });
  vi.stubGlobal("window", { addEventListener: (type: string, fn: (e: { persisted: boolean }) => void) => void (on[type] = fn), removeEventListener: vi.fn() });
  vi.stubGlobal("location", { reload, assign: vi.fn() });
  vi.stubGlobal("requestAnimationFrame", (fn: () => void) => fn());
  let answer: () => Response | Promise<Response> = () => new Response(JSON.stringify(pair("b1")), { headers: { "content-type": "application/json" } });
  vi.stubGlobal("fetch", vi.fn(async () => answer()));
  session.set(null);
  const empty = vi.fn();
  watchSession({ clear: vi.fn(), invalidateQueries: vi.fn(async () => undefined) } as unknown as QueryClient, vi.fn(), empty);
  on.pagehide!({ persisted: true });
  expect(dataset).toEqual({}); // nobody is signed in: nothing to hide
  session.set(pair("b1"));
  const back = () => { on.pagehide!({ persisted: true }); expect(dataset).toEqual({ asking: "" }); on.pageshow!({ persisted: true }); expect(dataset).toEqual({ asking: "" }); };

  back();
  await vi.waitFor(() => expect(dataset).toEqual({}));
  expect(session.lost).toBe(false);

  // Out of reach: shut, never shown, and nobody is signed out. The connection brings the question back.
  answer = () => { throw new TypeError("Failed to fetch"); };
  back();
  await vi.waitFor(() => expect(noAnswer.get()).toBe(true));
  expect([session.lost, dataset]).toEqual([false, { asking: "" }]);
  answer = () => new Response(JSON.stringify(pair("b1")), { headers: { "content-type": "application/json" } });
  on.online!({ persisted: false });
  await vi.waitFor(() => expect(dataset).toEqual({}));
  expect([session.lost, noAnswer.get()]).toEqual([false, false]);

  answer = () => new Response(JSON.stringify(pair("b2")), { headers: { "content-type": "application/json" } });
  back();
  await vi.waitFor(() => expect(empty).toHaveBeenCalledExactlyOnceWith(false));
  expect(reload).not.toHaveBeenCalled();
  on.pageshow!({ persisted: true }); // an emptied one has nothing to show at all
  expect(reload).toHaveBeenCalledOnce();
  session.set(null);
});

test.each(["draft-user", "another-user"])("an expired cold reload keeps drafts until %s is identified", (nextUser) => {
  session.set(null); // a new page has no in-memory claims yet
  vi.stubGlobal("document", { addEventListener: vi.fn() });
  const values: Record<string, string> = {};
  const store = Object.defineProperties(values, {
    getItem: { value: (key: string) => values[key] ?? null },
    setItem: { value: (key: string, value: string) => { values[key] = value; } },
    removeItem: { value: (key: string) => { delete values[key]; } },
  }) as unknown as Storage;
  vi.stubGlobal("sessionStorage", store);
  const owner = JSON.stringify(["o1", "draft-user"]);
  const key = draftKey(owner, "/people/$id", "person", "exit.report");
  const initial = { note: "" };
  const yours = { note: "unfinished report" };
  syncDraftPrincipal(owner);
  store.setItem(key, JSON.stringify({ base: initial, yours }));
  watchSession({ clear: vi.fn(), invalidateQueries: vi.fn() } as unknown as QueryClient, vi.fn());

  session.expire("session_idle_expired"); // refresh refused before it could identify the account
  expect(session.principal).toBeNull();
  expect(readDraft(key, initial).yours).toEqual(yours);
  session.set(pair(nextUser));
  expect(readDraft(key, initial).yours).toEqual(nextUser === "draft-user" ? yours : initial);
  session.set(null); // explicit sign-out still discards
  expect(store.getItem(key)).toBeNull();
});

test("typing for 30 minutes with no other request reports itself once a minute; 30 idle minutes send nothing", () => {
  vi.useFakeTimers();
  const handlers: Record<string, (e: Event) => void> = {};
  vi.stubGlobal("document", { addEventListener: (type: string, h: (e: Event) => void) => void (handlers[type] = h) });
  vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => undefined });
  // As the real client does: every request carries the last input (and so counts as reported).
  const sent: string[] = [];
  const ping = vi.spyOn(api, "GET").mockImplementation((async () => {
    sent.push(interactionHeaders()["x-last-interaction"] ?? "none");
    return {};
  }) as never);
  watchSession({ clear: vi.fn(), invalidateQueries: vi.fn(async () => undefined) } as unknown as QueryClient, vi.fn());
  session.set(null);
  handlers.keydown!({ isTrusted: true } as Event); // signed out: nothing to keep
  session.set(pair("u9"));
  vi.advanceTimersByTime(ACTIVITY_REPORT_MS);
  sent.length = 0;
  vi.advanceTimersByTime(30 * MIN); // idle: no input, no request (decision #27)
  expect(sent).toEqual([]);
  handlers.keydown!({ isTrusted: false } as Event); // a widget's synthetic key is not the user
  expect(sent).toEqual([]);
  for (let s = 0; s < 30 * 60; s += 20) {
    handlers.keydown!({ isTrusted: true } as Event); // a key every 20 s
    vi.advanceTimersByTime(20_000);
  }
  expect(sent).toHaveLength(30);
  expect(sent.every((h) => h !== "none")).toBe(true);
  vi.advanceTimersByTime(30 * MIN);
  expect(sent).toHaveLength(30);
  ping.mockRestore();
  session.set(null);
  vi.useRealTimers();
});

test("each session reports its input to a route that it may call", () => {
  vi.useFakeTimers();
  vi.setSystemTime(Date.now() + 365 * 24 * 60 * MIN);
  const handlers: Record<string, (e: Event) => void> = {};
  vi.stubGlobal("document", { addEventListener: (type: string, h: (e: Event) => void) => void (handlers[type] = h) });
  vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => undefined });
  const paths: string[] = [];
  const ping = vi.spyOn(api, "GET").mockImplementation((async (path: string) => void paths.push(path)) as never);
  watchSession({ clear: vi.fn(), invalidateQueries: vi.fn(async () => undefined) } as unknown as QueryClient, vi.fn());
  const report = () => {
    handlers.keydown!({ isTrusted: true } as Event);
    vi.advanceTimersByTime(ACTIVITY_REPORT_MS);
  };
  for (const kind of [{ platform: true }, {}, { former_until: "2027-03-31T00:00:00Z" }]) {
    session.set({ ...pair("op"), access_token: `h.${btoa(JSON.stringify({ sub: "op", org: "o1", roles: [], read_only: false, ...kind }))}.s` });
    report();
  }
  session.set({ ...pair("op"), access_token: `h.${btoa(JSON.stringify({ sub: "op", org: "o1", roles: [], read_only: false }))}.s` });
  session.setHandover();
  report();
  expect(paths).toEqual(["/api/platform/users/me", "/api/v1/users/me", "/api/v1/me/certificates", "/api/v1/access/ops"]);
  ping.mockRestore();
  session.set(null);
  vi.useRealTimers();
});
