// SPDX-License-Identifier: LicenseRef-Proprietary
import type { MouseEvent } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { todayKst } from "../../../lib/pure/today";
import { readIdentity } from "../../../lib/query";
import { ApiError } from "../../../reference/authz/api";
import type { HeadAppointment } from "../api";
import { addDays } from "../../../ui/date/days";
import { HeadAppointmentsPanel } from "./head-appointments-panel";

const state = vi.hoisted(() => ({
  cursor: 0,
  values: [] as unknown[],
  queries: [] as unknown[],
  heads: [] as HeadAppointment[],
  employees: [{ id: "emp-3", name: "Carol Lee", org_unit_id: "unit-1", org_unit: "Engineering" }],
  mutated: [] as unknown[],
  clicks: new Map<string, () => void>(),
  selectChange: undefined as ((id: string) => void) | undefined,
  personChange: undefined as ((id: string | null) => void) | undefined,
  toggleOn: true,
  canEditOrg: true,
  headsRead: "ready" as "ready" | "pending" | "failed" | "denied",
}));

vi.mock("react", async (original) => {
  const actual = await original<typeof import("react")>();
  return {
    ...actual,
    useState: (initial: unknown) => {
      const slot = state.cursor++;
      if (!(slot in state.values)) {
        state.values[slot] = typeof initial === "function" ? (initial as () => unknown)() : initial;
      }
      return [
        state.values[slot],
        (next: unknown) => {
          state.values[slot] = typeof next === "function" ? (next as (v: unknown) => unknown)(state.values[slot]) : next;
        },
      ];
    },
  };
});

vi.mock("../../../lib/release-toggles", () => ({
  useReleaseToggle: (name: string) => name === "org-head-appointments" && state.toggleOn,
}));

vi.mock("@tanstack/react-query", async (original) => ({
  ...(await original<typeof import("@tanstack/react-query")>()),
  useQuery: (q: Parameters<typeof readIdentity>[0]) => {
    state.queries.push(q);
    if (readIdentity(q).includes("/access/me")) {
      return {
        data: {
          is_ops: false,
          entries: state.canEditOrg
            ? [{ grant_id: "g1", domain: "org", level: "edit", enforcement: "ENFORCED", scope: { kind: "TENANT" } }]
            : [],
        },
        isPending: false,
      };
    }
    if (readIdentity(q).includes("/employees")) {
      return { data: { items: state.employees }, isPending: false };
    }
    const read = { isPending: false, error: null as unknown, fetchStatus: "idle", isPlaceholderData: false, refetch: async () => ({}) };
    if (state.headsRead === "pending") return { ...read, data: undefined, isPending: true, fetchStatus: "fetching" };
    if (state.headsRead === "failed") return { ...read, data: undefined, error: new ApiError(503, "service_unavailable", "") };
    if (state.headsRead === "denied") return { ...read, data: undefined, error: new ApiError(403, "forbidden", "") };
    return { ...read, data: { as_of: "2026-12-09", items: state.heads } };
  },
}));

// The confirm opens in a modal portal in the browser; here it renders in place so its consequence and buttons show.
vi.mock("../../../ui/dialog", () => ({
  Dialog: ({ open, title, children }: { open: boolean; title: string; children: React.ReactNode }) =>
    open ? <div role="dialog" aria-label={title}>{children}</div> : null,
}));

vi.mock("../../../lib/react/command", () => ({
  useCommand: () => ({
    isPending: false,
    error: null,
    mutate: (arg: unknown) => {
      state.mutated.push(arg);
    },
  }),
}));

vi.mock("../../../ui/button/button", async (original) => {
  const actual = await original<typeof import("../../../ui/button/button")>();
  return {
    ...actual,
    Button: (props: Parameters<typeof actual.Button>[0]) => {
      const label = typeof props.children === "string" ? props.children : "";
      if (label && props.onClick) {
        state.clicks.set(label, () => props.onClick?.({} as MouseEvent<HTMLButtonElement>));
      }
      return <actual.Button {...props} />;
    },
  };
});

vi.mock("../../../ui/select/select-field", async (original) => {
  const actual = await original<typeof import("../../../ui/select/select-field")>();
  return {
    ...actual,
    SelectField: (props: Parameters<typeof actual.SelectField>[0]) => {
      if (props.label === t("org.heads.role")) state.selectChange = props.onChange;
      return <actual.SelectField {...props} />;
    },
  };
});

vi.mock("../../../ui/server-picker/server-picker", async (original) => {
  const actual = await original<typeof import("../../../ui/server-picker/server-picker")>();
  return {
    ...actual,
    ServerPicker: (props: Parameters<typeof actual.ServerPicker>[0]) => {
      state.personChange = props.onChange;
      return <actual.ServerPicker {...props} />;
    },
  };
});

