// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import type { ReactNode } from "react";
import { loadCatalog, t } from "@console/i18n";
import { UnplacedRefused } from "./unplaced-refused";
import { placeRefusalText } from "../present";
import type { Held } from "./use-place-people";

vi.mock("@tanstack/react-router", () => ({ Link: ({ children }: { children: ReactNode }) => <span>{children}</span> }));
beforeAll(() => loadCatalog("ko"));

test.each([true, false])("before-hire remedy matches the available date control (setup: %s)", (setup) => {
  const held = { refused: [{ person: { id: "person", name: "입사예정자" }, code: "effective_date_before_hire" }], rest: [], fromHire: setup } as unknown as Held;
  const html = renderToStaticMarkup(<UnplacedRefused held={held} place="본사" pending={false} onRest={() => {}} onCancel={() => {}} />);
  expect(html).toContain(t(setup ? "unplaced.why.setup.effective_date_before_hire" : "unplaced.why.effective_date_before_hire"));
  expect(html.includes("입사일 이후 날짜로 배치")).toBe(!setup);
});

// What the preview or the commit of a transfer to a department answers for one person.
const refusals = [
  "not_found", "invalid_transition", "lifecycle_noop", "lifecycle_signoff_required", "lifecycle_scheduled_state", "lifecycle_schedule_conflict", "scheduled_conflict", "stale_record",
  "effective_date_before_hire", "org_unit_at_other_workplace", "workplace_not_open", "workplace_not_open_on_date", "workplace_of_other_entity", "transfer_cross_entity",
  "employee_unassigned", "assignment_after_move", "assignment_starts_on_move_date", "own_record_forbidden",
];
test.each(refusals)("%s is told in words of its own", (code) => {
  for (const setup of [true, false]) expect([t("unplaced.why.other"), t("bulkGrid.rowRefused")]).not.toContain(placeRefusalText(code, setup));
});

test("a refusal without words of its own is not told as a cell to fix, which this page does not have", () => {
  const held = { refused: [{ person: { id: "person", name: "Kim" }, code: "brand_new" }], rest: [], setup: false } as unknown as Held;
  const html = renderToStaticMarkup(<UnplacedRefused held={held} place="HQ" pending={false} onRest={() => {}} onCancel={() => {}} />);
  expect(html).toContain(t("unplaced.why.other"));
  expect(html).not.toContain(t("bulkGrid.rowRefused"));
});

test("operating copy follows the chosen transfer date", () => {
  expect(t("unplaced.phaseOp")).toContain("선택한 날짜");
  expect(t("unplaced.phaseOp")).not.toContain("오늘");
});
