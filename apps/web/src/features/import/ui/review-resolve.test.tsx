// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { prerender } from "react-dom/static";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { ImportDryRun, ReviewItem } from "../domain/contract";
import { initialPicks } from "../domain/steps";
import { ReviewResolve } from "./review-resolve";

vi.mock("@tanstack/react-router", () => ({ Link: ({ to, children }: { to: string; children: unknown }) => <span data-to={to}>{children as string}</span> }));
vi.mock("./resolve-controls", () => ({ ValuePick: ({ kind, text }: { kind: string; text: string }) => <div data-pick={kind} data-key={text} /> }));
beforeAll(() => loadCatalog("ko"));

test("an entity label that names no entity offers the entity to pick in this run beside setting it up", async () => {
  const item: ReviewItem = {
    id: "sheet:Roster#file_company_unknown", reason: "file_company_unknown", blocking: true, sheet: "Roster", cell: "D1",
    field: "company", value: "Synthetic Label", rows: 3, candidates: [], resolution: { decision: "company_map", key: "synthetic-key", choices: [] },
  };
  const { prelude } = await prerender(<ReviewResolve item={item} dry={{ rows: [] } as unknown as ImportDryRun} picks={initialPicks()} busy={false} onResolve={() => undefined} onSheets={() => undefined} />);
  const html = await new Response(prelude).text();
  expect(html).toContain('data-pick="company" data-key="synthetic-key"');
  expect(html).toContain('data-to="/org/entities/new"');
  expect(html).toContain(t("importReview.checkAgain"));
});

test("a row's company label that names no entity offers setting it up beside the picker, without holding the file", async () => {
  const item: ReviewItem = {
    id: "r4#company_unconfirmed", reason: "company_unconfirmed", blocking: false, sheet: "Roster", row: 4, cell: "D1",
    field: "company", value: "Synthetic Label", rows: 1, candidates: [], resolution: { decision: "company_map", key: "synthetic-key", choices: [] },
  };
  const { prelude } = await prerender(<ReviewResolve item={item} dry={{ rows: [] } as unknown as ImportDryRun} picks={initialPicks()} busy={false} onResolve={() => undefined} onSheets={() => undefined} />);
  const html = await new Response(prelude).text();
  expect(html).toContain('data-pick="company" data-key="synthetic-key"');
  expect(html).toContain('data-to="/org/entities/new"');
  expect(html).toContain(t("importReview.setup.company"));
  expect(html).toContain(t("importReview.checkAgain"));
  expect(html).toContain(t("importReview.notBlocking"));
});

test("an early hire explains the opening-date placement and preserved hire date", () => {
  const item: ReviewItem = {
    id: "early#workplace_not_open_on_date", reason: "workplace_not_open_on_date", blocking: false,
    sheet: "명부", row: 2, cell: "C2", field: "hire_date", value: "2020-01-01", rows: 1,
  };
  const dry = { rows: [{ source_key: "early", sheet: "명부", row: 2, name: "김승계", outcome: "insert", new_person: { hire_date: "2016-03-02" } }] } as ImportDryRun;
  const html = renderToStaticMarkup(<ReviewResolve item={item} dry={dry} picks={initialPicks()} busy={false} onResolve={() => undefined} onSheets={() => undefined} />);
  expect(html).toContain("김승계");
  expect(html).toContain("명부 시트 C2");
  expect(html).toContain("확인만");
  expect(html).toContain(t("importReview.info.workplace_not_open_on_date", { date: "2020-01-01" }));
  expect(html).not.toContain("<button");
});

test("an undated person's opening review names the opening day and no hire date", () => {
  const item: ReviewItem = {
    id: "late#workplace_not_open_on_date", reason: "workplace_not_open_on_date", blocking: false,
    sheet: "Roster", row: 2, field: "hire_date", value: "2027-01-20", rows: 1,
  };
  const dry = { rows: [{ source_key: "late", sheet: "Roster", row: 2, name: "Uma Undated", outcome: "insert", new_person: { hire_date: null } }] } as ImportDryRun;
  const html = renderToStaticMarkup(<ReviewResolve item={item} dry={dry} picks={initialPicks()} busy={false} onResolve={() => undefined} onSheets={() => undefined} />);
  expect(html).toContain(t("importReview.reason.workplace_not_open_on_date_undated"));
  expect(html).toContain(t("importReview.info.workplace_not_open_on_date_undated", { date: "2027-01-20" }));
  expect(html).not.toContain(t("import.target.hire_date"));
});

