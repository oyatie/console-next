// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { loadCatalog, t } from "@console/i18n";
import type { ImportSheet } from "../domain/contract";
import { fmtDate, fmtDateInput } from "@console/i18n/format";
import { todayKst } from "../../../lib/pure/today";
import { SheetEditor } from "./sheet-editor";

beforeAll(() => loadCatalog("ko"));

const sheet: ImportSheet = {
  name: "Synthetic", status: "needs_mapping", needs_confirmation: true, rows: 3, header_row: 1,
  columns: [
    { column: "A", label: "Synthetic name", target: "name", source: "catalog", filled: 3 },
    { column: "B", label: "Synthetic id", target: "rrn", source: "values", filled: 3 },
    { column: "C", label: "Synthetic locker", target: null, source: "catalog", filled: 2 },
    { column: "D", label: "Synthetic spare", target: null, source: "catalog", filled: 0 },
  ],
};
const row = (html: string, letter: string) => html.split("<tr").find((r) => r.includes(`<span class="code">${letter}</span>`)) ?? "";

test("each column says what the import does with it, and a column left out says how many values it drops", () => {
  const html = renderToStaticMarkup(<SheetEditor sheet={sheet} targets={["name", "rrn"]} busy={false} onSave={() => undefined} />);
  expect(html).toContain(`>${t("importSheet.col.how")}</th>`);
  expect(row(html, "A")).toContain(t("import.class.canonical"));
  expect(row(html, "B")).toContain(t("import.class.restrictedKept"));
  expect(row(html, "C")).toContain(t("importSheet.map.dropped", { how: t("import.class.restricted"), count: 2 }));
  expect(row(html, "D")).toContain(t("importSheet.map.dropped", { how: t("import.class.restricted"), count: 0 }));
  // Only a column whose values are dropped asks for attention; an empty one is plain.
  expect(row(html, "C")).toContain("chip--warn");
  expect(row(html, "D")).toContain("chip--neutral");
  expect(t("importSheet.map.dropped", { how: t("import.class.restricted"), count: 2 })).not.toBe(t("importSheet.map.dropped", { how: t("import.class.restricted"), count: 0 }));
  expect(html).toContain(t("importSheet.map.tally", { total: 4, mapped: 2, dropped: 2 }));
});

test("a run read before columns carried a count says only that the column is not stored", () => {
  const old = { ...sheet, columns: sheet.columns!.map((c) => ({ ...c, filled: undefined })) };
  const html = renderToStaticMarkup(<SheetEditor sheet={old} targets={["name", "rrn"]} busy={false} onSave={() => undefined} />);
  expect(row(html, "C")).toContain(`>${t("import.class.restricted")}</span>`);
});

test("each column shows its first values as served (masks included) and why it was mapped", () => {
  const served: ImportSheet = {
    ...sheet, sample_rows: [2, 3, 4],
    columns: [
      { ...sheet.columns![0]!, samples: ["Synthetic one", "Synthetic two", null] },
      { ...sheet.columns![1]!, samples: ["••••••-•••••••", "••••••-•••••••", "••••••-•••••••"] },
      { ...sheet.columns![2]!, source: "remembered", samples: ["••••", null, "••••"] },
      { ...sheet.columns![3]!, samples: [null, null, null] },
    ],
  };
  const html = renderToStaticMarkup(<SheetEditor sheet={served} targets={["name", "rrn"]} busy={false} onSave={() => undefined} />);
  expect(html).toContain(`>${t("importSheet.col.samples", { count: 3, first: 2, last: 4 })}</th>`);
  expect(html).toContain(`>${t("importSheet.col.source")}</th>`);
  const empty = t("importSheet.sample.empty");
  expect(row(html, "A")).toContain(`Synthetic one · Synthetic two · ${empty}`);
  expect(row(html, "B")).toContain("••••••-•••••••");
  expect(row(html, "A")).toContain(t("importSheet.source.catalog"));
  expect(row(html, "B")).toContain(t("importSheet.source.values"));
  expect(row(html, "C")).toContain(t("importSheet.source.remembered"));
  expect(html).toContain('colSpan="6"');
});

test("a cleared two-digit-year day keeps Save off and says why", () => {
  const dated = { ...sheet, columns: [...(sheet.columns ?? []), { column: "E", label: "Synthetic hired", target: "hire_date", source: "catalog", filled: 3 }] } as ImportSheet;
  const html = renderToStaticMarkup(<SheetEditor sheet={dated} held={{ two_digit_year_base: "" }} targets={["name", "rrn", "hire_date"]} busy={false} onSave={() => undefined} />);
  expect(html).toContain(t("importSheet.map.problem.yearBase"));
  expect(html).toMatch(/<button[^>]*aria-disabled="true"/);
});

test("the two-digit-year day shows today until changed, and Save needs no touch", () => {
  const dated = { ...sheet, columns: [...(sheet.columns ?? []), { column: "E", label: "Synthetic hired", target: "hire_date", source: "catalog", filled: 3 }] } as ImportSheet;
  const html = renderToStaticMarkup(<SheetEditor sheet={dated} targets={["name", "rrn", "hire_date"]} busy={false} onSave={() => undefined} />);
  expect(html).toContain(t("importSheet.map.twoDigitYearBase"));
  expect(html).toContain(`value="${fmtDateInput(todayKst())}"`);
  expect(html).not.toContain(t("importSheet.map.problem.yearBase"));
});

test("an exit column that does not say its day is asked about by one person's date, nothing chosen yet", () => {
  const asked: ImportSheet = {
    ...sheet, columns: [...sheet.columns!, { column: "E", label: "Synthetic left", target: "exit_date", source: "operator", filled: 1 }],
    exit_day: { label: "Synthetic left", column: "E", name: "Synthetic One", date: "2026-03-01", day_before: "2026-02-28", answer: null },
  };
  const html = renderToStaticMarkup(<SheetEditor sheet={asked} targets={["name", "rrn", "exit_date"]} busy={false} onSave={() => undefined} />);
  expect(html).toContain(t("importSheet.map.exitDay", { name: "Synthetic", label: "Synthetic left" }));
  expect(html).toContain(t("importSheet.map.exitDay.last_day", { name: "Synthetic One", date: fmtDate("2026-03-01") }));
  expect(html).toContain(t("importSheet.map.exitDay.day_after", { name: "Synthetic One", date: fmtDate("2026-02-28") }));
  expect(html).toContain(t("importSheet.map.problem.exitDay"));
  const known = { ...asked, exit_day: { ...asked.exit_day!, answer: "day_after" as const } };
  expect(renderToStaticMarkup(<SheetEditor sheet={known} targets={["name", "rrn", "exit_date"]} busy={false} onSave={() => undefined} />)).not.toContain(t("importSheet.map.problem.exitDay"));
});
