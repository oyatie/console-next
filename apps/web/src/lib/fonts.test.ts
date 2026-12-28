// SPDX-License-Identifier: LicenseRef-Proprietary
import { readFileSync, readdirSync } from "node:fs";
import { afterEach, beforeAll, expect, test, vi } from "vitest";
import { i18n, loadCatalog } from "@console/i18n";
import { prepareFonts, screen } from "./fonts";

beforeAll(() => loadCatalog(i18n.locale));
afterEach(() => vi.unstubAllGlobals());

test("a screen renders without forcing optional fonts to load during its first paint", async () => {
  const load = vi.fn(() => new Promise(() => {}));
  vi.stubGlobal("document", { fonts: { load } });
  const module = { screen: true };
  await expect(screen(() => Promise.resolve(module))()).resolves.toBe(module);
  expect(load).not.toHaveBeenCalled();
});

test("a screen import still reports its chunk failure", async () => {
  const error = new Error("screen unavailable");
  await expect(screen(() => Promise.reject(error))()).rejects.toBe(error);
});

test.each(["pending", "failed", "ready"])("the boot font is %s: choose its metrics once before rendering", async state => {
  const held = Promise.withResolvers<void>();
  const load = vi.fn(() => held.promise);
  const dataset: Record<string, string> = {};
  vi.stubGlobal("document", { querySelector: () => ({ href: "/catalog.woff2", dataset: { uiFont: "Pretendard Variable Catalog" } }), fonts: { load }, documentElement: { dataset } });
  vi.stubGlobal("performance", { getEntriesByName: () => state === "pending" ? [] : [{ entryType: "resource", responseEnd: 1 }] });
  let painted = false;
  const boot = prepareFonts().then(() => { painted = true; });
  await Promise.resolve();
  if (state !== "pending") {
    expect(painted).toBe(false);
    expect(load).toHaveBeenCalledExactlyOnceWith('1em "Pretendard Variable Catalog"');
  } else expect(load).not.toHaveBeenCalled();
  if (state === "failed") held.reject(new Error("invalid font")); else held.resolve();
  await boot;
  expect(painted).toBe(true);
  expect(dataset).toEqual(state === "ready" ? {} : { fontFallback: "" });
});

test("a boot screen waits for boot copy without loading the screen catalog", async () => {
  vi.resetModules();
  const copy = Promise.withResolvers<void>();
  const loadFullCatalog = vi.fn();
  const loadBootCatalog = vi.fn(() => copy.promise);
  vi.doMock("@console/i18n", () => ({ i18n: { locale: "ko" }, loadBootCatalog, loadCatalog: loadFullCatalog }));
  try {
    const { bootScreen } = await import("./fonts");
    const module = { login: true };
    let painted = false;
    const loading = bootScreen(async () => module)().then(value => { painted = true; return value; });
    await Promise.resolve();
    expect(painted).toBe(false);
    expect(loadBootCatalog).toHaveBeenCalledExactlyOnceWith("ko");
    expect(loadFullCatalog).not.toHaveBeenCalled();
    copy.resolve();
    await expect(loading).resolves.toBe(module);
  } finally { copy.resolve(); vi.doUnmock("@console/i18n"); }
});

// The face a screen is drawn in is chosen once, before the first paint: only prepareFonts sets the fallback flag (it never
// clears it), it forces the one boot face, and the root is created after it. Anything else could swap a painted screen's face.
test("the face is chosen once before the first paint and nothing swaps it after", () => {
  const web = new URL("../../", import.meta.url);
  const files = [...readdirSync(new URL("src", web), { recursive: true, encoding: "utf8" }).filter(f => /\.(tsx?|jsx?)$/.test(f) && !/\.test\./.test(f)).map(f => `src/${f}`), "index.html"];
  const found: Record<string, string[]> = {};
  for (const file of files) {
    const lines = readFileSync(new URL(file, web), "utf8").split("\n").map(line => line.trim()).filter(line => /fontFallback|font-fallback|fonts\.(load|add|delete|clear)\(|new FontFace\(/.test(line));
    if (lines.length) found[file] = lines;
  }
  expect(found).toEqual({
    "src/lib/fonts.ts": [
      'document.documentElement.dataset.fontFallback = "";',
      "await document.fonts.load(`1em ${JSON.stringify(preload.dataset.uiFont)}`);",
      'document.documentElement.dataset.fontFallback = "";',
    ],
  });
  expect(readFileSync(new URL("src/main.tsx", web), "utf8")).toMatch(/void prepareFonts\(\)\.then\(\(\) => \{\s+root = createRoot\(/);
});