test("a phone the import does not store says the record's phone stays, not that the file applies", () => {
  const item: ReviewItem = { id: "kept#phone_unstored", reason: "phone_unstored", blocking: false, sheet: "Roster", row: 2, field: "phone", rows: 1 };
  const dry = { rows: [{ source_key: "kept", sheet: "Roster", row: 2, name: "Uma Kept", outcome: "update" }] } as ImportDryRun;
  const html = renderToStaticMarkup(<ReviewResolve item={item} dry={dry} picks={initialPicks()} busy={false} onResolve={() => undefined} onSheets={() => undefined} />);
  expect(html).toContain(t("importReview.info.phone_unstored"));
  expect(html).not.toContain(t("importReview.info.other"));
});

test.each(["fact_invalid", "phone_invalid", "number_invalid"])("%s says the value is left out, never that it applies as written", (reason) => {
  const item: ReviewItem = { id: `r2#${reason}`, reason, blocking: false, sheet: "Roster", row: 2, field: "nationality", rows: 1 };
  const dry = { rows: [{ source_key: "r2", sheet: "Roster", row: 2, name: "Uma Left", outcome: "insert" }] } as ImportDryRun;
  const html = renderToStaticMarkup(<ReviewResolve item={item} dry={dry} picks={initialPicks()} busy={false} onResolve={() => undefined} onSheets={() => undefined} />);
  expect(html).toContain(t(`importReview.reason.${reason}` as "importReview.reason.fact_invalid"));
  expect(html).not.toContain(t("importReview.info.other"));
  expect(html).not.toContain(t("importReview.toSheets"));
});

test("rows the form did not write say how many and from which row, one press from the step that reads them", () => {
  const item: ReviewItem = { id: "guide", reason: "form_rows_unread", blocking: false, sheet: "Guide", row: 41, rows: 12 };
  const html = renderToStaticMarkup(<ReviewResolve item={item} dry={{ rows: [] } as unknown as ImportDryRun} picks={initialPicks()} busy={false} onResolve={() => undefined} onSheets={() => undefined} />);
  expect(html).toContain(t("importReview.info.form_rows_unread", { row: 41, count: 12 }));
  expect(html).not.toContain(t("importReview.rows", { count: 12 }));
  expect(html).toContain(t("importReview.toSheets"));
});

test("a held difference leads to the person's record", () => {
  const item: ReviewItem = { id: "h#deferred_change", reason: "deferred_change", blocking: false, sheet: "Roster", row: 2, field: "workplace", rows: 1 };
  const row = { source_key: "h", sheet: "Roster", row: 2, name: "Uma Held", employee_id: "e-1", outcome: "unchanged", deferred: [{ field: "workplace", from: "A", to: "B", route: "lifecycle_transfer" }] };
  const html = renderToStaticMarkup(<ReviewResolve item={item} dry={{ rows: [row] } as unknown as ImportDryRun} picks={initialPicks()} busy={false} onResolve={() => undefined} onSheets={() => undefined} />);
  expect(html).toContain('data-to="/people/$id">Uma Held');
});

const info = (reason: string) => {
  const item: ReviewItem = { id: `sheet:Roster#${reason}@B4`, reason, blocking: false, sheet: "Roster", row: 4, cell: "B4", rows: 1 };
  const html = renderToStaticMarkup(<ReviewResolve item={item} dry={{ rows: [] } as unknown as ImportDryRun} picks={initialPicks()} busy={false} onResolve={() => undefined} onSheets={() => undefined} />);
  expect(html).toContain(t(`importReview.reason.${reason as "name_missing"}`));
  expect(html).not.toContain(t("importReview.info.other"));
  return html;
};
// An import never writes a phone or a leave balance for a person on file: once applied, only the card takes the first, and nothing the second.
test.each([
  ["name_missing", "not_imported"], ["fact_invalid", "value_left_out_card"], ["phone_invalid", "value_left_out_card"],
  ["number_invalid", "value_left_out"], ["summary_row_skipped", "left_out"], ["work_period_missing", "left_out"],
] as const)("%s says it is not imported and what is left to do, never that it is applied as written", (reason, says) => {
  expect(info(reason)).toContain(`<p>${t(`importReview.info.${says}`)}</p>`);
});