const appt = (over: Partial<HeadAppointment>): HeadAppointment => ({
  id: "appt-1",
  target_kind: "ORG_UNIT",
  target_id: "unit-1",
  employee_id: "emp-1",
  employee_name: "Alice Kim",
  head_role: "PRIMARY",
  valid_from: "2026-01-01",
  valid_to: null,
  acting_for_appointment_id: null,
  superseded_by: null,
  note: null,
  created_by: "user-1",
  active: true,
  ...over,
});

function renderPanel(props: Partial<Parameters<typeof HeadAppointmentsPanel>[0]> = {}) {
  state.cursor = 0;
  state.queries = [];
  state.clicks.clear();
  return renderToStaticMarkup(
    <HeadAppointmentsPanel
      targetKind="ORG_UNIT"
      targetId="unit-1"
      memberUnitId="unit-1"
      {...props}
    />,
  );
}

beforeAll(async () => {
  await loadCatalog("ko");
  // A save pressed with gaps moves focus a frame later; with no DOM here the frame runs at once and finds nothing.
  vi.stubGlobal("requestAnimationFrame", (frame: FrameRequestCallback) => (frame(0), 0));
});

beforeEach(() => {
  state.values = [];
  state.queries = [];
  state.heads = [];
  state.mutated = [];
  state.clicks.clear();
  state.selectChange = undefined;
  state.personChange = undefined;
  state.toggleOn = true;
  state.canEditOrg = true;
  state.headsRead = "ready";
});

test("renders nothing when org-head-appointments toggle is off", () => {
  state.toggleOn = false;
  state.heads = [appt({ id: "a-primary", employee_name: "Alice Kim" })];
  expect(renderPanel()).toBe("");
});

test("derives canManage from real Cedar org edit grants via myAccessQuery", () => {
  state.heads = [appt({ id: "a-primary", employee_name: "Alice Kim" })];
  state.canEditOrg = false;
  const deniedUnit = renderPanel({ targetKind: "ORG_UNIT" });
  expect(deniedUnit).not.toContain(t("org.heads.add"));
  expect(deniedUnit).not.toContain(t("org.heads.end"));
  expect(renderPanel({ targetKind: "WORKPLACE", targetId: "wp-1" })).not.toContain(t("org.heads.add"));

  state.canEditOrg = true;
  expect(renderPanel({ targetKind: "ORG_UNIT" })).toContain(t("org.heads.add"));
  expect(renderPanel({ targetKind: "WORKPLACE", targetId: "wp-1" })).toContain(t("org.heads.add"));
});

test("renders active primary, co-head, and acting appointments with role chips and windows", () => {
  state.heads = [
    appt({ id: "a-primary", employee_name: "Alice Kim", head_role: "PRIMARY", valid_from: "2026-01-01", valid_to: null }),
    appt({ id: "a-co", employee_id: "emp-2", employee_name: "Bob Park", head_role: "CO_HEAD", valid_from: "2026-03-01", valid_to: null }),
    appt({ id: "a-acting", employee_id: "emp-3", employee_name: "Carol Lee", head_role: "ACTING", valid_from: "2026-12-01", valid_to: "2026-12-31", note: "Leave cover" }),
  ];

  const html = renderPanel();
  expect(html).toContain(t("org.heads.title"));
  expect(html).toContain("chip--accent");
  expect(html).toContain("chip--info");
  expect(html).toContain("chip--warn");
  expect(html).toContain(t("org.heads.role.PRIMARY"));
  expect(html).toContain(t("org.heads.role.CO_HEAD"));
  expect(html).toContain(t("org.heads.role.ACTING"));
  expect(html).toContain("Alice Kim");
  expect(html).toContain("Bob Park");
  expect(html).toContain("Carol Lee");
  expect(html).toContain("Leave cover");
  expect(html).toContain(t("org.heads.ongoing"));
  expect(html).toContain(t("org.heads.end"));
});

test("read-only mode omits add and end actions while showing empty active message", () => {
  const html = renderPanel({ canManage: false });
  expect(html).toContain(t("org.heads.empty"));
  expect(html).not.toContain(t("org.heads.add"));
  expect(html).not.toContain(t("org.heads.end"));
});

