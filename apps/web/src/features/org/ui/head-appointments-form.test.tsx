// SPDX-License-Identifier: LicenseRef-Proprietary
import type { MouseEvent } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { HeadAppointmentForm } from "./head-appointments-form";

const clicks = vi.hoisted(() => new Map<string, () => void>());

vi.mock("../../../ui/button/button", async (original) => {
  const actual = await original<typeof import("../../../ui/button/button")>();
  return {
    ...actual,
    Button: (props: Parameters<typeof actual.Button>[0]) => {
      if (typeof props.children === "string" && props.onClick) clicks.set(props.children, () => props.onClick?.({} as MouseEvent<HTMLButtonElement>));
      return <actual.Button {...props} />;
    },
  };
});

type Props = Parameters<typeof HeadAppointmentForm>[0];

function form(over: Partial<Props> = {}) {
  clicks.clear();
  const props: Props = {
    id: "heads-form", role: "CO_HEAD", onRoleChange: () => {}, roleOptions: [], query: "", onQueryChange: () => {},
    personOptions: [], employeeId: null, onEmployeeChange: () => {}, peopleLoading: false,
    range: { start: "2026-12-11", end: "" }, onRangeChange: () => {}, onRangeInvalid: () => {}, today: "2026-12-11",
    actingMissingEnd: false, submittedAttempt: false, actingTargetOptions: [], actingForId: null, onActingForChange: () => {},
    memo: "", onMemoChange: () => {}, canSubmit: false, pending: false, onSubmit: () => {}, onCancel: () => {},
    ...over,
  };
  return renderToStaticMarkup(<HeadAppointmentForm {...props} />);
}

const saveAttributes = (html: string) => html.match(new RegExp(`<button([^>]*)>${t("org.heads.submit")}</button>`))?.[1];

beforeAll(async () => {
  await loadCatalog("ko");
  // A press with gaps moves focus a frame later; with no DOM here the frame runs at once and finds nothing.
  vi.stubGlobal("requestAnimationFrame", (frame: FrameRequestCallback) => (frame(0), 0));
});

test("the save stays pressable while the form has gaps, and a press still reaches the panel", () => {
  const onSubmit = vi.fn();
  const save = saveAttributes(form({ onSubmit }));
  expect(save).toContain('aria-disabled="true"');
  expect(save).not.toMatch(/\sdisabled=""/);
  clicks.get(t("org.heads.submit"))?.();
  expect(onSubmit).toHaveBeenCalledOnce();
  expect(saveAttributes(form({ employeeId: "emp-3", canSubmit: true }))).not.toContain("aria-disabled");
});

test("a pressed save names each gap at its field, and nothing shows before the press", () => {
  const gaps = { employeeId: null, range: { start: "", end: "" } };
  const before = form(gaps);
  expect(before).not.toContain(t("org.heads.personRequired"));
  expect(before).not.toContain(t("org.heads.startRequired"));

  const pressed = form({ ...gaps, submittedAttempt: true });
  expect(pressed).toContain(t("org.heads.personRequired"));
  expect(pressed).toContain(t("org.heads.startRequired"));

  const acting = form({ role: "ACTING", employeeId: "emp-3", actingMissingEnd: true, submittedAttempt: true });
  expect(acting).toContain(t("org.heads.actingRequiresEnd"));
  expect(acting).not.toContain(t("org.heads.personRequired"));
});

test("each field the server can refuse is a target for the error summary inside this form", () => {
  const html = form({ role: "ACTING", actingTargetOptions: [{ id: "appt-1", label: "Alice Kim (Primary)" }] });
  expect(html).toContain('id="heads-form"');
  for (const field of ["employee_id", "valid_to", "acting_for_appointment_id"]) expect(html).toContain(`data-field="${field}"`);
});
