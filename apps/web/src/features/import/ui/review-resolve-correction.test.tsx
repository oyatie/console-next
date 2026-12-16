// SPDX-License-Identifier: LicenseRef-Proprietary
import { prerender } from "react-dom/static";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { ImportDryRun, ImportRow, ReviewItem } from "../domain/contract";
import { initialPicks } from "../domain/steps";
import { ReviewResolve } from "./review-resolve";

vi.mock("@tanstack/react-router", () => ({
  Link: ({ to, params, search, children }: { to: string; params?: { id: string }; search?: { act?: string }; children: unknown }) => (
    <span data-to={to} data-id={params?.id} data-act={search?.act}>{children as string}</span>
  ),
}));
beforeAll(() => loadCatalog("ko"));

const render = async (item: ReviewItem, row: ImportRow) => {
  const dry = { rows: [row] } as unknown as ImportDryRun;
  const { prelude } = await prerender(<ReviewResolve item={item} dry={dry} picks={initialPicks()} busy={false} onResolve={() => undefined} onSheets={() => undefined} />);
  return new Response(prelude).text();
};

test("after go-live a name or hire date that differs links the person's correction of that field", async () => {
  const row = { source_key: "k4", sheet: "Roster", row: 4, name: "Synthetic Person", outcome: "refused", refusal_code: "identity_mismatch", refusal_field: "hire_date", employee_id: "e-1" } as ImportRow;
  const item = { id: "k4#identity_mismatch:hire_date", reason: "identity_mismatch", blocking: true, sheet: "Roster", row: 4, field: "hire_date", rows: 1, candidates: [] } as unknown as ReviewItem;
  const html = await render(item, row);
  expect(html).toContain('data-to="/people/$id" data-id="e-1" data-act="fix:hire_date"');
  expect(html).toContain(t("importReview.correctPerson"));
  // A registration number is not corrected on the card; a refusal that names nobody on file has nothing to open.
  expect(await render({ ...item, field: "rrn" } as ReviewItem, { ...row, refusal_field: "rrn" })).not.toContain(t("importReview.correctPerson"));
  expect(await render({ ...item, reason: "identity_conflict" } as ReviewItem, { ...row, refusal_code: "identity_conflict" })).not.toContain(t("importReview.correctPerson"));
});

test("the footer names the correction record only for an update, and the held differences only when there are some", () => {
  const say = (update: number, held: number) => t("import.apply.consequence", { insert: 2, update, held });
  expect(say(1, 0).length - say(0, 0).length).toBeGreaterThan(5);
  expect(say(0, 3).length - say(0, 0).length).toBeGreaterThan(5);
  expect(say(0, 0)).not.toContain("{");
});

// A refused row carries no employee of its own: the person its number found, listed as its candidate, is the one corrected.
test("the correction opens the person the row's number found when the row itself names nobody", async () => {
  const row = { source_key: "k5", sheet: "Roster", row: 5, name: "Synthetic Person", outcome: "refused", refusal_code: "identity_mismatch", refusal_field: "hire_date",
    candidates: [{ employee_id: "e-2", employee_number: "E-2", status: "ACTIVE", basis: "employee_number" }] } as unknown as ImportRow;
  const item = { id: "k5#identity_mismatch:hire_date", reason: "identity_mismatch", blocking: true, sheet: "Roster", row: 5, field: "hire_date", rows: 1, candidates: [] } as unknown as ReviewItem;
  expect(await render(item, row)).toContain('data-to="/people/$id" data-id="e-2" data-act="fix:hire_date"');
});
