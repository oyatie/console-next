// SPDX-License-Identifier: LicenseRef-Proprietary
import type { MouseEvent } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { readIdentity } from "../../../lib/query";
import { ApiError } from "../../../reference/authz/api";
import type { HeadAppointment } from "../api";
import { HeadAppointmentsPanel } from "./head-appointments-panel";

// What follows an appoint or an end command: the server's refusals in the panel's words, and where focus goes after success.
const state = vi.hoisted(() => ({
  cursor: 0,
  values: [] as unknown[],
  heads: [] as HeadAppointment[],
  clicks: new Map<string, () => void>(),
  // useCommand calls in render order: the appoint command, then the end command.
  commandCursor: 0,
  commands: [] as { onSuccess?: () => void; run?: (input: HeadAppointment, key: string) => Promise<unknown> }[],
  ended: [] as unknown[][],
  commandErrors: [] as unknown[],
  focused: [] as string[],
}));

vi.mock("react", async (original) => {
  const actual = await original<typeof import("react")>();
  return {
    ...actual,
    useState: (initial: unknown) => {
      const slot = state.cursor++;
      if (!(slot in state.values)) state.values[slot] = typeof initial === "function" ? (initial as () => unknown)() : initial;
      return [state.values[slot], (next: unknown) => {
        state.values[slot] = typeof next === "function" ? (next as (v: unknown) => unknown)(state.values[slot]) : next;
      }];
    },
  };
});

vi.mock("../../../lib/release-toggles", () => ({ useReleaseToggle: (name: string) => name === "org-head-appointments" }));

vi.mock("@tanstack/react-query", async (original) => ({
  ...(await original<typeof import("@tanstack/react-query")>()),
  useQuery: (q: Parameters<typeof readIdentity>[0]) => {
    if (readIdentity(q).includes("/employees")) return { data: { items: [] }, isPending: false };
    return { isPending: false, error: null, fetchStatus: "idle", isPlaceholderData: false, refetch: async () => ({}), data: { as_of: "2026-12-09", items: state.heads } };
  },
}));

// The confirm opens in a modal portal in the browser; here it renders in place.
vi.mock("../../../ui/dialog", () => ({
  Dialog: ({ open, title, children }: { open: boolean; title: string; children: React.ReactNode }) =>
    open ? <div role="dialog" aria-label={title}>{children}</div> : null,
}));

vi.mock("../../../lib/react/command", async (original) => ({
  ...(await original<typeof import("../../../lib/react/command")>()),
  useCommand: (opts: { onSuccess?: () => void }) => {
    const slot = state.commandCursor++;
    state.commands[slot] = opts;
    return { isPending: false, error: state.commandErrors[slot] ?? null, mutate: () => undefined };
  },
}));

vi.mock("../api", async (original) => ({
  ...(await original<typeof import("../api")>()),
  endOrgHeadAppointment: (...args: unknown[]) => {
    state.ended.push(args);
    return Promise.resolve({});
  },
}));

vi.mock("../../../lib/react/announce", async (original) => ({
  ...(await original<typeof import("../../../lib/react/announce")>()),
  focusSoon: (...ids: string[]) => {
    state.focused.push(...ids);
    return () => undefined;
  },
}));

vi.mock("../../../ui/button/button", async (original) => {
  const actual = await original<typeof import("../../../ui/button/button")>();
  return {
    ...actual,
    Button: (props: Parameters<typeof actual.Button>[0]) => {
      if (typeof props.children === "string" && props.onClick) state.clicks.set(props.children, () => props.onClick?.({} as MouseEvent<HTMLButtonElement>));
      return <actual.Button {...props} />;
    },
  };
});

const appt = (over: Partial<HeadAppointment> = {}): HeadAppointment => ({
  id: "appt-1", target_kind: "ORG_UNIT", target_id: "unit-1", employee_id: "emp-1", employee_name: "Alice Kim",
  head_role: "PRIMARY", valid_from: "2026-01-01", valid_to: null, acting_for_appointment_id: null, superseded_by: null,
  note: null, created_by: "user-1", active: true, ...over,
});

function renderPanel(props: Partial<Parameters<typeof HeadAppointmentsPanel>[0]> = {}) {
  state.cursor = 0;
  state.commandCursor = 0;
  state.clicks.clear();
  return renderToStaticMarkup(<HeadAppointmentsPanel targetKind="ORG_UNIT" targetId="unit-1" memberUnitId="unit-1" canManage {...props} />);
}

