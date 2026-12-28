// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { get, queryPath } from "../../../lib/query";
import { todayKst } from "../../../lib/pure/today";
import {
  directoryPersonSearchQuery,
  pushLeavePromotion,
  pushLeaveRefusalNotice,
} from "../api/leave-admin";
import { parseDesignatedDates } from "../domain/leave-designated-dates";
import {
  clearLeaveNoticeDraft,
  patchLeaveNoticeDraft,
  readLeaveNoticeDraft,
} from "../domain/leave-notice-draft";
import { LeaveConsoleView } from "./leave-console-view";
import { resolveStateSlot } from "../domain/state-slot-harness";

type CmdState = {
  error: unknown;
  variables: unknown;
  isChecking: boolean;
  mutate: (vars: unknown) => Promise<void>;
  reset: () => void;
};

const { postApi, h } = vi.hoisted(() => ({
  postApi: vi.fn(),
  h: {
    active: false,
    cursor: 0,
    slots: [] as unknown[],
    cmdCursor: 0,
    cmds: [] as CmdState[],
    lastCmd: Promise.resolve(),
    onFilter: null as null | ((v: "all" | "promote") => void),
    onSearch: null as null | ((v: string) => void),
    onSelect: null as null | ((id: string) => void),
    selects: [] as Array<{ value: string; onChange?: (e: { target: { value: string } }) => void }>,
    dateField: null as null | { value: string; onChange: (v: string, entered: boolean) => void },
    designatedField: null as null | { value: string; onChange?: (e: { target: { value: string } }) => void },
    buttons: new Map<string, { disabled?: boolean; onClick?: () => void }>(),
  },
}));

vi.mock("react", async (original) => {
  const actual = await original<typeof import("react")>();
  return {
    ...actual,
    useState: <T,>(initial: T | (() => T)) => resolveStateSlot(h, initial, actual.useState, 6),
  };
});

vi.mock("../../../lib/query", async (original) => {
  const actual = await original<typeof import("../../../lib/query")>();
  return { ...actual, get: vi.fn((...args: Parameters<typeof actual.get>) => actual.get(...args)) };
});

vi.mock("@console/api", async (original) => {
  const actual = await original<typeof import("@console/api")>();
  return { ...actual, api: { POST: postApi } };
});

vi.mock("@tanstack/react-router", () => ({
  Link: ({ children }: { children: unknown }) => <span>{children as never}</span>,
}));

const ROSTER = [
  { employee_id: "emp-a", name: "Alice Kim", team: "Ops", grant: 15, used: 10, left: 5, tone: "ok" as const, target_user_id: "user-a", branch_id: "branch-1" },
  { employee_id: "emp-b", name: "Bob Park", team: "Sales", grant: 15, used: 1, left: 14, tone: "promote" as const, target_user_id: "user-b", branch_id: "branch-1" },
];

vi.mock("@tanstack/react-query", async (original) => {
  const actual = await original<typeof import("@tanstack/react-query")>();
  return {
    ...actual,
    useQuery: (q: Parameters<typeof queryPath>[0]) => {
      if (!h.active) return actual.useQuery(q as never);
      const path = queryPath(q);
      if (path === "/api/v1/access/me") {
        return { isPending: false, isSuccess: true, error: null, data: { phase: "OPERATING", is_ops: false, entries: [{ grant_id: "g1", domain: "hr_basic", level: "edit", enforcement: "ENFORCED", scope: { kind: "ORG" } }] } };
      }
      if (path === "/api/v1/leave/balances") {
        return { isPending: false, isSuccess: true, error: null, refetch: () => {}, data: { items: ROSTER } };
      }
      if (path === "/api/v1/branches") {
        return { isPending: false, isSuccess: true, error: null, data: [{ id: "branch-1", name: "Seoul HQ" }] };
      }
      return { isPending: false, isSuccess: true, error: null, data: { items: [] } };
    },
  };
});