test("opening the add form renders DateRangePicker and requires an end date for acting heads", () => {
  state.heads = [appt({ id: "a-primary", employee_name: "Alice Kim", head_role: "PRIMARY" })];
  renderPanel();
  state.clicks.get(t("org.heads.add"))?.();

  const coHeadForm = renderPanel();
  expect(coHeadForm).toContain(t("org.heads.period"));
  expect(coHeadForm).toContain(t("org.heads.validFrom"));
  expect(coHeadForm).toContain(t("org.heads.validTo"));
  expect(coHeadForm).toContain(t("org.heads.submit"));

  state.selectChange?.("ACTING");
  state.personChange?.("emp-3");
  renderPanel();
  state.clicks.get(t("org.heads.submit"))?.();

  const actingHtml = renderPanel();
  expect(actingHtml).toContain(t("org.heads.actingRequiresEnd"));
  expect(actingHtml).toContain(t("org.heads.actingFor"));
  expect(state.mutated).toHaveLength(0);
});

test("expands collapsible head history and marks superseded appointments", () => {
  state.heads = [
    appt({ id: "a-now", employee_name: "Bob Park", head_role: "PRIMARY", valid_from: "2026-06-01", active: true }),
    appt({ id: "a-old", employee_name: "Alice Kim", head_role: "PRIMARY", valid_from: "2025-01-01", valid_to: "2026-05-31", superseded_by: "a-now", active: false }),
  ];

  const collapsed = renderPanel();
  expect(collapsed).toContain(t("org.heads.historyToggle", { count: 1 }));
  expect(collapsed).not.toContain("Alice Kim");

  state.clicks.get(t("org.heads.historyToggle", { count: 1 }))?.();
  const expanded = renderPanel();
  expect(expanded).toContain('aria-expanded="true"');
  expect(expanded).toContain("Alice Kim");
  expect(expanded).toContain(t("org.heads.superseded"));
});

test("workplace targets query workplace head endpoints and ending triggers end mutation", () => {
  state.heads = [appt({ id: "wp-head-1", target_kind: "WORKPLACE", target_id: "wp-9", employee_name: "Dana Choi" })];

  const html = renderPanel({ targetKind: "WORKPLACE", targetId: "wp-9", memberUnitId: undefined });
  expect(html).toContain("Dana Choi");
  const enabledQuery = state.queries.find((q) => (q as { enabled?: boolean }).enabled !== false && readIdentity(q as Parameters<typeof readIdentity>[0]).includes("/heads"));
  expect(JSON.stringify(enabledQuery)).toContain("/api/v1/workplaces/{workplaceId}/heads");

  // End asks first, stating what ending does; nothing is sent until the confirm.
  state.clicks.get(t("org.heads.end"))?.();
  expect(state.mutated).toEqual([]);
  const confirm = renderPanel({ targetKind: "WORKPLACE", targetId: "wp-9", memberUnitId: undefined });
  expect(confirm).toContain('role="dialog"');
  expect(confirm).toContain("Dana Choi");
  expect(confirm).toContain(t("org.heads.endConfirm.consequence", { name: "Dana Choi", role: t("org.heads.role.PRIMARY"), date: fmtDate(todayKst()) }));
  state.clicks.get(t("org.heads.endConfirm.action"))?.();
  expect(state.mutated).toEqual([state.heads[0]]);
});

test.each(["pending", "failed", "denied"] as const)("a %s heads read is never drawn as an empty list", (read) => {
  state.headsRead = read;
  const html = renderPanel();
  expect(html).not.toContain(t("org.heads.empty"));
  expect(html).not.toContain(t("org.heads.historyToggle", { count: 0 }));
  // Nothing to add against until the current heads are known.
  expect(html).not.toContain(t("org.heads.add"));
  if (read !== "pending") expect(html).toMatch(/role="(alert|status)"/);
});

test("a future-dated appointment is listed as scheduled, apart from history and without End", () => {
  state.heads = [
    appt({ id: "a-now", employee_name: "Bob Park", head_role: "PRIMARY", valid_from: "2026-06-01", active: true }),
    appt({ id: "a-next", employee_id: "emp-4", employee_name: "Erin Seo", head_role: "CO_HEAD", valid_from: addDays(todayKst(), 1), active: false }),
  ];
  const html = renderPanel();
  expect(html).toContain(t("org.heads.scheduled", { count: 1 }));
  expect(html).toContain("Erin Seo");
  expect(html).toContain(t("org.heads.historyToggle", { count: 0 }));
  const scheduled = html.slice(html.indexOf('data-heads="scheduled"'));
  expect(scheduled).toContain("Erin Seo");
  expect(scheduled.slice(0, scheduled.indexOf("</ul>"))).not.toContain(`>${t("org.heads.end")}<`);
  expect(html.match(new RegExp(`>${t("org.heads.end")}<`, "g"))).toHaveLength(1);
});
