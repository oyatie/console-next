// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { loadCatalog, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import type { ImportRow } from "../domain/contract";
import { RowDetail } from "./row-detail";

beforeAll(() => loadCatalog("ko"));

test("the dry run lists the roster facts a new person comes in with, worded", () => {
  const r = {
    sheet: "Roster", row: 2, name: "Synthetic employee", outcome: "insert",
    new_person: { status: "ACTIVE" },
    facts: [
      { field: "nationality", to: "VN" }, { field: "residence_status", to: "E-9" }, { field: "first_hire_date", to: "2015-03-02" },
      { field: "work_arrangement", to: "ROTATION" }, { field: "qualifications", to: JSON.stringify(["Forklift operator", "Electrician"]) },
    ],
    facts_unread: ["leave_base_date"],
  } as unknown as ImportRow;
  const html = renderToStaticMarkup(<RowDetail r={r} />);
  const line = (field: string, after: string) => t("import.rows.change", { field: t(`import.target.${field}` as never), before: t("import.rows.blank"), after });
  expect(html).toContain(line("nationality", "VN"));
  expect(html).toContain(line("residence_status", "E-9"));
  expect(html).toContain(line("first_hire_date", fmtDate("2015-03-02")));
  expect(html).toContain(line("work_arrangement", t("attendancePatterns.kind.ROTATION")));
  expect(html).toContain(line("qualifications", "Forklift operator, Electrician"));
  expect(html).toContain(t("import.rows.factUnread", { field: t("import.target.leave_base_date") }));
});

test("a person on file's changed fact reads in words too", () => {
  const r = { sheet: "Roster", row: 3, name: "Synthetic employee", outcome: "update", facts: [{ field: "leave_settlement_basis", from: null, to: "FISCAL_YEAR" }] } as unknown as ImportRow;
  expect(renderToStaticMarkup(<RowDetail r={r} />)).toContain(t("import.rows.change", { field: t("import.target.leave_settlement_basis"), before: t("import.rows.blank"), after: t("rosterFacts.leaveBasis.FISCAL_YEAR") }));
});

test("the home address, personal email and note a row records are named, never shown", () => {
  const r = { sheet: "Roster", row: 4, name: "Synthetic employee", outcome: "update", staged_facts: ["personal_email", "register_note"] } as unknown as ImportRow;
  const html = renderToStaticMarkup(<RowDetail r={r} />);
  expect(html).toContain(t("import.rows.staged", { field: t("import.target.personal_email") }));
  expect(html).toContain(t("import.rows.staged", { field: t("import.target.register_note") }));
});

test("a changed note served live reads as an ordinary before/after row, once", () => {
  const r = {
    sheet: "Roster", row: 5, name: "Synthetic employee", outcome: "update",
    facts: [{ field: "register_note", from: "Prefers nights", to: "Prefers days" }], staged_facts: ["register_note"],
  } as unknown as ImportRow;
  const html = renderToStaticMarkup(<RowDetail r={r} />);
  expect(html).toContain(t("import.rows.change", { field: t("import.target.register_note"), before: "Prefers nights", after: "Prefers days" }));
  expect(html).not.toContain(t("import.rows.staged", { field: t("import.target.register_note") }));
});

test("the own line of whoever imports says once that somebody else does it, and names what it asked for", () => {
  const own = (field: string, from?: string | null, to?: string | null) => ({ field, from, to, route: "own_record" });
  const deferred = [own("position", "Assistant", "Manager"), own("leave_base_date", null, "2024-03-04"), own("rrn", null, null)];
  const html = renderToStaticMarkup(<RowDetail r={{ sheet: "Roster", row: 2, name: "Synthetic employee", outcome: "unchanged", deferred } as unknown as ImportRow} />);
  expect(html.split(t("importChanges.ownRecord"))).toHaveLength(2);
  expect(html).toContain(t("import.rows.change", { field: t("import.target.position"), before: "Assistant", after: "Manager" }));
  expect(html).toContain(t("import.rows.change", { field: t("import.target.leave_base_date"), before: t("import.rows.blank"), after: fmtDate("2024-03-04") }));
  expect(html).toContain(`>${t("import.target.rrn")}</li>`);
  const others = deferred.map((change) => ({ ...change, route: "makers_record" }));
  const read = renderToStaticMarkup(<RowDetail r={{ sheet: "Roster", row: 2, name: "Synthetic employee", outcome: "unchanged", deferred: others } as unknown as ImportRow} />);
  expect(read.split(t("importChanges.makersRecord"))).toHaveLength(2);
  expect(read).not.toContain(`>${t("importChanges.ownRecord")}`);
});

test("an email that differs is named with where to change it, and neither value", () => {
  const r = { sheet: "Roster", row: 2, name: "Synthetic employee", outcome: "unchanged", deferred: [{ field: "personal_email", from: null, to: null, route: "correction" }] } as unknown as ImportRow;
  const html = renderToStaticMarkup(<RowDetail r={r} />);
  expect(html).toContain(`>${t("import.target.personal_email")} · ${t("import.route.correction")}</li>`);
  expect(html).toContain(t("import.outcome.held"));
});