vi.mock("../../../lib/react/command", async (original) => {
  const actual = await original<typeof import("../../../lib/react/command")>();
  return {
    ...actual,
    useCommand: <I, O>(opts: Parameters<typeof actual.useCommand<I, O>>[0]) => {
      if (!h.active) return actual.useCommand(opts);
      const idx = h.cmdCursor++;
      const state = (h.cmds[idx] ??= { error: null, variables: undefined, isChecking: false, mutate: async () => {}, reset: () => {} });
      state.reset = () => { state.error = null; state.variables = undefined; };
      state.mutate = async (vars: unknown) => {
        const run = (async () => {
          state.variables = vars;
          state.error = null;
          try {
            const out = await opts.run(vars as I, "test-key");
            opts.onSuccess?.(out, vars as I);
          } catch (err) {
            state.error = err;
          }
        })();
        h.lastCmd = run;
        await run;
      };
      return { ...state, isPending: false, isSending: false, isSuccess: false, isError: Boolean(state.error), mutateAsync: state.mutate, check: vi.fn(), requestKey: undefined } as unknown as ReturnType<typeof actual.useCommand<I, O>>;
    },
  };
});

vi.mock("../../../ui/patterns/worklist-parts", async (orig) => {
  const a = await orig<typeof import("../../../ui/patterns/worklist-parts")>();
  return {
    ...a,
    WorklistSegmentBar: (p: Parameters<typeof a.WorklistSegmentBar>[0]) => { if (h.active) h.onFilter = p.onChange as (v: "all" | "promote") => void; return a.WorklistSegmentBar(p); },
    WorklistSearchField: (p: Parameters<typeof a.WorklistSearchField>[0]) => { if (h.active) h.onSearch = p.onChange; return a.WorklistSearchField(p); },
  };
});
vi.mock("../../../ui/table", async (orig) => {
  const a = await orig<typeof import("../../../ui/table")>();
  return { ...a, Table: (p: Parameters<typeof a.Table>[0]) => { if (h.active) h.onSelect = p.onSelect as (id: string) => void; return a.Table(p); } };
});
vi.mock("../../../ui/field/select-input", async (orig) => {
  const a = await orig<typeof import("../../../ui/field/select-input")>();
  return { ...a, SelectInput: (p: Parameters<typeof a.SelectInput>[0]) => { if (h.active) h.selects.push({ value: String(p.value ?? ""), onChange: p.onChange as never }); return a.SelectInput(p); } };
});
vi.mock("../../../ui/date/date-field", async (orig) => {
  const a = await orig<typeof import("../../../ui/date/date-field")>();
  return { ...a, DateField: (p: Parameters<typeof a.DateField>[0]) => { if (h.active) h.dateField = { value: p.value, onChange: p.onChange }; return a.DateField(p); } };
});
vi.mock("../../../ui/field/field", async (orig) => {
  const a = await orig<typeof import("../../../ui/field/field")>();
  return { ...a, TextInput: (p: Parameters<typeof a.TextInput>[0]) => { if (h.active) h.designatedField = { value: String(p.value ?? ""), onChange: p.onChange as never }; return a.TextInput(p); } };
});
vi.mock("../../../ui/button/button", async (orig) => {
  const a = await orig<typeof import("../../../ui/button/button")>();
  return { ...a, Button: (p: Parameters<typeof a.Button>[0]) => { if (h.active && typeof p.children === "string") h.buttons.set(p.children, { disabled: p.disabled, onClick: p.onClick as () => void }); return a.Button(p); } };
});

function renderView() {
  h.cursor = 0;
  h.cmdCursor = 0;
  h.selects = [];
  h.dateField = null;
  h.designatedField = null;
  h.buttons = new Map();
  return renderToStaticMarkup(<LeaveConsoleView />);
}

const defaultEnd = () => `${todayKst().slice(0, 4)}-12-31`;
const trackSelect = () => h.selects.at(-1)!;

