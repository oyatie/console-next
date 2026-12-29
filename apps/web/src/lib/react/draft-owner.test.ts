// SPDX-License-Identifier: LicenseRef-Proprietary
import { globSync, readFileSync } from "node:fs";
import { afterEach, expect, test, vi } from "vitest";
import { draftKey, DEVICE_KEYS, ownerReplaced, syncDraftPrincipal } from "./draft-owner";

const X = JSON.stringify(["o1", "x"]);
const Y = JSON.stringify(["o1", "y"]);
/** That this build was already loaded anew: nobody's, and it stays. */
const RELOADED = "console.chunk-reload:https://app.example/assets/index-1.js";
type Kept = { device?: string[]; tab?: (person: string) => string[]; browser?: (person: string) => string[] };
/** Every place that writes to the browser's stores, one entry a write: a new one fails here until its key is judged. */
const WRITERS: Record<string, Kept> = {
  "apps/web/public/chunk-guard.js": { tab: () => ["console.chunk-reload:state", RELOADED] },
  "apps/web/src/auth/idle.ts": { device: ["console.lastInteraction"] },
  "apps/web/src/auth/sign-in-id.ts": { device: ["console.signIn.domains"] },
  "apps/web/src/experience/dom.ts": { device: ["console.experience", "console.experience.source"] },
  "apps/web/src/features/attendance/ui/use-drafts.ts": { tab: (p) => [draftKey(p, "attendance", "2026-10", "grid")] },
  "apps/web/src/features/attendance/ui/use-shown-period.ts": { tab: () => ["console.attendanceMonth"] },
  "apps/web/src/features/entity/ui/use-entity-draft.ts": { tab: () => ["console.entityDraft:k1"] },
  "apps/web/src/features/import/domain/job.ts": { browser: () => ["console.import.applyJob"] },
  "apps/web/src/features/import/ui/use-sheet-draft.ts": { tab: (p) => [draftKey(p, "/people/import", "roster", "sheet")] },
  "apps/web/src/features/me/ui/use-clock.ts": { device: ["console.clock.server-ahead"] },
  "apps/web/src/features/payslip/ui/hidden-pay.tsx": { device: ["console.hidePay"] },
  "apps/web/src/features/people/ui/use-roster-columns.ts": { device: ["console.roster.columns", "console.roster.density"] },
  "apps/web/src/lib/prefs.ts": { device: ["console.singleKeys"] },
  "apps/web/src/lib/react/draft-owner.ts": { tab: () => ["console.draft.principal"] },
  "apps/web/src/lib/react/session.ts": { tab: (p) => [draftKey(p, "session", "", "return")] },
  "apps/web/src/lib/react/use-draft.ts": { tab: (p) => [draftKey(p, "/people/$id", "record", "exit.report")] },
  "apps/web/src/reference/directory/domain/export.ts": { browser: () => ["console.export.purpose"] },
  "apps/web/src/shell/console/tab-storage.ts": { browser: (p) => [`console.tabs.${p}`, `console.tabs.${p}.active`] },
  "apps/web/src/shell/entity-scope.ts": { tab: () => ["console.entityScope"] },
  "apps/web/src/shell/frame/shell-frame.tsx": { browser: (p) => [`console.nav.${p}`] },
  "apps/web/src/shell/locale.ts": { device: ["console.locale"] },
  "apps/web/src/shell/phase-band.tsx": { browser: (p) => [`console.phase.dismissed.${p}`] },
  "apps/web/src/shell/theme.ts": { device: ["console.theme"] },
  "packages/api/src/web.ts": { device: ["console.signOut.owed"] },
  "apps/web/src/ui/org-canvas/minimap.tsx": { browser: (p) => [`console.orgCanvas.minimap.${(JSON.parse(p) as string[])[1]}`] },
};

