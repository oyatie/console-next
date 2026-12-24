// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup as markup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import type { components } from "@console/api/schema";
import { loadCatalog, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { ApiError } from "../../../reference/authz/api";
import { ChangePreflight } from "./change-preflight";
import { ChangeScheduled } from "./change-scheduled";
import { DraftEditor } from "./draft-editor";
import type { Note } from "./use-note";

type Detail = components["schemas"]["OrgChangeDetail"];
type Report = components["schemas"]["OrgChangePreflightReport"];
type Command = { onSuccess: (out: unknown) => void };
const seen = vi.hoisted(() => ({ command: undefined as unknown, error: undefined as unknown }));
vi.mock("../../../lib/react/command", async (original) => ({
  ...(await original<typeof import("../../../lib/react/command")>()),
  useCommand: (command: unknown) => { seen.command = command; return { mutate: vi.fn(), isPending: false, error: seen.error }; },
}));
vi.mock("@tanstack/react-router", async (original) => ({
  ...(await original<typeof import("@tanstack/react-router")>()),
  Link: (p: { params?: { id: string }; children?: React.ReactNode }) => <span data-to={p.params?.id}>{p.children}</span>,
}));
vi.mock("../../../ui/composer/composer", () => ({ Composer: (p: { notice?: React.ReactNode; children?: React.ReactNode }) => <>{p.notice}{p.children}</> }));
beforeAll(() => loadCatalog("en"));

const renderToStaticMarkup = (node: React.ReactNode) => markup(node).replaceAll("&#x27;", "'");
const event = (action: string, more: object = {}) => ({ at: "2026-12-11T00:00:00Z", actor: "u", actorName: "Kim", action, ...more });
const d = { id: "c1", code: "OC-1", kind: "REORG", status: "APPROVED", effectiveDate: "2099-01-01", reason: "Merge", target: { kind: "ORG_UNIT", ref: "team", label: "Team" }, updatedAt: "2026-12-11T00:00:00Z",
  approvalSteps: [], settlementItems: [], proposal: [], events: [] } as unknown as Detail;
const report = (more: object): Report => ({ computedAt: "2026-12-11T00:00:00Z", stale: false, blockers: [], warnings: [], headcount: 0, dependentsTotal: 0, ...more });

test("a scheduled change that was refused says why in words, until it is moved to another date", () => {
  const refused = event("effectuate.refused", { reason: "raw", reasonCode: "ASSIGNMENT_STARTS_ON_MOVE_DATE" });
  const shown = (events: object[]) => renderToStaticMarkup(
    <ChangeScheduled d={{ ...d, events } as Detail} s={{ kind: "scheduled", days: 0, canTouch: true }} title="Merge" refetch={async () => ({})} onNote={() => {}} effectuate={null} />);
  const why = t("orgChange.scheduled.refused", { reason: t("orgChange.preflight.code.assignment_starts_on_move_date") });
  expect(shown([refused])).toContain(why);
  expect(shown([event("effectuate.refused", { reason: "raw" })])).toContain(t("orgChange.scheduled.refused", { reason: "raw" }));
  expect(shown([refused, event("reschedule", { reason: "effectiveDate=2099-01-01" })])).not.toContain(why);
});

test("a date the change could not apply on is refused with what stops it, and a new one says what to check", () => {
  let note: Note | undefined;
  const edit = () => renderToStaticMarkup(<DraftEditor d={d} scheduled refetch={async () => ({})} onSaved={() => {}} onNote={(n) => { note = n; }} onClose={() => {}} />);
  seen.error = new ApiError(409, "preflight_blocked", "raw", ["assignment_starts_on_move_date"]);
  expect(edit()).toContain(t("orgChange.scheduled.blocked", { what: t("orgChange.preflight.code.assignment_starts_on_move_date") }));
  seen.error = new ApiError(409, "preflight_blocked", "raw", ["SOMETHING_NEW"]);
  expect(edit()).toContain(t("orgChange.scheduled.blocked", { what: t("orgChange.scheduled.blocked.other") }));
  seen.error = undefined;
  edit();
  const { onSuccess } = seen.command as Command;
  onSuccess({ ...d, preflight: report({ blockers: [{ code: "ORG_UNIT_UNAVAILABLE", label: "raw", dependentKind: "org_unit", count: 1 }], warnings: [{ code: "FREEZE_WINDOW_REVIEW", label: "Payroll is closed" }] }) });
  expect(note?.message).toBe(`${t("orgChange.receipt.rescheduled", { code: d.code, date: fmtDate(d.effectiveDate) })} · ${t("orgChange.preflight.code.ORG_UNIT_UNAVAILABLE")} · Payroll is closed`);
});

test("the check names each other open change to the same department that this reader may open", () => {
  const html = renderToStaticMarkup(<ChangePreflight d={{ ...d, status: "DRAFT" }} submits checking={false} onRerun={() => {}} report={report({
    warnings: [{ code: "OTHER_OPEN_CHANGE", label: "raw", count: 3, changes: [
      { id: "c2", code: "OC-2", draftedByName: "Lee", effectiveDate: "2099-02-01" },
      { id: "c3", code: "OC-3", effectiveDate: "2099-03-01" },
    ] }],
  })} />);
  expect(html).toContain(t("orgChange.preflight.code.OTHER_OPEN_CHANGE", { count: 3 }));
  expect(html).toContain(`<span data-to="c2">${t("orgChange.preflight.other", { code: "OC-2", date: fmtDate("2099-02-01") })} · Lee</span>`);
  expect(html).toContain(`<span data-to="c3">${t("orgChange.preflight.other", { code: "OC-3", date: fmtDate("2099-03-01") })}</span>`);
});