beforeAll(() => loadCatalog("en"));
afterEach(() => {
  postApi.mockReset();
  vi.mocked(get).mockClear();
  Object.assign(h, { active: false, cursor: 0, slots: [], cmdCursor: 0, cmds: [], lastCmd: Promise.resolve(), onFilter: null, onSearch: null, onSelect: null, selects: [], dateField: null, designatedField: null, buttons: new Map() });
});

test("parseDesignatedDates parses comma/whitespace separated ISO dates and rejects invalid tokens", () => {
  expect(parseDesignatedDates("2026-11-10, 2026-11-11 2026-11-10")).toEqual({ dates: ["2026-11-10", "2026-11-11"], valid: true });
  expect(parseDesignatedDates("   ")).toEqual({ dates: [], valid: true });
  expect(parseDesignatedDates("2026-11-10, 11/12/2026")).toEqual({ dates: [], valid: false });
});

test("leave-notice-draft helpers isolate employee drafts safely including prototype keys", () => {
  const patched = patchLeaveNoticeDraft({}, "emp-a", "2026-06-01", { track: "first_year_late", leavePeriodEnd: "2027-03-31", designatedInput: "2027-03-10" });
  expect(readLeaveNoticeDraft(patched, "emp-a", "2026-06-01")).toEqual({ track: "first_year_late", leavePeriodEnd: "2027-03-31", designatedInput: "2027-03-10" });
  expect(readLeaveNoticeDraft(patched, "emp-b", "2026-06-01")).toEqual({ track: "annual", leavePeriodEnd: "2026-12-31", designatedInput: "" });
  expect(readLeaveNoticeDraft(patched, "constructor", "2026-06-01")).toEqual({ track: "annual", leavePeriodEnd: "2026-12-31", designatedInput: "" });
  expect(readLeaveNoticeDraft(clearLeaveNoticeDraft(patched, "emp-a"), "emp-a", "2026-06-01")).toEqual({ track: "annual", leavePeriodEnd: "2026-12-31", designatedInput: "" });
});

test("directoryPersonSearchQuery performs a targeted search instead of an unbounded 200-row scan", () => {
  directoryPersonSearchQuery("Alex Kim");
  expect(get).toHaveBeenCalledWith("/api/v1/directory/people", { params: { query: { search: "Alex Kim", limit: 20, include_inactive: false } } });
});

test("pushLeavePromotion and pushLeaveRefusalNotice send track, leave_period_end, and round-2 designated_dates", async () => {
  postApi.mockResolvedValue({ data: { id: "p1" }, response: new Response(null, { status: 200 }) });
  await pushLeavePromotion({ branch_id: "b1", target_user_id: "u1", target_employee_id: "e1", target_name: "Alex Kim", round: 2, track: "annual", leave_period_end: "2026-12-31", designated_dates: ["2026-11-10", "2026-11-11"] });
  expect(postApi).toHaveBeenLastCalledWith("/api/v1/leave/promotions", { body: { branch_id: "b1", target_user_id: "u1", target_employee_id: "e1", target_name: "Alex Kim", round: 2, track: "annual", leave_period_end: "2026-12-31", designated_dates: ["2026-11-10", "2026-11-11"] } });
  await pushLeaveRefusalNotice({ branch_id: "b1", target_user_id: "u1", target_employee_id: "e1", target_name: "Alex Kim", track: "first_year_late", leave_period_end: "2026-12-31" });
  expect(postApi).toHaveBeenLastCalledWith("/api/v1/leave/refusal-notices", { body: { branch_id: "b1", target_user_id: "u1", target_employee_id: "e1", target_name: "Alex Kim", track: "first_year_late", leave_period_end: "2026-12-31" } });
});

