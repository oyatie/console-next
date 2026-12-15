// SPDX-License-Identifier: LicenseRef-Proprietary
// The import form's words are read by the server from employee-import-form.json; the screens read the catalogs.
// Both must name a field and a value the same way, in both languages.
import { expect, test } from "vitest";
import form from "./employee-import-form.json" with { type: "json" };
import { enEnum } from "./en/enum";
import { enImport } from "./en/import";
import { koEnum } from "./ko/enum";
import { koImport } from "./ko/import";

const catalogs = { en: { ...enImport, ...enEnum }, ko: { ...koImport, ...koEnum } } as const;
const say = (locale: "en" | "ko", key: string) => (catalogs[locale] as Record<string, string>)[key];

test.each(["en", "ko"] as const)("every column and value of the %s form reads as the screens name it", (locale) => {
  for (const column of form.columns) {
    expect([column.key, column.label[locale]]).toEqual([column.key, say(locale, `import.target.${column.key}`)]);
    const options = "options" in column ? column.options : undefined;
    for (const option of options?.values ?? []) {
      expect([option.code, option.label[locale]]).toEqual([option.code, say(locale, `enum.${options!.enum}.${option.code}`)]);
    }
  }
  expect(say(locale, "import.form.file")).toBe(form.filename[locale]);
});

test("the name, the registration number and the hire date are required", () => {
  expect(form.columns.filter((c) => "required" in c && c.required).map((c) => c.key)).toEqual(["name", "rrn", "hire_date"]);
});
