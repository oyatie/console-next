// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, type Page, type PlaywrightTestOptions } from "@playwright/test";
import type { DateStyle } from "@console/i18n";
import { experiences, resolveExperience } from "../apps/web/src/experience/table";
import { EXPERIENCE_KEY } from "../apps/web/src/lib/prefs";
import { PORTS } from "./slot";

/** Classic-look pins (pixels, Classic-only layout and words, Classic phone layouts) are tagged `@baseline`; the mock config runs them in its `baseline` project. */
export const BASELINE = /@baseline/;

/**
 * The mock suite's storage seed, for `test.use({ storageState })`: `id` stored on the device, which public/prefs.js
 * paints before the first frame. Stored with no source it reads as a personal choice, so it also outranks an
 * organization default. No id stores nothing, so the shipped default runs. The mock config builds its own seed
 * here, so a spec that names a style keeps every origin the config sets. The product opens a stored Classic in
 * Console and rewrites it on its first sync; a Classic seed reaches Classic through the kill switch the mocked shell
 * turns on (`classicKillSwitch`).
 */
export function experienceState(id?: string) {
  if (!id) return { cookies: [], origins: [] };
  if (!experiences.some(experience => experience.id === id)) throw new Error(`unknown experience "${id}": expected ${experiences.map(experience => experience.id).join(", ")}`);
  return { cookies: [], origins: [{ origin: `http://localhost:${PORTS.web}`, localStorage: [{ name: EXPERIENCE_KEY, value: id }] }] };
}

/**
 * The style a test's page paints, read from the `storageState` fixture the test was given (the project's seed, or a
 * describe's `test.use`), not from the page: the seeded id, else the shipped default.
 */
export function seededExperience(state: PlaywrightTestOptions["storageState"]) {
  if (typeof state === "string") throw new Error("seededExperience reads an inline storage seed, not a file");
  return resolveExperience(state?.origins.flatMap(origin => origin.localStorage).find(item => item.name === EXPERIENCE_KEY)?.value).id;
}

/**
 * How the seeded style writes business dates, for `fmtDate`'s `style`: the test process has no page, so its dates
 * default to the locale form. Console writes ISO days, as the app's experience DOM sets `i18n.dateStyle`.
 */
export const seededDateStyle = (state: PlaywrightTestOptions["storageState"]): DateStyle => seededExperience(state) === "console" ? "iso" : "locale";

/**
 * Proof that a Classic leg reached Classic, for a leg whose other assertions hold in Console too: without it the leg
 * would pass with the kill switch gone.
 */
export const expectClassic = (page: Page) => expect(page.locator("html")).toHaveAttribute("data-experience", "baseline");

const classicLegs = new WeakMap<Page, () => void>();

/**
 * The same proof for every leg of a project seeded Classic, whatever the spec asserts: the page reports, from each
 * document's start, the device value the test left and each style it puts on. The returned check fails the test
 * (softly, like guardRawIds) when the device was seeded Classic and nothing painted Classic. It reads the paint, not
 * the kill switch, so it stands when the switch is gone. A test that seeds another style itself is not checked.
 */
export async function guardClassicLeg(page: Page) {
  // A browser unit test borrows the mocked screen outside Playwright's runner, where no test is running.
  const info = (() => { try { return test.info(); } catch { return undefined; } })();
  if (!info || seededExperience(info.project.use.storageState) !== "baseline") return () => {};
  const known = classicLegs.get(page);
  if (known) return known;
  let seed: string | null | undefined;
  const painted = new Set<string>();
  await page.exposeBinding("__e2eExperience", (_source, kind: "seed" | "paint", value: string | null) => {
    if (kind === "seed") seed ??= value;
    else if (value) painted.add(value);
  });
  await page.addInitScript(key => {
    if (self.origin === "null") return;
    const report = (window as unknown as { __e2eExperience: (kind: string, value: string | null) => void }).__e2eExperience;
    report("seed", localStorage.getItem(key));
    // Chromium runs this before the parser creates <html>, so the observer watches the document.
    new MutationObserver(() => report("paint", document.documentElement.dataset.experience ?? null))
      .observe(document, { subtree: true, attributes: true, attributeFilter: ["data-experience"] });
  }, EXPERIENCE_KEY);
  const check = () => { if (seed === "baseline") expect.soft([...painted], "a leg seeded Classic paints Classic").toContain("baseline"); };
  classicLegs.set(page, check);
  return check;
}

/** Set in the tab once a Classic seed is seen; the product rewrites the stored value itself, so it never decides. */
const CLASSIC_SEED = "e2e.experience.classic-seed";

/**
 * Classic is reachable only through the organization's emergency kill switch, so a page whose test seeded Classic on
 * the device gets the tab cache the shell writes once it has read the switch (public/prefs.js paints Classic from it
 * before the first frame). `principal` is the signed-in session's (any non-empty value for a page with no session), so
 * the shell holds Classic until the workspace answers; the returned check tells a mocked GET /api/v1/me/workspace to
 * answer the switch on. The seed is the device value before any product code runs: at document start (a storage
 * seed) or once parsing ends (a spec's own init script, which may run after this one), and the tab keeps it.
 */
export async function classicKillSwitch(page: Page, principal: string) {
  await page.addInitScript(([key, seed, cache, value]) => {
    // A document with an opaque origin (a blank page before navigation) has no storage to read.
    if (self.origin === "null") return;
    const record = () => { if (localStorage.getItem(key) === "baseline") sessionStorage.setItem(seed, "1"); };
    record();
    // Parsing ends after every init script and public/prefs.js, before the module entry can sync.
    document.addEventListener("readystatechange", record, { once: true });
    if (sessionStorage.getItem(seed)) sessionStorage.setItem(cache, value);
    // The shell holds Classic only for the principal it signs in as, and a spec may sign in as someone else: each
    // session token a Classic-seeded tab receives names the cache's principal before the shell sees the response,
    // built as `session.principal` builds it in packages/api/src/session.ts. Any other response passes through as is.
    const fetchFirst = window.fetch;
    window.fetch = async (...args) => {
      const response = await fetchFirst(...args);
      if (!sessionStorage.getItem(seed) || !response.ok || !new URL(response.url, location.href).pathname.startsWith("/api/v1/auth/")) return response;
      const claims = await response.clone().json()
        .then((body: { access_token?: unknown } | null) => {
          if (typeof body?.access_token !== "string") return null;
          const part = body.access_token.split(".")[1]!.replace(/-/g, "+").replace(/_/g, "/");
          return JSON.parse(atob(part.padEnd(Math.ceil(part.length / 4) * 4, "="))) as { org?: unknown; sub?: unknown };
        })
        // Not a session token (no JSON body, no token, a token that does not decode): there is no principal to record.
        .catch(() => null);
      if (claims) sessionStorage.setItem(cache, JSON.stringify([claims.org, claims.sub]));
      return response;
    };
  }, [EXPERIENCE_KEY, CLASSIC_SEED, "console.experience.rollback", principal] as const);
  return () => page.evaluate(seed => sessionStorage.getItem(seed) !== null, CLASSIC_SEED).catch(() => false);
}
