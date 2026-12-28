// SPDX-License-Identifier: LicenseRef-Proprietary
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";

export const SRC = readFileSync(new URL("../../public/chunk-guard.js", import.meta.url), "utf8");
export type Guard = { away(): boolean; line(): Promise<void>; missing(): boolean; tells(on: boolean): void; moving(on: boolean): void; reload(): void; handled(error: unknown): void; recover(): boolean; opened(): void; loaded(): void; fail(): void; start(statusOrigin?: string): void };

/** The guard asks for the line first, so what it does about a missing chunk shows one turn later. */
export const turn = () => new Promise<void>(resolve => setTimeout(resolve, 0));

/** One page load of public/chunk-guard.js over a tab's sessionStorage: what it navigated to, and its API. */
export function page(storage: Map<string, string>, entry = "/assets/index-A.js", search = "", state: unknown = null, answer: () => Promise<{ status: number }> = async () => ({ status: 200 })) {
  const navigations: string[] = [];
  const said: boolean[] = [];
  const listeners: Record<string, (e: unknown) => void> = {};
  const loc = { pathname: "/account", search, hash: "", replace: (u: string) => navigations.push(u) };
  const history = { state, replaceState: (s: unknown, _: string, u: string) => {
    history.state = s;
    loc.search = u.includes("?") ? u.slice(u.indexOf("?")) : "";
  } };
  const sessionStorage = {
    get length() {
      return storage.size;
    },
    key: (i: number) => [...storage.keys()][i] ?? null,
    getItem: (k: string) => storage.get(k) ?? null,
    setItem: (k: string, v: string) => void storage.set(k, v),
    removeItem: (k: string) => void storage.delete(k),
  };
  const window = {
    addEventListener: (type: string, f: (e: unknown) => void) => (listeners[type] = f),
    dispatchEvent: () => void said.push(guard().away()),
  } as Record<string, unknown>;
  const guard = () => window.consoleChunkGuard as Guard;
  const dataset: Record<string, string> = {};
  const document = { documentElement: { dataset }, querySelectorAll: () => [{ src: `http://localhost${entry}` }] };
  runInNewContext(SRC, { window, document, location: loc, history, sessionStorage, Date, setTimeout, clearTimeout, AbortController, Event, fetch: answer });
  return { navigations, listeners, loc, history, said, dataset, guard: guard() };
}
