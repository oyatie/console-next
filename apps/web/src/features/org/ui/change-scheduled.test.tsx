// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup as markup } from "react-dom/server";
import { afterEach, beforeAll, expect, test, vi } from "vitest";
import type { components } from "@console/api/schema";
import { loadCatalog, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { LANDED } from "../../../lib/react/landed";
import { ApiError } from "../../../reference/authz/api";
import type { Names } from "../present";
import { ChangeApply } from "./change-apply";
import { ChangePreflight } from "./change-preflight";
import { ChangeRefused } from "./change-refused";
import { ChangeScheduled } from "./change-scheduled";
import { DraftEditor } from "./draft-editor";
import type { Note } from "./use-note";

type Detail = components["schemas"]["OrgChangeDetail"];
type Report = components["schemas"]["OrgChangePreflightReport"];
type Command = { run: () => Promise<unknown>; onSuccess: (out: unknown) => void };
const seen = vi.hoisted(() => ({ command: undefined as unknown, first: undefined as unknown, error: undefined as unknown, edit: vi.fn() }));
vi.mock("../api", async (original) => ({ ...(await original<typeof import("../api")>()), changeCommands: () => ({ edit: seen.edit }) }));
vi.mock("../../../lib/react/command", async (original) => ({
  ...(await original<typeof import("../../../lib/react/command")>()),
  useCommand: (command: unknown) => { seen.command = command; seen.first ??= command; return { mutate: vi.fn(), isPending: false, error: seen.error }; },
}));
vi.mock("@tanstack/react-router", async (original) => ({
  ...(await original<typeof import("@tanstack/react-router")>()),
  Link: (p: { params?: { id: string }; children?: React.ReactNode }) => <span data-to={p.params?.id}>{p.children}</span>,
}));
vi.mock("./effectuate-consequence", () => ({ EffectuateConsequence: () => null }));
vi.mock("../../../ui/composer/composer", () => ({ Composer: (p: { notice?: React.ReactNode; children?: React.ReactNode }) => <>{p.notice}{p.children}</> }));
beforeAll(() => loadCatalog("en"));
afterEach(() => { vi.useRealTimers(); seen.error = undefined; });

const renderToStaticMarkup = (node: React.ReactNode) => markup(node).replaceAll("&#x27;", "'");
const event = (action: string, more: object = {}) => ({ at: "2026-12-11T00:00:00Z", actor: "u", actorName: "Kim", action, ...more });
const d = { id: "c1", code: "OC-1", kind: "REORG", status: "APPROVED", effectiveDate: "2099-01-01", reason: "Merge", target: { kind: "ORG_UNIT", ref: "team", label: "Team" }, updatedAt: "2026-12-11T00:00:00Z",
  approvalSteps: [], settlementItems: [], proposal: [], events: [] } as unknown as Detail;
const report = (more: object): Report => ({ computedAt: "2026-12-11T00:00:00Z", stale: false, blockers: [], warnings: [], headcount: 0, dependentsTotal: 0, ...more });

const refused = event("effectuate.refused", { reason: "raw", reasonCode: "ASSIGNMENT_STARTS_ON_MOVE_DATE" });
const today = "2026-12-11";
/** What the page of a change due today says after `events`; the act that applies it now is the word NOW. */
const due = (events: object[], onNote: (n: Note) => void = () => {}) => {
  vi.setSystemTime(`${today}T03:00:00Z`);
  seen.first = undefined;
  return renderToStaticMarkup(
    <ChangeScheduled d={{ ...d, effectiveDate: today, version: "v7", events } as Detail} s={{ kind: "scheduled", days: 0, canTouch: true }} title="Merge" refetch={async () => ({})} onNote={onNote} effectuate="NOW" />);
};
const count = (html: string, text: string) => html.split(text).length - 1;

test("a check that met a busy period says nothing of saving: it runs by itself on a draft that is saved", () => {
  const html = renderToStaticMarkup(<ChangePreflight d={{ ...d, status: "DRAFT" } as Detail} submits checking={false} error={new ApiError(503, "period_busy", "busy")} onRerun={() => {}} />);
  expect(html).toContain(t("orgChange.preflight.busy"));
  expect(html).not.toContain(t("common.failed.code.period_busy"));
});

test("a change that only its day stopped says so once and moves to the next day in one press", async () => {
  let note: Note | undefined;
  const html = due([refused], (n) => { note = n; });
  expect(html).toContain(t("orgChange.scheduled.refused", { date: fmtDate(today) }));
  expect(html).toContain(t("orgChange.scheduled.refused.assignment"));
  expect(html).toMatch(new RegExp(`<button[^>]*btn--primary[^>]*>${t("composer.commit.to", { to: "12-12", verb: t("composer.verb.change") })}<`));
  // Applying it today can only fail again, and what applying does belongs beside a press that does it.
  expect(html).not.toContain("NOW");
  expect(html).not.toContain(t("orgChange.scheduled.due", { date: fmtDate(today) }));
  expect(count(html, "data-tone=")).toBe(1);

  const { run, onSuccess } = seen.first as Command;
  await run();
  expect(seen.edit).toHaveBeenCalledWith({ effectiveDate: "2026-12-12", expected_version: "v7" });
  onSuccess({ ...d, preflight: report({ warnings: [{ code: "FREEZE_WINDOW_REVIEW", label: "Payroll is closed" }] }) });
  expect(note).toEqual({ message: `${t("orgChange.receipt.rescheduled", { date: fmtDate("2026-12-12") })}\nPayroll is closed` });
  // The next day can fail as well: the receipt warns of it.
  onSuccess({ ...d, preflight: report({ blockers: [{ code: "workplace_not_open", label: "raw", dependentKind: "employee", count: 1 }] }) });
  expect(note).toMatchObject({ tone: "warn", message: expect.stringContaining(t("orgChange.refused.code.workplace_not_open")) as string });

  seen.error = new ApiError(409, "preflight_blocked", "raw", ["workplace_not_open"]);
  expect(due([refused])).toContain(t("orgChange.scheduled.blocked", { what: t("orgChange.refused.code.workplace_not_open") }));
});

test("a due change that is applied by hand and refused for its day offers the next one", () => {
  vi.setSystemTime(`${today}T03:00:00Z`);
  const apply = (error?: unknown) => {
    seen.error = error;
    return renderToStaticMarkup(<ChangeApply d={{ ...d, effectiveDate: today } as Detail} s={{ kind: "scheduled", days: 0, canTouch: true }} title="Merge" n={{} as Names} refetch={async () => ({})} onNote={() => {}} />);
  };
  const now = t("orgChange.effectuate", { title: "Merge" });
  const next = t("composer.commit.to", { to: "12-12", verb: t("composer.verb.change") });
  expect(apply()).toContain(now);
  expect(apply()).not.toContain(next);
  const html = apply(new ApiError(409, "assignment_starts_on_move_date", "raw"));
  expect(html).toContain(next);
  expect(html).not.toContain(now);
  // Whoever may not move it reads what happened, and is offered nothing.
  seen.error = undefined;
  const reader = renderToStaticMarkup(<ChangeApply d={{ ...d, effectiveDate: today, events: [refused] } as Detail} s={{ kind: "awaitApply" }} title="Merge" n={{} as Names} refetch={async () => ({})} onNote={() => {}} />);
  expect(reader).toContain(t("orgChange.scheduled.refused", { date: fmtDate(today) }));
  expect(reader).not.toContain("<button");
});

test("a move whose answer was lost landed only on a change that still waits for its day", async () => {
  const to = "2026-12-12";
  const now = (status: string) => ({ ...d, status, effectiveDate: to }) as Detail;
  const press = (found: Detail) => {
    vi.setSystemTime(`${today}T03:00:00Z`);
    seen.first = undefined;
    renderToStaticMarkup(<ChangeRefused d={{ ...d, effectiveDate: today }} refused={{ reasonCode: "ASSIGNMENT_STARTS_ON_MOVE_DATE" }} canMove refetch={async () => ({ data: found })} onMoved={() => {}} />);
    return (seen.first as unknown as Command).run();
  };
  seen.edit.mockRejectedValueOnce(new ApiError(409, "stale_revision", "raw"));
  await expect(press(now("APPROVED"))).resolves.toBe(LANDED);
  // Moved in another tab and cancelled since: it applies on no day.
  seen.edit.mockRejectedValueOnce(new ApiError(409, "conflict", "raw"));
  await expect(press(now("CANCELLED"))).rejects.toMatchObject({ code: "conflict" });
});

test("a change that something else stopped says what, and whether it can still apply by itself", () => {
  const stopped = (reasonCode: string) => due([event("effectuate.refused", { reason: "raw", reasonCode })]);
  const gone = stopped("ORG_UNIT_UNAVAILABLE");
  expect(gone).toContain(t("orgChange.preflight.code.ORG_UNIT_UNAVAILABLE"));
  expect(gone).not.toContain(t("orgChange.scheduled.refused.stays"));
  expect(gone).toContain(t("orgChange.scheduled.refused.redo"));
  // The text says to cancel it, so that is the button; another date or reason would not help.
  const cancel = (tone: string) => new RegExp(`<button[^>]*btn--${tone}[^>]*>${t("orgChange.scheduled.cancel")}<`);
  expect(gone).toMatch(cancel("primary"));
  expect(gone).not.toContain(t("orgChange.scheduled.edit"));
  // Whoever may not cancel it is not told to.
  const events = [event("effectuate.refused", { reasonCode: "ORG_UNIT_UNAVAILABLE" })];
  const reader = renderToStaticMarkup(<ChangeApply d={{ ...d, effectiveDate: today, events } as Detail} s={{ kind: "awaitApply" }} title="Merge" n={{} as Names} refetch={async () => ({})} onNote={() => {}} />);
  expect(reader).toContain(t("orgChange.scheduled.refused.stays"));
  expect(reader).not.toContain(t("orgChange.scheduled.refused.redo"));
  expect(gone).not.toContain(t("orgChange.scheduled.refused.waits"));
  const html = stopped("WORKPLACE_NOT_OPEN");
  expect(html).toContain(t("orgChange.refused.code.workplace_not_open"));
  expect(html).toContain(t("orgChange.scheduled.refused.waits"));
  expect(html).not.toContain(t("orgChange.scheduled.refused.stays"));
  expect(html).toContain(t("orgChange.scheduled.edit"));
  expect(html).toMatch(cancel("ghost btn--danger"));
  expect(html).not.toContain("NOW");
  expect(html).not.toContain("12-12");
  expect(due([event("effectuate.refused", { reason: "raw" })])).toContain("raw");
});

test("a change due today that nothing has refused is applied now, and so is one moved since", () => {
  for (const events of [[], [refused, event("reschedule", { reason: `effectiveDate=${today}` })]]) {
    const html = due(events);
    expect(html).toContain("NOW");
    expect(html).toContain(t("orgChange.scheduled.due", { date: fmtDate(today) }));
    expect(html).not.toContain(t("orgChange.scheduled.refused", { date: fmtDate(today) }));
  }
});

test("a date the change could not apply on is refused with what stops it, and a new one says what to check", () => {
  let note: Note | undefined;
  const edit = () => renderToStaticMarkup(<DraftEditor d={d} scheduled refetch={async () => ({})} onSaved={() => {}} onNote={(n) => { note = n; }} onClose={() => {}} />);
  seen.error = new ApiError(409, "preflight_blocked", "raw", ["assignment_starts_on_move_date"]);
  expect(edit()).toContain(t("orgChange.scheduled.blocked", { what: t("orgChange.refused.code.assignment_starts_on_move_date") }));
  seen.error = new ApiError(409, "preflight_blocked", "raw", ["SOMETHING_NEW"]);
  expect(edit()).toContain(t("orgChange.scheduled.blocked", { what: t("orgChange.scheduled.blocked.other") }));
  seen.error = undefined;
  edit();
  const { onSuccess } = seen.command as Command;
  onSuccess({ ...d, preflight: report({ blockers: [{ code: "ORG_UNIT_UNAVAILABLE", label: "raw", dependentKind: "org_unit", count: 1 }], warnings: [{ code: "FREEZE_WINDOW_REVIEW", label: "Payroll is closed" }] }) });
  expect(note?.message).toBe(`${t("orgChange.receipt.rescheduled", { date: fmtDate(d.effectiveDate) })}\n${t("orgChange.preflight.code.ORG_UNIT_UNAVAILABLE")} · Payroll is closed`);
});

test("the check names each other open change to the same department that this reader may open", () => {
  const check = (more: object) => renderToStaticMarkup(<ChangePreflight d={{ ...d, status: "DRAFT" }} submits checking={false} onRerun={() => {}} report={report({ passed: ["CHANGE_REHEARSED", "ORG_UNIT_CYCLE"], ...more })} />);
  const changes = [
    { id: "c2", code: "OC-2", draftedByName: "Lee", effectiveDate: "2099-02-01" },
    { id: "c3", code: "OC-3", effectiveDate: "2099-03-01" },
  ];
  const html = check({ warnings: [{ code: "OTHER_OPEN_CHANGE", label: "raw", count: 3, changes }] });
  expect(html).toContain(t("orgChange.preflight.code.OTHER_OPEN_CHANGE", { count: 3 }));
  expect(html).toContain(`<span data-to="c2">${t("orgChange.preflight.other", { code: "OC-2", date: fmtDate("2099-02-01") })} · Lee</span>`);
  expect(html).toContain(`<span data-to="c3">${t("orgChange.preflight.other", { code: "OC-3", date: fmtDate("2099-03-01") })}</span>`);
  // The rows add up to the count, and nothing beside them says that there is no conflict.
  expect(html).toContain(t("orgChange.preflight.other.hidden", { count: 1 }));
  expect(html).not.toContain(t("orgChange.preflight.passed.CHANGE_REHEARSED"));
  expect(html).toContain(t("orgChange.preflight.passed", { count: 1 }));
  const all = check({ warnings: [{ code: "OTHER_OPEN_CHANGE", label: "raw", count: 2, changes }] });
  expect(all).not.toContain("no permission to view");
  expect(check({})).toContain(t("orgChange.preflight.passed.CHANGE_REHEARSED"));
});
