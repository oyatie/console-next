// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterEach, expect, test } from "vitest";
import { chunk } from "./chunk-guard";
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
