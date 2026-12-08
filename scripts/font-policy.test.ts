// SPDX-License-Identifier: LicenseRef-Proprietary
import { mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { build, createServer, type ViteDevServer } from "vite";
import { afterAll, beforeAll, describe, expect, test } from "vitest";

test("built optional subsets stay within the base font preload budget", async () => {
  const temp = mkdtempSync(resolve("apps/web/.font-test-"));
  try {
    const input = resolve(temp, "index.html");
    writeFileSync(input, '<html><head></head><body><script type="module">import "/src/app.css"</script></body></html>');
    await build({ configFile: resolve("apps/web/vite.config.ts"), configLoader: "native", root: resolve("apps/web"), logLevel: "silent", build: { outDir: resolve(temp, "dist"), rollupOptions: { input } } });
    const dist = resolve(temp, "dist");
    const css = readdirSync(resolve(dist, "assets")).filter(f => f.endsWith(".css")).map(f => readFileSync(resolve(dist, "assets", f), "utf8")).join("\n");
    const declared = [...css.matchAll(/@font-face\s*\{([^}]+)\}/g)].map(m => m[1]!);
    // No face of any family may swap into a painted screen: a face that misses the first paint is never used.
    for (const face of declared) expect(face).toMatch(/font-display:optional/);
    const faces = declared.filter(face => face.includes("Pretendard Variable"));
    // Keep all 92 optional faces for names outside the UI catalogs.
    expect(faces).toHaveLength(93);
    for (const face of faces) {
      expect(face).toMatch(/font-display:optional/);
      expect(face).toMatch(/font-weight:45 920/);
      expect(face).toContain("unicode-range");
    }
    const html = readFileSync(resolve(dist, input.slice(resolve("apps/web").length + 1)), "utf8");
    const preloads = [...html.matchAll(/<link\b[^>]*>/g)].filter(([link]) => /\brel="preload"/.test(link) && /\bas="font"/.test(link));
    expect(preloads).toHaveLength(1);
    expect(preloads[0]![0]).toContain("catalog");
    const catalog = faces.find(face => face.includes("catalog-"))!;
    expect(catalog).toContain("Pretendard Variable Catalog");
    expect(css).toContain("--font-catalog:");
    const bytes = preloads.reduce((sum, [link]) => sum + statSync(resolve(dist, link.match(/href="\/?([^"]+)"/)![1]!)).size, 0);
    // 95f8fae preloads three dynamic subsets (round8-proof/evidence.json).
    expect(bytes).toBeLessThanOrEqual(87_764);
    expect(css).not.toContain("Pretendard Fallback");
  } finally { rmSync(temp, { recursive: true, force: true }); }
}, 30_000);

// The build check above sees the faces app.css brings in. A face declared in any other stylesheet, or a package's
// stylesheet imported from one, would escape it and could swap into a painted screen.
test("every face a source stylesheet declares is optional, and only app.css brings in a package's faces", () => {
  const sheets = (dir: string): string[] => readdirSync(dir, { withFileTypes: true }).flatMap(entry =>
    entry.name === "node_modules" ? [] : entry.isDirectory() ? sheets(`${dir}/${entry.name}`) : entry.name.endsWith(".css") ? [`${dir}/${entry.name}`] : []);
  const found = ["apps/web/src", "apps/web/public", "packages"].flatMap(sheets).map(file => ({ file, css: readFileSync(file, "utf8") }));
  const faces = found.flatMap(({ file, css }) => [...css.matchAll(/@font-face\s*\{([^}]*)\}/g)].map(m => ({ file, face: m[1]! })));
  expect(faces.length).toBeGreaterThan(0);
  for (const { file, face } of faces) expect(face, file).toMatch(/font-display:\s*optional/);
  const imports = found.flatMap(({ file, css }) => [...css.matchAll(/@import\s+(?:url\()?["']([^"']+)["']/g)].filter(m => !m[1]!.startsWith(".")).map(m => `${file} ${m[1]}`));
  expect(imports.filter(line => !line.startsWith("apps/web/src/app.css "))).toEqual([]);
});

// A browser test starts its own dev server without the app's config, so the policy lives in the shared PostCSS config:
// a face left to swap there lands late under load and moves a screen the test is measuring.
describe("a dev server without the app's config", () => {
  let server: ViteDevServer;
  beforeAll(async () => {
    server = await createServer({ configFile: false, cacheDir: ".cache/font-policy-test", logLevel: "silent", optimizeDeps: { noDiscovery: true },
      server: { middlewareMode: true, hmr: false, watch: null } });
  }, 30_000);
  afterAll(() => server?.close());
  test("serves every Pretendard face optional too", async () => {
    const css = (await server.transformRequest("/apps/web/src/app.css?inline"))?.code ?? "";
    const displays = [...css.matchAll(/font-display:\s*(\w+)/g)].map(m => m[1]);
    expect(displays.length).toBeGreaterThanOrEqual(93);
    expect(displays.filter(display => display !== "optional")).toEqual([]);
  });
});