function storage(keys: string[]) {
  const values = Object.fromEntries(keys.map((key) => [key, key]));
  return Object.defineProperties(values, {
    getItem: { value: (key: string) => values[key] ?? null },
    setItem: { value: (key: string, value: string) => { values[key] = value; } },
    removeItem: { value: (key: string) => { delete values[key]; } },
  }) as unknown as Storage;
}
afterEach(() => vi.unstubAllGlobals());

test("every write to the browser's stores is listed above", () => {
  const files = globSync(["apps/web/public/*.js", "apps/web/src/**/*.{ts,tsx}", "packages/*/src/**/*.{ts,tsx}"])
    .filter((file) => !/\.(test|spec)\.|fixture/.test(file));
  expect(files.length).toBeGreaterThan(1000);
  const found = Object.fromEntries(files.map((file) => {
    const source = readFileSync(file, "utf8");
    expect(source, file).not.toMatch(/indexedDB|document\.cookie\s*=|\b(?:local|session)Storage\s*(?:\[|\.(?!getItem|setItem|removeItem|key\b|length)\w+\s*=[^=])/);
    return [file, source.split(".setItem(").length - 1] as const;
  }).filter(([, writes]) => writes).sort());
  expect(found).toEqual(Object.fromEntries(Object.entries(WRITERS).map(([file, kept]) =>
    [file, (kept.device ?? []).length + (kept.tab?.(X) ?? []).length + (kept.browser?.(X) ?? []).length])));
});

test("another person finds nothing of the one before, and keeps what is the device's or their own", () => {
  const all = Object.values(WRITERS);
  const device = all.flatMap((kept) => kept.device ?? []);
  expect(device.filter((key) => !DEVICE_KEYS.has(key))).toEqual([]);
  const tab = storage(["another-library", ...device, ...all.flatMap((kept) => kept.tab?.(X) ?? [])]);
  const browser = storage([...device, ...all.flatMap((kept) => [...(kept.browser?.(X) ?? []), ...(kept.browser?.(Y) ?? [])])]);
  vi.stubGlobal("sessionStorage", tab);
  vi.stubGlobal("localStorage", browser);
  tab.setItem("console.draft.principal", X);
  browser.setItem("console.draft.principal", X);
  const before = [Object.keys(tab), Object.keys(browser)];
  syncDraftPrincipal(X);
  expect([Object.keys(tab), Object.keys(browser)]).toEqual(before);

  syncDraftPrincipal(null);
  expect(Object.keys(tab).filter((key) => !DEVICE_KEYS.has(key))).toEqual([RELOADED]);

  syncDraftPrincipal(Y);
  expect(Object.keys(tab).filter((key) => !DEVICE_KEYS.has(key))).toEqual([RELOADED, "console.draft.principal"]);
  expect(Object.keys(browser).filter((key) => !DEVICE_KEYS.has(key) && !key.includes(Y))).toEqual(["console.draft.principal"]);
  expect(Object.keys(browser)).toEqual(expect.arrayContaining([...device, `console.nav.${Y}`]));
});

test("a tab that was somebody else's is known as such while its document lives", () => {
  vi.stubGlobal("sessionStorage", storage([]));
  syncDraftPrincipal(X);
  expect(ownerReplaced()).toBe(false);
  syncDraftPrincipal(Y); // X's session ended, and the page was loaded anew before Y signed in
  expect(ownerReplaced()).toBe(true);
  syncDraftPrincipal(Y); // every renewal of the session comes by here
  expect(ownerReplaced()).toBe(true);
});

/** regression: a sign-in forgot that the page had been loaded anew for a missing part, so it was loaded once more. */
test("a sign-in keeps the mark of a reload and drops the form's step kept for it", () => {
  const tab = storage([RELOADED, "console.chunk-reload:state"]);
  vi.stubGlobal("sessionStorage", tab);
  vi.stubGlobal("localStorage", storage([]));
  syncDraftPrincipal(Y);
  expect(Object.keys(tab)).toEqual([RELOADED, "console.draft.principal"]);
});
