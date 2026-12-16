// SPDX-License-Identifier: LicenseRef-Proprietary
// The import form's words are read by the server from employee-import-form.json; the screens read the catalogs.
// Both must name a field and a value the same way, in both languages.
import { expect, test } from "vitest";
import form from "./employee-import-form.json" with { type: "json" };
import { enAttendancePatterns } from "./en/attendance-patterns";
import { enEnum } from "./en/enum";
import { enImport } from "./en/import";
import { enRosterFacts } from "./en/roster-facts";
import { koAttendancePatterns } from "./ko/attendance-patterns";
import { koEnum } from "./ko/enum";
import { koImport } from "./ko/import";
import { koRosterFacts } from "./ko/roster-facts";

const catalogs = {
  en: { ...enImport, ...enEnum, ...enRosterFacts, ...enAttendancePatterns },
  ko: { ...koImport, ...koEnum, ...koRosterFacts, ...koAttendancePatterns },
} as const;
const say = (locale: "en" | "ko", key: string) => (catalogs[locale] as Record<string, string>)[key];

test.each(["en", "ko"] as const)("every column and value of the %s form reads as the screens name it", (locale) => {
  for (const column of form.columns) {
    expect([column.key, column.label[locale]]).toEqual([column.key, say(locale, `import.target.${column.key}`)]);
    const options = "options" in column ? column.options : undefined;
    for (const option of options?.values ?? []) {
      // A value the screens name outside the enum catalog gives its whole key prefix.
      const prefix = options!.enum.includes(".") ? options!.enum : `enum.${options!.enum}`;
      expect([option.code, option.label[locale]]).toEqual([option.code, say(locale, `${prefix}.${option.code}`)]);
    }
  }
  expect(say(locale, "import.form.file")).toBe(form.filename[locale]);
});
