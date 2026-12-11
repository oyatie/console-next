// SPDX-License-Identifier: LicenseRef-Proprietary
import type { PlaywrightTestOptions } from "@playwright/test";
import type { DateStyle } from "@console/i18n";
import { experiences, resolveExperience } from "../apps/web/src/experience/table";
import { EXPERIENCE_KEY } from "../apps/web/src/lib/prefs";
import { PORTS } from "./slot";

/**
 * The mock suite's storage seed, for `test.use({ storageState })`: `id` stored on the device, which public/prefs.js
 * paints before the first frame. No id stores nothing, so the shipped Console experience runs.
 */
export function experienceState(id?: string) {
  if (!id) return { cookies: [], origins: [] };
  if (!experiences.some(experience => experience.id === id)) throw new Error(`unknown experience "${id}": expected ${experiences.map(experience => experience.id).join(", ")}`);
  return { cookies: [], origins: [{ origin: `http://localhost:${PORTS.web}`, localStorage: [{ name: EXPERIENCE_KEY, value: id }] }] };
}

/**
 * The experience a test's page paints, read from the `storageState` fixture the test was given: resolves to `"console"`.
 */
export function seededExperience(state: PlaywrightTestOptions["storageState"]) {
  if (typeof state === "string") throw new Error("seededExperience reads an inline storage seed, not a file");
  return resolveExperience(state?.origins.flatMap(origin => origin.localStorage).find(item => item.name === EXPERIENCE_KEY)?.value).id;
}

/**
 * How the shipped Console experience writes business dates, for `fmtDate`'s `style`: ISO days, matching `i18n.dateStyle`.
 */
export const seededDateStyle = (state: PlaywrightTestOptions["storageState"]): DateStyle => {
  seededExperience(state);
  return "iso";
};