test("LeaveConsoleView isolates notice draft inputs when switching employees via row selection", async () => {
  h.active = true;
  postApi.mockResolvedValue({ data: { id: "p1" }, response: new Response(null, { status: 200 }) });

  renderView();
  trackSelect().onChange?.({ target: { value: "first_year_late" } });
  h.dateField!.onChange("2027-04-30", true);
  h.designatedField!.onChange?.({ target: { value: "2027-04-10, 2027-04-11" } });
  renderView();
  expect(trackSelect().value).toBe("first_year_late");
  expect(h.dateField!.value).toBe("2027-04-30");
  expect(h.designatedField!.value).toBe("2027-04-10, 2027-04-11");

  h.onSelect!("emp-b");
  renderView();
  expect(trackSelect().value).toBe("annual");
  expect(h.dateField!.value).toBe(defaultEnd());
  expect(h.designatedField!.value).toBe("");
  expect(h.buttons.get(t("attendance.leave.promoteRound2"))?.disabled).toBe(true);

  h.buttons.get(t("attendance.leave.promoteRound1"))?.onClick?.();
  await h.lastCmd;
  expect(postApi).toHaveBeenLastCalledWith("/api/v1/leave/promotions", {
    body: { branch_id: "branch-1", target_user_id: "user-b", target_employee_id: "emp-b", target_name: "Bob Park", round: 1, track: "annual", leave_period_end: defaultEnd() },
  });
});

test("LeaveConsoleView isolates notice inputs when search or segment filter shifts effective selection", async () => {
  h.active = true;
  postApi.mockResolvedValue({ data: { id: "p2" }, response: new Response(null, { status: 200 }) });

  renderView();
  trackSelect().onChange?.({ target: { value: "first_year_early" } });
  h.dateField!.onChange("2027-06-30", true);
  h.designatedField!.onChange?.({ target: { value: "2027-06-15" } });
  renderView();

  // Segment filter hides Alice (tone="ok"), shifting visible[0] to Bob (tone="promote").
  h.onFilter!("promote");
  renderView();
  expect(trackSelect().value).toBe("annual");
  expect(h.dateField!.value).toBe(defaultEnd());
  expect(h.designatedField!.value).toBe("");

  h.buttons.get(t("attendance.leave.refusalNotice"))?.onClick?.();
  await h.lastCmd;
  expect(postApi).toHaveBeenLastCalledWith("/api/v1/leave/refusal-notices", {
    body: { branch_id: "branch-1", target_user_id: "user-b", target_employee_id: "emp-b", target_name: "Bob Park", track: "annual", leave_period_end: defaultEnd() },
  });

  // Reset to all (Alice selected again), then filter via search box so only Bob remains.
  h.onFilter!("all");
  renderView();
  expect(trackSelect().value).toBe("first_year_early");
  h.onSearch!("Bob");
  renderView();
  expect(trackSelect().value).toBe("annual");
  expect(h.dateField!.value).toBe(defaultEnd());
  expect(h.designatedField!.value).toBe("");
});

test("LeaveConsoleView scopes receipts and command errors to the target employee and clears draft after send", async () => {
  h.active = true;
  postApi.mockResolvedValueOnce({ data: { id: "p3" }, response: new Response(null, { status: 200 }) });

  renderView();
  trackSelect().onChange?.({ target: { value: "first_year_late" } });
  h.designatedField!.onChange?.({ target: { value: "2026-12-23" } });
  renderView();
  h.buttons.get(t("attendance.leave.promoteRound2"))?.onClick?.();
  await h.lastCmd;

  const afterSendHtml = renderView();
  expect(afterSendHtml).toContain(t("attendance.leave.sentPromotion", { name: "Alice Kim", round: 2 }));
  expect(h.designatedField!.value).toBe("");
  expect(trackSelect().value).toBe("annual");

  // Switching to Bob hides Alice's receipt.
  h.onSelect!("emp-b");
  const bobHtml = renderView();
  expect(bobHtml).not.toContain(t("attendance.leave.sentPromotion", { name: "Alice Kim", round: 2 }));

  // Command failure for Bob must not leak onto Alice when switching back.
  postApi.mockRejectedValueOnce(new Error("validation failed"));
  h.buttons.get(t("attendance.leave.promoteRound1"))?.onClick?.();
  await h.lastCmd;
  expect(renderView()).toContain('role="alert"');

  h.onSelect!("emp-a");
  expect(renderView()).not.toContain('role="alert"');
});
