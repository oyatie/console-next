// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { i18n, loadCatalog } from "@console/i18n";
import type { EmployeeRosterFieldValuesResponse } from "../api/roster-fields";
import type { Card } from "./use-card";
import { RosterFieldSection } from "./roster-field-section";

vi.mock("../../../lib/react/command", () => ({
  useCommand: () => ({ mutate: vi.fn(), isPending: false, error: null }),
}));

beforeAll(async () => {
  await loadCatalog("en");
  i18n.set("en");
});

function mockCard(data: EmployeeRosterFieldValuesResponse, editable = true): Card {
  return {
    e: { id: "00000000-0000-0000-0000-000000000001" },
    editable,
    rosterFields: { data },
  } as unknown as Card;
}

test("projects section-scoped active and populated retired custom field values", () => {
  const response: EmployeeRosterFieldValuesResponse = {
    employee_id: "00000000-0000-0000-0000-000000000001",
    can_edit: true,
    items: [
      {
        field_id: "f-1",
        label: "Shirt Size",
        value_type: "CHOICE",
        section: "PERSONAL",
        active: true,
        choices: [{ id: "c-1", label: "Large" }],
        value_text: null,
        value_choice_id: "c-1",
        value_choice_label: "Large",
      },
      {
        field_id: "f-2",
        label: "Legacy Locker",
        value_type: "TEXT",
        section: "PERSONAL",
        active: false,
        choices: [],
        value_text: "B-14",
        value_choice_id: null,
      },
      {
        field_id: "f-3",
        label: "Retired Empty",
        value_type: "TEXT",
        section: "PERSONAL",
        active: false,
        choices: [],
        value_text: null,
        value_choice_id: null,
      },
      {
        field_id: "f-4",
        label: "Cost Center",
        value_type: "TEXT",
        section: "JOB",
        active: true,
        choices: [],
        value_text: "CC-900",
        value_choice_id: null,
      },
    ],
  };

  const personalHtml = renderToStaticMarkup(<RosterFieldSection c={mockCard(response)} section="PERSONAL" />);
  expect(personalHtml).toContain("Shirt Size");
  expect(personalHtml).toContain("Large");
  expect(personalHtml).toContain("Legacy Locker");
  expect(personalHtml).toContain("B-14");
  expect(personalHtml).not.toContain("Retired Empty");
  expect(personalHtml).not.toContain("Cost Center");

  const jobHtml = renderToStaticMarkup(<RosterFieldSection c={mockCard(response)} section="JOB" />);
  expect(jobHtml).toContain("Cost Center");
  expect(jobHtml).toContain("CC-900");
  expect(jobHtml).not.toContain("Shirt Size");
});
