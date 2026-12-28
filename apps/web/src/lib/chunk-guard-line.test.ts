// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterEach, expect, test } from "vitest";
import { chunk, followMoves } from "./chunk-guard";
import { page, turn, type Guard } from "./chunk-guard.fixture";

afterEach(() => { delete (globalThis as { consoleChunkGuard?: Guard }).consoleChunkGuard; });

test.each([["nothing answers", () => Promise.reject(new TypeError("Failed to fetch"))], ["only the relay answers", async () => ({ status: 502 })]] as const)(
  "without a line (%s) the page stays and says so once; it reloads when the line is back", async (_, cut) => {
  let answer: () => Promise<{ status: number }> = cut;
  const p = page(new Map(), undefined, "", null, () => answer());
  p.guard.start();
  expect(p.guard.recover()).toBe(true);
  expect(p.guard.recover()).toBe(true);
  await turn();
  p.listeners.online!({}); // a network that leads nowhere
  await turn();
  expect(p.navigations).toEqual([]);
  expect(p.said).toEqual([true]);
  answer = async () => ({ status: 200 });
  p.listeners.online!({});
  await turn();
  expect(p.said).toEqual([true, false]);
  expect(p.navigations).toHaveLength(1);
});

test.each(["locked", "asking"])("a page %s behind its lock is not loaded anew; one that failed there is when it shows again", async (state) => {
  const tab = new Map<string, string>(), p = page(tab);
  p.dataset[state] = "";
  p.guard.opened(); // nothing failed yet
  expect(p.guard.recover()).toBe(true);
  p.guard.opened(); // still behind it
  expect([p.navigations, tab.size]).toEqual([[], 0]);
  delete p.dataset[state];
  p.guard.opened();
  await turn();
  expect(p.navigations).toHaveLength(1);
});

test("a page locked while the line was gone stays as it is when the line is back, and reloads once after the sign-in", async () => {
  let answer: () => Promise<{ status: number }> = () => Promise.reject(new TypeError("Failed to fetch"));
  const tab = new Map<string, string>(), step = { step: 2 }, p = page(tab, undefined, "", step, () => answer());
  p.guard.start();
  expect(p.guard.recover()).toBe(true);
  await turn();
  p.dataset.locked = "";
  answer = async () => ({ status: 200 });
  p.listeners.online!({});
  await turn();
  expect(p.said).toEqual([true, false]);
  expect(p.navigations).toEqual([]);
  delete p.dataset.locked;
  p.guard.opened();
  p.guard.opened();
  await turn();
  expect(p.navigations).toHaveLength(1);
  const next = page(tab, undefined, "?_r=1", null);
  expect(next.history.state).toEqual(step);
  expect(next.guard.recover()).toBe(false);
});

test("a page whose lock opens before the line is back reloads with the line", async () => {
  let answer: () => Promise<{ status: number }> = () => Promise.reject(new TypeError("Failed to fetch"));
  const p = page(new Map(), undefined, "", null, () => answer());
  p.guard.start();
  p.dataset.asking = "";
  expect(p.guard.recover()).toBe(true);
  delete p.dataset.asking;
  p.guard.opened();
  await turn();
  expect(p.navigations).toEqual([]);
  answer = async () => ({ status: 200 });
  p.listeners.online!({});
  await turn();
  expect(p.navigations).toHaveLength(1);
});

test("a part asked for without a line opens when it is back, and the page is never reloaded", async () => {
  let answer: () => Promise<{ status: number }> = () => Promise.reject(new TypeError("Failed to fetch"));
  const p = page(new Map(), undefined, "", null, () => answer());
  p.guard.start();
  (globalThis as { consoleChunkGuard?: Guard }).consoleChunkGuard = p.guard;
  let asked = 0;
  const part = chunk(async () => {
    if (++asked > 1) return "part";
    const payload = new TypeError("Failed to fetch dynamically imported module: http://localhost/assets/Account-X.js");
    p.listeners["vite:preloadError"]!({ payload, defaultPrevented: false, preventDefault(this: { defaultPrevented: boolean }) { this.defaultPrevented = true; } });
    throw payload;
  });
  await turn();
  await turn();
  expect(asked).toBe(1);
  answer = async () => ({ status: 200 });
  p.listeners.online!({});
  await expect(part).resolves.toBe("part");
  await turn();
  expect(p.navigations).toEqual([]);
});

test("a part that a deployment took away is asked for once more, then the page reloads once", async () => {
  const p = page(new Map());
  p.guard.start();
  (globalThis as { consoleChunkGuard?: Guard }).consoleChunkGuard = p.guard;
  let asked = 0;
  void chunk(async () => { asked++; throw new TypeError("Failed to fetch dynamically imported module: http://localhost/assets/Account-X.js"); });
  await turn();
  await turn();
  expect(asked).toBe(2);
  expect(p.navigations).toHaveLength(1);
});

