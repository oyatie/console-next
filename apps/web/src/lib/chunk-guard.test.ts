import { runInNewContext } from "node:vm";
import { afterEach, expect, test, vi } from "vitest";
import { isModuleNotFoundError } from "@tanstack/router-core";
import { i18n, loadBootCatalog, t } from "@console/i18n";
import { ahead, chunk, crashed, isChunkError, localChunk } from "./chunk-guard";
import { page, SRC, type Guard } from "./chunk-guard.fixture";
import { resolveStatusOrigin } from "./live/status-origin";

test("a missing chunk reloads once per build, with a fetch of index.html that a stale cache cannot answer", () => {
  const tab = new Map<string, string>();
  const first = page(tab);
  expect(first.guard.recover()).toBe(true);
  expect(first.guard.recover()).toBe(true); // a second failure while it goes is the same reload
  expect(first.navigations).toHaveLength(1);
  expect(first.navigations[0]).toMatch(/^\/account\?_r=\d+$/);

  // The reloaded page strips the parameter before the router reads it, and fails again: no second reload.
  const second = page(tab, "/assets/index-A.js", first.navigations[0]!.slice("/account".length));
  expect(second.loc.search).toBe("");
  expect(second.guard.recover()).toBe(false);
  expect(second.navigations).toHaveLength(0);
  second.guard.loaded(); // a page that gave up is no success: the guard stays
  expect(page(tab).guard.recover()).toBe(false);

  // Another build (the other colour of a blue/green pair) has its own key, and alternating builds still stop.
  const other = page(tab, "/assets/index-B.js");
  expect(other.guard.recover()).toBe(true);
  expect(page(tab, "/assets/index-B.js").guard.recover()).toBe(false);
  expect(page(tab, "/assets/index-A.js").guard.recover()).toBe(false);
});

test("an import aborted while leaving never replaces the navigation; a restored page recovers again", () => {
  const tab = new Map<string, string>();
  const p = page(tab);
  p.listeners.beforeunload!({});
  expect(p.guard.recover()).toBe(true);
  expect(p.navigations).toEqual([]);
  expect(tab.size).toBe(0);
  p.listeners.pageshow!({});
  expect(p.guard.recover()).toBe(true);
  expect(p.navigations).toHaveLength(1);
});

test.each(["locked", "asking"])("a page %s behind its lock is not loaded anew; one that failed there is when it shows again", (state) => {
  const tab = new Map<string, string>();
  const p = page(tab);
  p.dataset[state] = "";
  p.guard.opened(); // nothing failed yet
  expect(p.guard.recover()).toBe(true);
  p.guard.opened(); // still behind it
  expect([p.navigations, tab.size]).toEqual([[], 0]);
  delete p.dataset[state];
  p.guard.opened();
  expect(p.navigations).toHaveLength(1);
});

test("a page that loads clears the guard, so a later deploy reloads once again", () => {
  const tab = new Map<string, string>();
  expect(page(tab).guard.recover()).toBe(true);
  page(tab, "/assets/index-B.js").guard.loaded();
  expect(tab.size).toBe(0);
  expect(page(tab).guard.recover()).toBe(true);
  // A reload under way is not a success either.
  const going = page(tab, "/assets/index-C.js");
  going.guard.recover();
  going.guard.loaded();
  expect(page(tab, "/assets/index-C.js").guard.recover()).toBe(false);
});

test("the reload keeps what the page's history entry holds: a form's step and the key its draft is kept under", () => {
  const tab = new Map<string, string>();
  const held = { key: "entry-1", wizardStep: "review" };
  const first = page(tab, undefined, "", held);
  first.guard.recover();
  const search = first.navigations[0]!.slice("/account".length);
  // A replaced page starts on an entry that holds nothing.
  expect(page(tab, "/assets/index-B.js", search).history.state).toEqual(held);
  // Taken once: a later entry never gets it.
  expect(page(tab, "/assets/index-B.js", "?_r=5").history.state).toBeNull();
  // A reload the person called off leaves nothing for the next page's.
  const other = new Map<string, string>();
  page(other, undefined, "", held).guard.recover();
  page(other, "/assets/index-C.js").guard.recover();
  expect(page(other, "/assets/index-D.js", "?_r=6").history.state).toBeNull();
});

