// SPDX-License-Identifier: LicenseRef-Proprietary
import { createElement, type MouseEvent, type ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import type { components } from "@console/api/schema";
import { loadCatalog, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { APPROVAL_ROLE, label } from "../../../lib/labels";
import { get, readIdentity } from "../../../lib/query";
import type { Button } from "../../../ui/button/button";
import { ApiError } from "../../../reference/authz/api";
import { InboxCommand } from "./inbox-command";
import { OrgChangeInlineRowActions, OrgChangeWorklistDecisionFooter } from "./org-change-worklist-actions";

type Detail = components["schemas"]["OrgChangeDetail"];
type Command = { run: () => Promise<unknown>; invalidates: readonly string[]; onSuccess: (out?: unknown) => void };
const state = vi.hoisted(() => ({
  units: { items: [{ id: "from", headcount: 5 }] } as { items: { id: string; headcount: number }[] } | undefined,
  unitsFetching: false, unitsFailed: false, unitsFresh: true, snapshots: [] as number[],
  detail: undefined as Detail | undefined, detailFresh: true, detailFailed: false, fetching: false, pending: false, open: false, error: null as unknown,
  buttons: [] as Parameters<typeof Button>[0][], command: undefined as Command | undefined,
  decide: vi.fn(), effectuate: vi.fn(), edit: vi.fn(), focus: vi.fn(), mutate: vi.fn(), note: vi.fn(), reads: [] as string[],
}));
vi.mock("react", async original => {
  const actual = await original<typeof import("react")>();
  return { ...actual, useState: (initial: unknown) => initial === false ? [state.open, (open: boolean) => { state.open = open; }] : actual.useState(initial) };
});
vi.mock("@tanstack/react-query", async (original) => ({ ...await original<typeof import("@tanstack/react-query")>(), useQuery: (query: Parameters<typeof readIdentity>[0] & { enabled?: boolean }) => {
  if (query.enabled === false) return { data: undefined, isPending: true };
  const path = String(JSON.parse(readIdentity(query))[0]);
  state.reads.push(path);
  if (path === "/api/v1/org-changes/{id}/access-moves") return { data: undefined, error: null, isError: false, isPending: true, isFetching: true, isFetchedAfterMount: false };
  if (path === "/api/v1/org-units") return { data: state.units, isSuccess: !!state.units && !state.unitsFailed, isFetchedAfterMount: state.unitsFresh, isFetching: state.unitsFetching, error: state.unitsFailed ? new Error("headcount unavailable") : null };
  return { data: state.detail, isSuccess: !!state.detail && !state.detailFailed, isPending: !state.detail, isFetchedAfterMount: state.detailFresh, isError: state.detailFailed, isFetching: state.fetching, error: null, refetch: vi.fn() };
} }));
vi.mock("../api", () => ({
  blockerCodes: () => [],
  changeQuery: (id: string) => get("/api/v1/org-changes/{id}", { params: { path: { id } } }),
  accessMovesQuery: (id: string) => get("/api/v1/org-changes/{id}/access-moves", { params: { path: { id } } }),
  changeCommands: (id: string) => ({ decide: (...args: unknown[]) => state.decide(id, ...args), effectuate: () => state.effectuate(id), edit: (...args: unknown[]) => state.edit(id, ...args) }),
}));
vi.mock("../../../reference/org/ui/use-change-note", () => ({ noteChange: (...args: unknown[]) => state.note(...args) }));
vi.mock("../../../lib/react/announce", () => ({ focusSoon: (...args: unknown[]) => state.focus(...args) }));
vi.mock("../../../lib/react/command", () => ({ useCommand: (options: Command) => {
  state.command = options;
  return { mutate: state.mutate, isPending: state.pending, error: state.error };
} }));
vi.mock("../../../lib/react/command-error", () => ({ CommandError: ({ error, own }: { error: unknown; own?: (code: string) => ReactNode }) => error ? createElement("div", { role: "alert" }, own?.((error as { code: string }).code) ?? String(error)) : null }));
vi.mock("./effectuate-consequence", () => ({ EffectuateConsequence: ({ d }: { d: Detail }) => { state.snapshots.push(d.headcount); return createElement("span", null, t("org.change.effectuate.apply", { code: d.code })); } }));
vi.mock("../../../ui/dialog", () => ({ Dialog: ({ open, children }: { open: boolean; children: ReactNode }) => open ? createElement("div", { role: "dialog" }, children) : null }));
vi.mock("../../../ui/button/button", async (original) => {
  const actual = await original<typeof import("../../../ui/button/button")>();
  return { ...actual, Button: (props: Parameters<typeof Button>[0]) => { state.buttons.push(props); return createElement(actual.Button, props); } };
});
const detail = (): Detail => ({
  id: "change", version: "41", code: "OC-2026-0012", kind: "REORG", status: "IN_APPROVAL", target: { kind: "ORG_UNIT", ref: "unit", label: "인사부" },
  effectiveDate: "2026-10-23", reason: "부서 개편", headcount: 3, siteCount: 1, teamCount: 1, draftedBy: "drafter", draftedByName: "기안자", createdAt: "2026-10-20T00:00:00Z", updatedAt: "2026-10-20T00:00:00Z",
  proposal: [], settlementItems: [], events: [], approvalSteps: [
    { id: "previous", stepOrder: 1, roleKey: "hr", decision: "APPROVED", decidedByName: "담당자" },
    { id: "next", stepOrder: 2, roleKey: "finance", decision: "PENDING", decidedByName: null },
  ],
});
const render = (command: "approve" | "effectuate", extra?: { canDecide?: boolean; focusAfter?: string }) => {
  state.buttons = [];
  return renderToStaticMarkup(<InboxCommand id="change" command={command} {...extra} />);
};
const click = (button: Parameters<typeof Button>[0]) => button.onClick!({} as MouseEvent<HTMLButtonElement>);
beforeAll(() => loadCatalog("ko"));
beforeEach(() => {
  vi.clearAllMocks();
  state.units = { items: [{ id: "from", headcount: 5 }] }; state.unitsFetching = false; state.unitsFailed = false; state.unitsFresh = true; state.snapshots = [];
  state.detail = detail(); state.detailFresh = true; state.detailFailed = false; state.fetching = false; state.pending = false; state.open = false; state.error = null; state.command = undefined; state.reads = [];
});

test("inline approval sends the current pending step and refreshes the inbox with focus recovered", async () => {
  const markup = render("approve");
  expect(markup).toContain(t("orgChange.turn", { role: label(APPROVAL_ROLE, "finance") }));
  expect(state.reads).toEqual(["/api/v1/org-changes/{id}"]);
  const approve = state.buttons[0]!;
  expect(markup).not.toContain("btn--primary");
  expect(approve.disabled).toBe(false);
  click(approve);
  expect(state.mutate).toHaveBeenCalledWith(undefined);
  await state.command!.run();
  expect(state.decide).toHaveBeenCalledWith("change", "next", "APPROVED", "41");
  expect(state.effectuate).not.toHaveBeenCalled();
  expect(state.command!.invalidates).toContain("/api/v1/me/action-inbox");
  expect(state.command!.invalidates).toContain("/api/v1/org-changes");
  state.command!.onSuccess(state.detail);
  expect(state.focus).toHaveBeenCalledWith("inbox-title");
});

test("inline approval omits button when canDecide=false and honors custom focusAfter", () => {
  expect(render("approve", { canDecide: false })).toBe("");
  render("approve", { focusAfter: "home-title" });
  state.command!.onSuccess(state.detail);
  expect(state.focus).toHaveBeenCalledWith("home-title");
});

test.each([
  ["the row of the inbox", <InboxCommand key="row" id="change" command="approve" />],
  ["the row of the worklist", <OrgChangeInlineRowActions key="inline" id="change" onSelectForReject={() => {}} />],
  ["the worklist's side pane", <OrgChangeWorklistDecisionFooter key="pane" id="change" />],
])("the last approval in %s leaves what its check found, an earlier one or a rejection nothing", (_, place) => {
  renderToStaticMarkup(place);
  const now = (status: Detail["status"]) => ({ ...state.detail!, status, preflight: { computedAt: "2026-10-23T03:00:00Z", stale: false, headcount: 3, dependentsTotal: 0, warnings: [], blockers: [{ code: "workplace_not_open", label: "raw", dependentKind: "employee", count: 1 }] } });
  state.command!.onSuccess(now("IN_APPROVAL"));
  state.command!.onSuccess(now("REJECTED"));
  expect(state.note).not.toHaveBeenCalled();
  state.command!.onSuccess(now("APPROVED"));
  expect(state.note).toHaveBeenCalledWith({ id: "change", code: "OC-2026-0012", on: "inbox", tone: "warn", message: [
    `${t("org.change.decided.APPROVED", { role: label(APPROVAL_ROLE, "finance") })} · ${t("orgChange.decided.applies", { date: fmtDate("2026-10-23") })}`,
    t("orgChange.refused.code.workplace_not_open"),
  ].join("\n") });
});

test("a change that is not the one read any more is not approved from the row by pressing again", () => {
  state.error = new ApiError(409, "lifecycle.refuse.stale_version", "raw");
  render("approve");
  expect(state.buttons[0]!.disabled).toBe(true);
});

test("a closing is not approved from the row before what becomes of the access was read", () => {
  state.detail!.proposal = [{ op: "DISSOLVE_ORG_UNIT", orgUnitId: "unit" }];
  render("approve");
  expect(state.buttons[0]!.disabled).toBe(true);
});

test("the worklist's row and side pane name the version of the change they decide", async () => {
  const decide = async (place: ReactNode, input?: "REJECTED") => {
    renderToStaticMarkup(place);
    await (state.command!.run as (input?: "REJECTED") => Promise<unknown>)(input);
    return state.decide.mock.lastCall;
  };
  expect(await decide(<OrgChangeInlineRowActions id="change" onSelectForReject={() => {}} />)).toEqual(["change", "next", "APPROVED", "41"]);
  expect(await decide(<OrgChangeWorklistDecisionFooter id="change" />, "REJECTED")).toEqual(["change", "next", "REJECTED", "41", undefined]);
});

test.each(["missing", "fetching", "cached", "failed", "pending"] as const)("approval stays disarmed while its step is %s", (reason) => {
  if (reason === "missing") state.detail!.approvalSteps = [];
  if (reason === "fetching") state.fetching = true;
  if (reason === "cached") state.detailFresh = false;
  if (reason === "failed") state.detailFailed = true;
  if (reason === "pending") state.pending = true;
  render("approve");
  expect(state.buttons[0]!.disabled).toBe(true);
  expect(state.mutate).not.toHaveBeenCalled();
});

test("effectuation loads its consequence with the row and sends only after inline confirmation", async () => {
  const markup = render("effectuate");
  expect(markup).toContain(t("org.change.effectuate.apply", { code: "OC-2026-0012" }));
  expect(markup).not.toContain('role="dialog"');
  expect(markup).not.toContain("btn--primary");
  click(state.buttons[0]!);
  expect(state.mutate).not.toHaveBeenCalled();
  const dialog = render("effectuate");
  expect(dialog).toContain('role="dialog"');
  click(state.buttons.at(-1)!);
  expect(state.mutate).toHaveBeenCalledWith(undefined);
  await state.command!.run();
  expect(state.effectuate).toHaveBeenCalledWith("change");
  expect(state.decide).not.toHaveBeenCalled();
  expect(state.command!.invalidates).toEqual(expect.arrayContaining(["/api/v1/me/action-inbox", "/api/v1/org-changes", "/api/v1/employees", "/api/v1/employment-assignments"]));
  state.command!.onSuccess(state.detail);
  expect(state.open).toBe(false);
  expect(state.focus).toHaveBeenCalledWith("inbox-title");
});

test("a change its day stopped is moved to the next day from the inbox instead of being applied again", async () => {
  vi.setSystemTime("2026-10-23T03:00:00Z");
  const refused = { at: "2026-10-23T00:05:00Z", actor: "drafter", actorName: null, action: "effectuate.refused", reason: "raw", reasonCode: "ASSIGNMENT_STARTS_ON_MOVE_DATE" };
  state.detail = { ...detail(), status: "APPROVED", events: [refused] };
  const markup = render("effectuate");
  // The row's reason already says that it failed and why: here is only what to do.
  expect(markup).not.toContain(t("orgChange.scheduled.refused.assignment"));
  expect(markup).not.toContain(t("org.change.effectuate"));
  expect(state.buttons.map((b) => b.children)).toEqual([t("composer.commit.to", { to: "10-24", verb: t("composer.verb.change") })]);
  click(state.buttons[0]!);
  expect(state.mutate).toHaveBeenCalledWith(undefined);
  await state.command!.run();
  expect(state.edit).toHaveBeenCalledWith("change", { effectiveDate: "2026-10-24", expected_version: "41" });
  expect(state.effectuate).not.toHaveBeenCalled();
  expect(state.command!.invalidates).toEqual(expect.arrayContaining(["/api/v1/me/action-inbox", "/api/v1/org-changes"]));
  state.command!.onSuccess({ ...state.detail, preflight: { computedAt: "2026-10-23T03:00:00Z", stale: false, headcount: 3, dependentsTotal: 0, warnings: [], blockers: [{ code: "workplace_not_open", label: "raw", dependentKind: "employee", count: 1 }] } });
  expect(state.focus).toHaveBeenCalledWith("inbox-title");
  // The row leaves with the move, so its receipt stands on the inbox.
  expect(state.note).toHaveBeenCalledWith({ id: "change", code: "OC-2026-0012", on: "inbox", tone: "warn",
    message: [t("orgChange.receipt.rescheduled", { date: fmtDate("2026-10-24") }), t("orgChange.refused.code.workplace_not_open")].join("\n") });
  // Applied by hand before the schedule tried, it is stopped by the same day and moved the same way.
  state.detail = { ...state.detail, events: [] };
  state.error = new ApiError(409, "assignment_starts_on_move_date", "raw");
  expect(render("effectuate")).toContain(t("orgChange.scheduled.refused.assignment"));
  expect(state.buttons.map((b) => b.children)).toEqual([t("composer.commit.to", { to: "10-24", verb: t("composer.verb.change") })]);
  state.error = null;
  // Another refusal has no such day: the row leaves the rest to the record.
  state.detail = { ...state.detail, events: [{ ...refused, reasonCode: "ORG_UNIT_UNAVAILABLE" }] };
  expect(render("effectuate")).toBe("");
  expect(state.buttons).toHaveLength(0);
  vi.useRealTimers();
});

test("an unread or refreshing consequence cannot be confirmed and a command failure stays visible", () => {
  state.detail = undefined;
  render("effectuate");
  expect(state.buttons[0]!.disabled).toBe(true);
  state.units = { items: [{ id: "from", headcount: 5 }] }; state.unitsFetching = false; state.unitsFailed = false; state.unitsFresh = true; state.snapshots = [];
  state.detail = detail(); state.fetching = true; state.open = true; state.error = new Error("write refused");
  expect(render("effectuate")).toContain("write refused");
  expect(state.buttons.at(-1)!.disabled).toBe(true);
  expect(state.mutate).not.toHaveBeenCalled();
});


test.each(["missing", "fetching", "failed", "cached"] as const)("moving people uses the server impact even when the unrelated units read is %s", (stateOfRead) => {
  state.detail!.headcount = 1;
  state.detail!.proposal = [{ op: "REASSIGN_ORG_UNIT", fromOrgUnit: "from", toOrgUnit: "to", scope: { company: "company" } }];
  if (stateOfRead === "missing") state.units = undefined;
  if (stateOfRead === "fetching") state.unitsFetching = true;
  if (stateOfRead === "failed") state.unitsFailed = true;
  if (stateOfRead === "cached") state.unitsFresh = false;
  render("effectuate");
  expect(state.buttons[0]!.disabled).toBe(false);
  state.open = true;
  render("effectuate");
  expect(state.buttons.at(-1)!.disabled).toBe(false);
  expect(state.reads).not.toContain("/api/v1/org-units");
  expect(state.snapshots).toEqual([1, 1, 1]);
});

test("the row and confirmation disclose the same server-computed headcount", () => {
  state.detail!.headcount = 1;
  state.detail!.proposal = [{ op: "REASSIGN_ORG_UNIT", fromOrgUnit: "from", toOrgUnit: "to", scope: { company: "company" } }];
  render("effectuate");
  expect(state.buttons[0]!.disabled).toBe(false);
  click(state.buttons[0]!);
  render("effectuate");
  expect(state.snapshots).toHaveLength(3);
  for (const snapshot of state.snapshots) expect(snapshot).toBe(state.detail!.headcount);
  expect(state.reads).not.toContain("/api/v1/org-units");
});

test.each(["missing", "fetching", "cached", "failed", "pending"] as const)("effectuation stays disarmed while its server impact is %s", reason => {
  state.open = true;
  if (reason === "missing") state.detail = undefined;
  if (reason === "fetching") state.fetching = true;
  if (reason === "cached") state.detailFresh = false;
  if (reason === "failed") state.detailFailed = true;
  if (reason === "pending") state.pending = true;
  render("effectuate");
  expect(state.buttons[0]!.disabled).toBe(true);
  expect(state.buttons.at(-1)!.disabled).toBe(true);
  expect(state.mutate).not.toHaveBeenCalled();
});