/** A window somebody works in: its page is up and was pressed in, and it has a place that says when a part is missing. */
function atWork(tab = new Map<string, string>(), answer?: () => Promise<{ status: number }>) {
  const p = page(tab, undefined, "", null, answer);
  p.guard.start();
  p.guard.tells(true);
  p.guard.loaded();
  p.listeners.pointerdown!({});
  return p;
}

test("a page somebody works in is never loaded anew by itself: it says that a part is missing, and the next page brings the new files", async () => {
  let answer: () => Promise<{ status: number }> = () => Promise.reject(new TypeError("Failed to fetch"));
  const p = atWork(undefined, () => answer());
  expect(p.guard.recover()).toBe(true);
  await turn();
  expect(p.guard.missing()).toBe(false); // the lost line is what it says first
  answer = async () => ({ status: 200 });
  p.listeners.online!({});
  await turn();
  expect([p.guard.missing(), p.navigations]).toEqual([true, []]);
  p.guard.moving(true);
  await turn();
  expect(p.navigations).toHaveLength(1);
});

// Some browsers remember a script that failed and refuse it again at once, line or not.
test("a part that fails again although the server answers leaves the page somebody typed in, and offers the reload", async () => {
  const p = atWork();
  (globalThis as { consoleChunkGuard?: Guard }).consoleChunkGuard = p.guard;
  let asked = 0;
  void chunk(async () => { asked++; throw new TypeError("Failed to fetch dynamically imported module: http://localhost/assets/Account-X.js"); });
  await turn();
  await turn();
  await turn();
  expect([asked, p.guard.missing(), p.navigations]).toEqual([2, true, []]);
});

test("a move called off while the line was gone leaves the page as it is", async () => {
  let answer: () => Promise<{ status: number }> = () => Promise.reject(new TypeError("Failed to fetch"));
  const tab = new Map<string, string>(), p = atWork(tab, () => answer());
  p.guard.moving(true);
  expect(p.guard.recover()).toBe(true);
  p.guard.moving(false);
  answer = async () => ({ status: 200 });
  p.listeners.online!({});
  await turn();
  await turn();
  expect([p.guard.missing(), p.navigations, tab.size]).toEqual([true, [], 0]);
});

test("a page nobody has done anything in yet still loads the new files by itself, also one that has just come", async () => {
  const p = atWork();
  p.guard.moving(true);
  expect(p.guard.recover()).toBe(true);
  await turn();
  expect([p.guard.missing(), p.navigations.length]).toEqual([false, 1]);
});

test("a reload the person called off does not hold up the next page", async () => {
  const p = atWork();
  p.guard.recover();
  await turn();
  p.guard.reload();
  p.guard.moving(true);
  await turn();
  expect(p.navigations).toHaveLength(2);
});

test.each(["pointerdown", "keydown", "input"])("whoever stayed on the page when asked is told of a lost line again (%s)", async (type) => {
  const p = atWork(undefined, () => Promise.reject(new TypeError("Failed to fetch")));
  p.listeners.beforeunload!({});
  void p.guard.line();
  await turn();
  expect(p.said).toEqual([]);
  p.listeners[type]!({});
  p.listeners.online!({});
  await turn();
  expect(p.said).toEqual([true]);
});

test("an error screen stays when its page is asked for again by a press, until another page opens or somebody types", () => {
  const tab = new Map<string, string>();
  expect(page(tab).guard.recover()).toBe(true); // this build's one reload
  const p = page(tab);
  p.guard.start();
  p.guard.tells(true);
  expect(p.guard.recover()).toBe(false);
  p.listeners.pointerdown!({});
  p.listeners.keydown!({});
  expect(p.guard.recover()).toBe(false);
  p.guard.moving(true);
  p.listeners.pointerdown!({});
  expect(p.guard.recover()).toBe(true);
  expect(p.navigations).toEqual([]);

  const typed = page(tab);
  typed.guard.start();
  typed.guard.tells(true);
  expect(typed.guard.recover()).toBe(false);
  typed.listeners.input!({});
  expect(typed.guard.recover()).toBe(true);
  expect(typed.navigations).toEqual([]);
});

test("the page in view loaded again is no move: nobody has worked in it for that", () => {
  const told: boolean[] = [], on: Record<string, (e: { pathChanged: boolean }) => void> = {};
  (globalThis as { consoleChunkGuard?: Partial<Guard> }).consoleChunkGuard = { moving: go => void told.push(go) };
  followMoves({ subscribe: (type, listener) => { on[type] = listener as (e: { pathChanged: boolean }) => void; return () => {}; } });
  const load = (pathChanged: boolean) => on.onBeforeNavigate!({ pathChanged });
  load(true); // the first page
  on.onResolved!({ pathChanged: true });
  load(false); // its session is restored
  on.onResolved!({ pathChanged: false });
  expect(told).toEqual([true]);
  load(true);
  load(false); // called off on the way
  expect(told).toEqual([true, true, false]);
});