test("the busting parameter keeps the rest of the query as it was written", () => {
  const p = page(new Map(), "/assets/index-A.js", "?q=%EA%B0%80+b&view=all");
  p.guard.recover();
  expect(p.navigations[0]).toMatch(/^\/account\?q=%EA%B0%80\+b&view=all&_r=\d+$/);
  expect(page(new Map(), "/assets/index-A.js", "?view=all&_r=123").loc.search).toBe("?view=all");
});

test("entry assets that fail before the entry runs reload; after it runs, lazy chunks are the bundle's to handle", async () => {
  const boot = page(new Map());
  boot.listeners.error!({ target: { tagName: "LINK", rel: "modulepreload" } });
  expect(boot.navigations).toHaveLength(1);
  const running = page(new Map());
  running.guard.start();
  running.listeners.error!({ target: { tagName: "LINK", rel: "modulepreload" } });
  running.listeners.error!({ target: { tagName: "IMG" } });
  expect(running.navigations).toHaveLength(0);
  // A build's own preload helper reports a failed dynamic import: reload once.
  running.listeners["vite:preloadError"]!({});
  await new Promise(resolve => setTimeout(resolve, 0));
  expect(running.navigations).toHaveLength(1);
});

test("a locally handled preload rejects to its boundary without reloading the form", async () => {
  const p = page(new Map());
  const error = new Error("Importing a module script failed.");
  const event = { payload: error, defaultPrevented: false, preventDefault() { this.defaultPrevented = true; } };
  p.listeners["vite:preloadError"]!(event);
  (globalThis as { consoleChunkGuard?: Guard }).consoleChunkGuard = p.guard;
  await expect(localChunk(Promise.reject(error))).rejects.toBe(error);
  await new Promise(resolve => setTimeout(resolve, 0));
  expect(event.defaultPrevented).toBe(true);
  expect(p.navigations).toEqual([]);
  // Nor does one that was only fetched ahead: whoever needs it asks again.
  await expect(ahead(() => Promise.reject(error))).resolves.toBeUndefined();
  expect(p.navigations).toEqual([]);
});

test("the static error screen says what the app's crashed screen says", async () => {
  for (const l of ["en", "ko"] as const) {
    await loadBootCatalog(l);
    i18n.set(l);
    for (const id of ["common.crashed.title", "common.crashed.reason", "common.crashed.action", "live.statusPage", "live.crashed.inputKept"] as const) expect(SRC).toContain(`"${t(id)}"`);
  }
});

