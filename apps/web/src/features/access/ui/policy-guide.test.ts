// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, expect, test } from "vitest";
import catalog from "@console/i18n/tenant-reference";
import { i18n, loadCatalog, t } from "@console/i18n";

afterAll(() => i18n.set("ko"));

const topic = (key: string, locale: "ko" | "en") =>
  catalog.guides.find(([name]) => name === key)![locale === "ko" ? 2 : 3] as string[];

test.each(["ko", "en"] as const)("the %s review guide names the effect and both sides of the comparison as the screen does", async locale => {
  await loadCatalog(locale);
  i18n.set(locale);
  const author = topic("policy-author", locale).join(" ");
  expect(author).toContain(t("accessCheck.effect.allow"));
  expect(author).not.toContain("permit");
  for (const label of [t("accessPolicies.sim.current"), t("accessPolicies.sim.proposed")]) {
    expect(topic("policy-review", locale)[4]).toContain(label);
  }
});

test("the comparison says a draft is added, and a refused reviewer learns both reasons", async () => {
  await loadCatalog("en");
  i18n.set("en");
  expect(t("accessPolicies.sim.proposed")).toMatch(/earlier versions still apply/);
  expect(topic("policy-review", "en")[4]).toMatch(/never replaces an earlier version/);
  expect(t("accessPolicies.draft.selfReviewBlocked")).toMatch(/linked to personnel records/);
  expect(topic("policy-review", "en")[1]).toMatch(/another account/);
  expect(topic("policy-author", "en").at(-1)).toMatch(/linked to personnel records/);
});
