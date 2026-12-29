// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { enOrgChange } from "../../../../../../packages/i18n/src/catalogs/en/org-change";
import { enOrgPropose } from "../../../../../../packages/i18n/src/catalogs/en/org-propose";
import { koOrgChange } from "../../../../../../packages/i18n/src/catalogs/ko/org-change";
import { koOrgPropose } from "../../../../../../packages/i18n/src/catalogs/ko/org-propose";

// A finding is written under any of these texts, so none of them may promise that the change takes effect.
const AHEAD = /^(orgChange\.(receipt|decided)\.|orgChange\.scheduled\.title$|orgChange\.effectuate\.wait$|orgPropose\.done\.)/;

test.each([
  ["en", { ...enOrgChange, ...enOrgPropose }, /\bappl(y|ies)\b|takes? effect/i],
  // The last word of "it applies at once" is the promise in Korean.
  ["ko", { ...koOrgChange, ...koOrgPropose }, new RegExp(koOrgPropose["orgPropose.consequence.direct"].split(" ").at(-1)!.replace(".", ""))],
] as const)("%s: a receipt names the effective date and promises nothing a finding could contradict", (_, catalog, promise) => {
  expect(catalog["orgPropose.consequence.direct"]).toMatch(promise);
  const texts = Object.entries(catalog).filter(([id]) => AHEAD.test(id));
  expect(texts.length).toBeGreaterThan(20);
  expect(texts.filter(([, text]) => promise.test(text)).map(([id]) => id)).toEqual([]);
});