function runStaticFail({ experience, locale = "ko", statusOrigin, omitGetAttribute = false, getAttributeOverride, withUrl = true }: {
  experience?: string | null;
  locale?: "ko" | "en";
  statusOrigin?: unknown;
  omitGetAttribute?: boolean;
  getAttributeOverride?: unknown;
  withUrl?: boolean;
}) {
  interface MockEl {
    tagName: string;
    id?: string;
    className?: string;
    href?: string;
    target?: string;
    rel?: string;
    textContent: string;
    hidden?: boolean;
    children: MockEl[];
    appendChild: (child: MockEl) => MockEl;
    addEventListener: () => void;
    querySelector: (selector: string) => MockEl | null;
    innerHTML: string;
  }
  const makeEl = (tagName: string): MockEl => {
    const el: MockEl = {
      tagName: tagName.toUpperCase(),
      textContent: "",
      children: [],
      appendChild(child) {
        this.children.push(child);
        return child;
      },
      addEventListener() {},
      querySelector(selector) {
        const find = (node: MockEl): MockEl | null => {
          for (const child of node.children) {
            if (
              (selector === ".state" && child.className === "state") ||
              (selector === "h2" && child.tagName === "H2") ||
              (selector === "span" && child.tagName === "SPAN") ||
              (selector === "button" && child.tagName === "BUTTON")
            ) return child;
            const nested = find(child);
            if (nested) return nested;
          }
          return null;
        };
        return find(this);
      },
      set innerHTML(_html: string) {
        const state = makeEl("div");
        state.className = "state";
        state.appendChild(makeEl("h2"));
        state.appendChild(makeEl("span"));
        const actions = makeEl("div");
        actions.className = "state__actions";
        actions.appendChild(makeEl("button"));
        state.appendChild(actions);
        this.children = [state];
      },
      get innerHTML() {
        return "";
      },
    };
    return el;
  };
  const root = makeEl("div");
  root.id = "root";
  root.hidden = false;
  const body = makeEl("body");
  let fallback: MockEl | null = null;
  const documentElement = omitGetAttribute
    ? {}
    : { getAttribute: getAttributeOverride !== undefined ? getAttributeOverride : (name: string) => (name === "data-experience" ? experience ?? null : null) };
  const document = {
    documentElement,
    body,
    querySelectorAll: () => [{ src: "http://localhost/assets/index-A.js" }],
    getElementById: (id: string) => (id === "root" ? root : id === "chunk-fallback" ? fallback : null),
    createElement: (tag: string) => {
      const el = makeEl(tag);
      if (tag === "main") fallback = el;
      return el;
    },
  };
  const window = { addEventListener: () => {} } as Record<string, unknown>;
  const loc = { pathname: "/login", search: "", hash: "", replace: () => {} };
  const history = { state: null, replaceState: () => {} };
  const storage = new Map<string, string>();
  const sessionStorage = {
    get length() { return storage.size; },
    key: () => null,
    getItem: () => null,
    setItem: () => {},
    removeItem: () => {},
  };
  const localStorage = { getItem: (k: string) => (k === "console.locale" ? locale : null) };
  runInNewContext(SRC, { window, document, location: loc, history, sessionStorage, localStorage, Date, setTimeout, ...(withUrl ? { URL } : {}) });
  const guard = window.consoleChunkGuard as Guard;
  if (statusOrigin !== undefined) guard.start(statusOrigin as string);
  guard.fail();
  const state = fallback!.querySelector(".state")!;
  return { root, fallback: fallback!, state };
}

test("static crash recovery renders status link and input-kept reassurance in console experience only", async () => {
  for (const locale of ["ko", "en"] as const) {
    await loadBootCatalog(locale);
    i18n.set(locale);
    const { root, state } = runStaticFail({ experience: "console", locale });
    expect(root.hidden).toBe(true);
    const extras = state.children.find(c => c.className === "state__extras");
    expect(extras).toBeDefined();
    const link = extras!.children.find(c => c.tagName === "A");
    expect(link).toBeDefined();
    expect(link!.className).toBe("btn btn--sm");
    expect(link!.href).toBe("https://status.cosskorea.com");
    expect(link!.target).toBe("_blank");
    expect(link!.rel).toBe("noopener noreferrer");
    expect(link!.textContent).toBe(t("live.statusPage"));
    const note = extras!.children.find(c => c.className === "muted");
    expect(note).toBeDefined();
    expect(note!.textContent).toBe(t("live.crashed.inputKept"));
  }

  const custom = runStaticFail({ experience: "console", statusOrigin: "https://status.staging.example" });
  expect(custom.state.children.find(c => c.className === "state__extras")!.children[0]!.href).toBe("https://status.staging.example");

  const fallbackInvalid = runStaticFail({ experience: "console", statusOrigin: "javascript:alert(1)" });
  expect(fallbackInvalid.state.children.find(c => c.className === "state__extras")!.children[0]!.href).toBe("https://status.cosskorea.com");

  const fallbackEmpty = runStaticFail({ experience: "console", statusOrigin: "   " });
  expect(fallbackEmpty.state.children.find(c => c.className === "state__extras")!.children[0]!.href).toBe("https://status.cosskorea.com");

  for (const caseOpts of [{ experience: "baseline" }, { experience: "unknown-exp" }, { experience: null }, { omitGetAttribute: true }, { getAttributeOverride: "not-a-function" }, { getAttributeOverride: true }]) {
    const { state } = runStaticFail(caseOpts);
    expect(state.children.find(c => c.className === "state__extras")).toBeUndefined();
  }

  const warmClear = runStaticFail({ experience: "warm-clear" });
  expect(warmClear.state.children.find(c => c.className === "state__extras")).toBeDefined();
});

