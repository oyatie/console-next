// SPDX-License-Identifier: LicenseRef-Proprietary
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";

export const SRC = readFileSync(new URL("../../public/chunk-guard.js", import.meta.url), "utf8");
export type Guard = { handled(error: unknown): void; recover(): boolean; opened(): void; loaded(): void; fail(): void; start(statusOrigin?: string): void };

/** One page load of public/chunk-guard.js over a tab's sessionStorage: what it navigated to, and its API. */
export function page(storage: Map<string, string>, entry = "/assets/index-A.js", search = "", state: unknown = null) {
  const navigations: string[] = [];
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
  const window = { addEventListener: (type: string, f: (e: unknown) => void) => (listeners[type] = f) } as Record<string, unknown>;
  const dataset: Record<string, string> = {};
  const document = { documentElement: { dataset }, querySelectorAll: () => [{ src: `http://localhost${entry}` }] };
  runInNewContext(SRC, { window, document, location: loc, history, sessionStorage, Date, setTimeout });
  return { navigations, listeners, loc, history, dataset, guard: window.consoleChunkGuard as Guard };
}
