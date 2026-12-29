// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import type { ComponentProps, ReactNode } from "react";
import { loadCatalog, t } from "@console/i18n";
import { fmtDay } from "../present";
import { GroupBlocked } from "./group-transfer-fields";
import { LifecycleRefusal } from "./lifecycle-refusal";
import { RehireSheet } from "./register-rehire";
import { UnplacedRefused } from "./unplaced-refused";

const state = vi.hoisted(() => ({ code: "workplace_not_open_on_date", wide: true }));

vi.mock("./use-can-place", () => ({ useCanPlace: () => state.wide }));

vi.mock("@tanstack/react-query", () => ({ useQuery: () => ({ data: { items: [], entities: [] } }), useQueries: () => [] }));
vi.mock("@tanstack/react-router", () => ({ Link: ({ children, to }: { children: ReactNode; to: string }) => <span data-to={to}>{children}</span> }));
vi.mock("../../../lib/react/command", async (original) => ({ ...await original<typeof import("../../../lib/react/command")>(), useCommand: () => ({ error: new ApiError(422, state.code, "") }) }));
vi.mock("../../../ui/composer/composer", () => ({ Composer: ({ notice, children }: { notice: ReactNode; children: ReactNode }) => <>{notice}{children}</> }));
let ApiError: typeof import("@console/api").ApiError;
beforeAll(async () => { ({ ApiError } = await vi.importActual<typeof import("@console/api")>("@console/api")); await loadCatalog("ko"); });

test("a pre-opening transfer offers a valid date or another workplace", () => {
  const props = { error: new ApiError(422, "workplace_not_open_on_date", ""), kind: "TRANSFER", onLeave: false, target: "본사", onCancelEvent: vi.fn(), onClose: vi.fn(), onFocusTarget: vi.fn() };
  const html = renderToStaticMarkup(<LifecycleRefusal {...props} />);
  expect(html).toContain("개설일 이후 날짜를 선택하거나 다른 사업장을 선택하십시오");
  expect(html).not.toContain("명부 가져오기");
});

test.each(["placement_in_closed_payroll", "assignment_after_move"] as const)("taking a first placement back is refused with what to do (%s)", (code) => {
  const props = { error: new ApiError(409, code, "a payroll month is closed"), kind: "RESCIND", onLeave: false, target: "본사", onCancelEvent: vi.fn(), onClose: vi.fn(), onFocusTarget: vi.fn() };
  const html = renderToStaticMarkup(<LifecycleRefusal {...props} />);
  expect(html).toContain(t(`people.refusal.${code}`));
  expect(html).not.toContain("a payroll month is closed");
  expect(html.includes('data-to="/people/period-locks"')).toBe(code === "placement_in_closed_payroll");
});

const transfer = (code: string, named: object[] = []) => renderToStaticMarkup(<LifecycleRefusal error={new ApiError(409, code, "", [], undefined, true, named as never)} kind="TRANSFER" onLeave={false} target="" onCancelEvent={vi.fn()} onClose={vi.fn()} onFocusTarget={vi.fn()} />);

test("a transfer of somebody without a legal entity leads to their placement", () => {
  const html = transfer("employee_unassigned");
  expect(html).toContain(t("groupTransfer.refused.employee_unassigned"));
  expect(html).toContain('data-to="/people/unplaced"');
  expect(html).not.toContain(t("people.lifecycle.action.GROUP_TRANSFER"));
});

test("whoever may not open the unplaced people is told who places them", () => {
  state.wide = false;
  const shown = [transfer("employee_unassigned"), renderToStaticMarkup(<GroupBlocked targets={{ kind: "unplaced" }} onTransfer={vi.fn()} />)];
  state.wide = true;
  for (const html of shown) {
    expect(html).not.toContain('data-to="/people/unplaced"');
    expect(html).toContain('data-to="/account"');
    expect(html).toContain(t("people.placement.who"));
  }
});

test("a transfer before the placement starts names its first day", () => {
  const html = transfer("effective_date_before_placement", [{ field: "effective_date", placed_from: "2027-01-05" }]);
  expect(html).toContain(t("people.placement.early.why", { date: fmtDay("2027-01-05") }));
});

test.each(["lifecycle_noop", "effective_date_before_placement"])("a refused placement says why and where to look (%s)", (code) => {
  const held = { refused: [{ person: { id: "person", name: "" }, code, message: "" }], rest: [] } as unknown as ComponentProps<typeof UnplacedRefused>["held"];
  const html = renderToStaticMarkup(<UnplacedRefused held={held} place="" pending={false} onRest={() => {}} onCancel={() => {}} />);
  expect(html).toContain(t(`unplaced.why.${code}` as Parameters<typeof t>[0]));
  expect(html).not.toContain(t("bulkGrid.rowRefused"));
});

test("a refused placement offers a valid date or another workplace", () => {
  const held = { refused: [{ person: { id: "person", name: "경계직원" }, code: "workplace_not_open_on_date", message: "" }], rest: [], target: { unitId: "unit", entityId: null, workplaceId: null } } as unknown as ComponentProps<typeof UnplacedRefused>["held"];
  const html = renderToStaticMarkup(<UnplacedRefused held={held} place="본사" pending={false} onRest={() => {}} onCancel={() => {}} />);
  expect(html).toContain("개설일 이후 날짜를 선택하거나 다른 사업장을 선택하십시오");
  expect(html).not.toContain("명부 가져오기");
});

test("a refused rehire offers a valid date or another workplace", () => {
  state.code = "workplace_not_open_on_date";
  const d = { employee: { id: "person", name: "경계직원", exit_date: "2026-10-31" }, employment: {} } as ComponentProps<typeof RehireSheet>["d"];
  const html = renderToStaticMarkup(<RehireSheet d={d} onClose={() => {}} onDone={() => {}} />);
  expect(html).toContain("개설일 이후 날짜를 선택하거나 다른 사업장을 선택하십시오");
  expect(html).not.toContain("명부 가져오기");
});

test("the previous period ends on the last working day and rehire starts on retirement day", () => {
  state.code = "rehire_date_not_after_exit";
  const d = { employee: { id: "person", name: "경계직원", hire_date: "2020-01-02", exit_date: "2026-10-31" }, employment: {} } as ComponentProps<typeof RehireSheet>["d"];
  const html = renderToStaticMarkup(<RehireSheet d={d} onClose={() => {}} onDone={() => {}} />);
  expect(html).toContain("퇴직일 2026. 11. 01.부터");
  expect(html).toContain("2020. 01. 02. ~ 2026. 10. 31.");
  expect(html).not.toContain("2020. 01. 02. ~ 2026. 11. 01.");
  expect(html).not.toContain("2026-10-31");
});