const fieldRefusal = (field: string, code: string) =>
  new ApiError(422, "validation", "", [], undefined, true, [], { errors: [{ field, code }] });
const headingId = (html: string) => html.match(new RegExp(`<h3 id="([^"]+)"[^>]*>${t("org.heads.title")}<`))?.[1];

beforeAll(async () => {
  await loadCatalog("ko");
});

beforeEach(() => {
  state.values = [];
  state.heads = [appt()];
  state.commands = [];
  state.commandErrors = [];
  state.focused = [];
  state.ended = [];
});

test.each([
  ["employee_id", "head_unavailable", "org.heads.refused.head_unavailable"],
  ["valid_to", "valid_to_before_valid_from", "org.heads.refused.valid_to_before_valid_from"],
  ["acting_for_appointment_id", "appointment_not_found", "org.heads.refused.appointment_not_found"],
  ["acting_for_appointment_id", "only_for_acting_head", "org.heads.refused.only_for_acting_head"],
] as const)("an appointment refused on %s for %s says why in the panel's words and links that field", (field, code, words) => {
  renderPanel();
  state.clicks.get(t("org.heads.add"))?.();
  state.commandErrors[0] = fieldRefusal(field, code);
  const html = renderPanel();
  expect(html).toContain(t(words));
  expect(html).not.toContain(t("common.failed.code.validation"));
  expect(html).toContain(`href="#${field}"`);
});

test("appointing on a closed workplace is refused in the panel's words", () => {
  state.commandErrors[0] = new ApiError(409, "workplace_closed", "");
  expect(renderPanel({ targetKind: "WORKPLACE", targetId: "wp-9" })).toContain(t("org.heads.refused.workplace_closed"));
});

test("ending an appointment that is already gone is refused in the panel's words", () => {
  renderPanel();
  state.clicks.get(t("org.heads.end"))?.();
  state.commandErrors[1] = new ApiError(404, "head_appointment_not_found", "");
  const confirm = renderPanel();
  expect(confirm).toContain('role="dialog"');
  expect(confirm).toContain(t("org.heads.refused.head_appointment_not_found"));
});

test("after an appointment is saved, focus goes to the panel heading instead of the page", () => {
  renderPanel();
  state.clicks.get(t("org.heads.add"))?.();
  expect(renderPanel()).toContain(t("org.heads.submit"));

  state.commands[0]?.onSuccess?.();
  const after = renderPanel();
  expect(after).not.toContain(t("org.heads.submit"));
  expect(headingId(after)).toBeDefined();
  expect(state.focused).toEqual([headingId(after)]);
});

test("after a head appointment is ended, focus goes to the panel heading instead of the page", () => {
  renderPanel();
  state.clicks.get(t("org.heads.end"))?.();
  expect(renderPanel()).toContain('role="dialog"');

  state.commands[1]?.onSuccess?.();
  state.heads = [];
  const after = renderPanel();
  expect(after).not.toContain('role="dialog"');
  expect(headingId(after)).toBeDefined();
  expect(state.focused).toEqual([headingId(after)]);
});

test("a head scheduled by mistake is withdrawn before it starts, and history says so", async () => {
  const later = appt({ id: "appt-9", valid_from: "2999-01-01", active: false });
  state.heads = [later];
  renderPanel();
  state.clicks.get(t("org.heads.withdraw"))?.();
  const confirm = renderPanel();
  expect(confirm).toContain(t("org.heads.withdrawConfirm.title"));
  expect(confirm).toContain(t("org.heads.withdrawConfirm.action"));
  await state.commands[1]?.run?.(later, "key-1");
  // No end date: the server withdraws an appointment that has not started.
  expect(state.ended).toEqual([["key-1", "appt-9", {}]]);

  state.values = [];
  state.heads = [{ ...later, valid_to: later.valid_from, superseded_by: later.id }];
  renderPanel();
  state.clicks.get(t("org.heads.historyToggle", { count: 1 }))?.();
  const history = renderPanel();
  expect(history).not.toContain(t("org.heads.withdraw") + "<");
  expect(history).toContain(t("org.heads.withdrawn"));
  expect(history).not.toContain(t("org.heads.superseded"));
});