test("static crash recovery resolveOrigin maintains strict parity with resolveStatusOrigin", () => {
  const inputs: string[] = [
    "https://status.cosskorea.com", "https://STATUS.COSSKOREA.COM", "https://status.cosskorea.com:443", "https://status.staging.example:8443",
    "http://localhost", "http://localhost:80", "HTTP://LOCALHOST:8787", "http://127.0.0.1:4173", "http://[::1]:8787",
    "https://status.cosskorea.com@evil.com", "https://evil.com@status.cosskorea.com", "https://user:pass@status.cosskorea.com",
    "https://evil.com\\status.cosskorea.com", "https://evil.com\\@status.cosskorea.com",
    "\nhttps://status.cosskorea.com", "https://status.cosskorea.com\t", "https://evil.com\u0000", "https://evil.com\u0007",
    "https://evil%2f.com", "https://evil*com", "https://evil,com", "https://evil;com", "https://evil'com", "https://evil\"com", "https://evil com",
    "https://status.cosskorea.com:0", "http://localhost:0", "http://127.0.0.1:0", "https://status.cosskorea.com:99999", "http://localhost:99999",
    "https://.", "https://..", "https://[", "https://a:b:c", "https://:8443",
    "https://status.cosskorea.com/", "https://status.cosskorea.com/.", "https://status.cosskorea.com/..",
    "https://status.cosskorea.com/path", "https://status.cosskorea.com?x=1", "https://status.cosskorea.com#y",
    "http://evil.com", "http://localhost.evil.com", "javascript:alert(1)", "data:text/html,<script>alert(1)</script>", "", "   ",
  ];
  for (const raw of inputs) {
    const expected = resolveStatusOrigin(raw);
    for (const withUrl of [true, false]) {
      const { state } = runStaticFail({ experience: "console", statusOrigin: raw, withUrl });
      expect(state.children.find(c => c.className === "state__extras")!.children[0]!.href, `input=${JSON.stringify(raw)} withUrl=${withUrl}`).toBe(expected);
    }
  }
  for (const nonString of [null, 123, true, {}, new String("https://evil.com")]) {
    for (const withUrl of [true, false]) {
      const { state } = runStaticFail({ experience: "console", statusOrigin: nonString, withUrl });
      expect(state.children.find(c => c.className === "state__extras")!.children[0]!.href).toBe("https://status.cosskorea.com");
    }
  }
});

afterEach(() => { delete (globalThis as { consoleChunkGuard?: unknown }).consoleChunkGuard; vi.unstubAllGlobals(); });

test("static crash recovery hides the previous screen before showing its reload", () => {
  const root = { hidden: false };
  vi.stubGlobal("document", { getElementById: () => root });
  const fail = vi.fn(() => expect(root.hidden).toBe(true));
  vi.stubGlobal("consoleChunkGuard", { fail });
  crashed();
  expect(fail).toHaveBeenCalledOnce();
});

test("a lazy import reloads through the guard, then fails with an error TanStack's own reload does not act on", async () => {
  const gone = new Error("Failed to fetch dynamically imported module: http://localhost/assets/Account-X.js");
  expect(isChunkError(gone) && isModuleNotFoundError(gone)).toBe(true);
  expect(isChunkError(new Error("Importing a module script failed."))).toBe(true);
  expect(isChunkError(new Error("Unable to preload CSS for /assets/a.css"))).toBe(true);
  expect(isChunkError(new TypeError("x is not a function"))).toBe(false);

  let reloads = 0;
  (globalThis as { consoleChunkGuard?: unknown }).consoleChunkGuard = { recover: () => ++reloads === 1 };
  const pending = await Promise.race([chunk(Promise.reject(gone)).then(() => "settled"), new Promise((r) => setTimeout(() => r("pending"), 20))]);
  expect(pending).toBe("pending"); // the page is going: the screen stays suspended, never an error flash
  const after = await chunk(Promise.reject(gone)).catch((e: Error) => e);
  expect(after).toBeInstanceOf(Error);
  expect(isModuleNotFoundError(after)).toBe(false);
  expect((after as Error).cause).toBe(gone);
  // Not a missing chunk (e.g. the module threw while evaluating): passed through, no reload.
  const other = new TypeError("boom");
  await expect(chunk(Promise.reject(other))).rejects.toBe(other);
  expect(reloads).toBe(2);
});
