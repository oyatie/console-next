// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterEach, expect, test, vi } from "vitest";
import { fmtDate } from "@console/i18n/format";
import { experiences, resolveExperience } from "./table";
import { loadPack } from "./pack";

vi.mock("../shell/console/shell", () => ({ ConsoleShell: () => null }));
// A failed assertion must not leave the page stand-in for the tests after it.
afterEach(() => vi.unstubAllGlobals());

test("the experience entry is data, and every id resolves to console", () => {
  expect(JSON.parse(JSON.stringify(experiences))).toEqual(experiences);
  for (const id of [undefined, "", "missing", "constructor", "__proto__", "baseline", "warm-clear", "console"]) {
    expect(resolveExperience(id).id).toBe("console");
  }
  for (const experience of experiences) expect(resolveExperience(experience.id)).toBe(experience);
});

test("the pack loader always loads ConsoleShell regardless of boot attribute", async () => {
  const consoleMod = await import("../shell/console/shell");
  for (const id of [undefined, "console", "baseline", "warm-clear", "missing", "constructor"]) {
    vi.stubGlobal("document", { documentElement: { dataset: { experience: id } } });
    expect((await loadPack()).default).toBe(consoleMod.ConsoleShell);
  }
});

test("the table names only console as the single shipped experience", async () => {
  expect(experiences.map(experience => experience.id)).toEqual(["console"]);
  expect(Object.keys(await import("./table")).sort()).toEqual(["experiences", "resolveExperience"]);
});

test("business dates render as ISO days by default in Console", async () => {
  await import("./dom");
  for (const document of [
    { documentElement: { dataset: { experience: "console" } } },
    {},
  ] as const) {
    vi.stubGlobal("document", document);
    expect(fmtDate("2026-11-06"), JSON.stringify(document)).toBe("2026-11-06");
  }
});
