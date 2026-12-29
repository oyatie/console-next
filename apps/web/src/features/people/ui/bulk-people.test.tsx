// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import type { components } from "@console/api/schema";
import { i18n, loadCatalog, t } from "@console/i18n";
import { bulkRefusal } from "../present";
import { BulkPeople } from "./bulk-people";

beforeAll(async () => { await loadCatalog("ko"); await loadCatalog("en"); });
afterAll(() => i18n.set("ko"));

const employee = { id: "e1", name: "Dasom Jeong", employee_number: "1001" } as components["schemas"]["Employee"];

// Somebody registered without a workplace cannot be transferred: the row leads to placing them, never with the server's own words.
test.each(["ko", "en"] as const)("a person the server refused reads why, in %s", (locale) => {
  i18n.set(locale);
  for (const code of ["employee_unassigned", "effective_date_before_placement", "effective_date_before_hire", "scheduled_conflict", "lifecycle_schedule_conflict", "lifecycle_scheduled_state", "workplace_not_open_on_date", "transfer_cross_entity"] as const) {
    const html = renderToStaticMarkup(
      <BulkPeople kind="TRANSFER" rows={[{ key: "e1", employee, merged: [], target: "" }]} units={[]} unitId="" position="" sub="" foot="" onDrop={() => {}}
        refused={new Map([["e1", { code, message: "the server's own words" }]])} />,
    );
    expect(html, code).toContain(t(`bulk.refusal.${code}`));
    expect(html, code).not.toContain("own words");
  }
});

// A placement that starts on the effective date is refused for the batch as a whole, naming nobody.
test.each(["ko", "en"] as const)("a refusal of the whole batch reads in the page's words, in %s", (locale) => {
  i18n.set(locale);
  expect(bulkRefusal("assignment_starts_on_move_date")).toBe(t("bulk.refusal.assignment_starts_on_move_date"));
  expect(bulkRefusal("assignment_after_move")).toBe(t("bulk.refusal.assignment_after_move"));
  expect(bulkRefusal("a_code_without_words")).toBeUndefined();
});
