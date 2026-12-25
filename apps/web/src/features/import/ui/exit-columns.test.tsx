// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { loadCatalog, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import type { ImportSheet } from "../domain/contract";
import { answerExits, exitQuestions } from "../domain/exit-columns";
import type { Mapping } from "../domain/mapping";
import { ExitColumns } from "./exit-columns";

beforeAll(() => loadCatalog("ko"));

const sheet = (name: string, label: string, asked: { name: string | null; date: string | null; day_before: string | null; alone: number }): ImportSheet => ({
  name, status: "needs_mapping", rows: 1, exit_columns: [{ column: "C", label, day: null, asked }],
});
const nobody = { name: null, date: null, day_before: null, alone: 0 };
const one = { name: "Synthetic One", date: "2026-03-01", day_before: "2026-02-28", alone: 3 };
const draw = (sheets: ImportSheet[], mapping: Mapping = {}) => renderToStaticMarkup(<ExitColumns sheets={sheets} mapping={mapping} busy={false} onAnswer={() => undefined} />);
const chosen = (html: string) => [...html.matchAll(/<input[^>]*type="radio"[^>]*>/g)].filter(([input]) => input.includes("checked")).length;

test("a heading is asked about once, with every sheet it stands in, a person of each and nothing chosen", () => {
  const file = [sheet("Jan", "Left on", nobody), sheet("Feb", "Left on", one)];
  const html = draw(file);
  expect(html.match(/role="radiogroup"/g)).toHaveLength(1);
  expect(html).toContain(t("importSheet.exit.question", { label: "Left on", sheets: "Jan, Feb" }));
  const worked = (day: string, date: string) => t("importSheet.exit.example", { day, name: "Synthetic One", date: fmtDate(date) });
  expect(html).toContain(worked(t("importSheet.exit.last_day"), "2026-03-01"));
  expect(html).toContain(worked(t("importSheet.exit.day_after"), "2026-02-28"));
  expect(chosen(html)).toBe(0);
  expect(html).toContain(`>${t("importSheet.exit.column", { sheet: "Jan", column: "C" })}<`);
  expect(html).toContain(`${t("importSheet.exit.column", { sheet: "Feb", column: "C" })} · Synthetic One · ${fmtDate("2026-03-01")}`);
  expect(html).toContain(t("importSheet.exit.alone", { count: 3 }));
  const { columns } = exitQuestions(file)[0]!;
  const same = answerExits({}, columns, "not_exit");
  expect(chosen(draw(file, same))).toBe(1);
  expect(draw(file, same)).toContain(t("importSheet.exit.each"));
  // One sheet's own answer is not the question's, and the list says so.
  const own = draw(file, answerExits(same, [columns[1]!], "last_day"));
  expect(chosen(own)).toBe(0);
  expect(own).toContain(t("importSheet.exit.differ"));
});

test("a column without a heading is named by its letter, and one sheet alone has no list to open", () => {
  const html = draw([sheet("Jan", "", nobody)]);
  expect(html).toContain(t("importSheet.exit.question", { label: `C (${t("importSheet.col.noHeader")})`, sheets: "Jan" }));
  expect(html).not.toContain("<details");
  expect(html).not.toContain(t("importSheet.exit.alone", { count: 0 }));
  expect(html).toContain(t("importSheet.exit.not_exit"));
});
