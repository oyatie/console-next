// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { ALL_MATCHING, NO_SELECTION, type Selection } from "../../../ui/long-table/selection";
import { RosterExport } from "./roster-export";
import { RosterExportDialog } from "./roster-export-dialog";

const state = vi.hoisted(() => ({ cursor: 0, layout: "directory", last: null as string | null, submit: undefined as undefined | (() => void), navigate: vi.fn(), mutate: vi.fn(), manage: true }));
vi.mock("react", async original => ({ ...await original<typeof import("react")>(), useState: (initial: unknown) => {
  const n = state.cursor++;
  return [n === 0 ? state.layout : typeof initial === "function" ? initial() : initial, vi.fn()];
} }));
vi.mock("@tanstack/react-query", async original => ({ ...await original<typeof import("@tanstack/react-query")>(), useQuery: () => ({ data: { items: [{ id: "f1", label: "Locker", value_type: "TEXT", active: true }] } }) }));
vi.mock("../../../lib/release-toggles", () => ({ useReleaseToggle: () => true }));
vi.mock("../../../reference/directory/domain/export", async original => ({ ...await original<typeof import("../../../reference/directory/domain/export")>(), lastPurpose: () => state.last }));
vi.mock("@tanstack/react-router", () => ({ useNavigate: () => state.navigate }));
vi.mock("../../../reference/authz/ui/use-can", () => ({ useCan: () => () => state.manage }));
vi.mock("../../../lib/react/command", () => ({ useCommand: () => ({ mutate: state.mutate, reset: vi.fn(), isPending: false }) }));
vi.mock("../../../ui/dialog", () => ({ Dialog: ({ children }: { children: ReactNode }) => <div>{children}</div> }));
vi.mock("../../../ui/button/button", async original => ({ ...await original<typeof import("../../../ui/button/button")>(), Form: ({ children, onSubmit }: { children: ReactNode; onSubmit: () => void }) => { state.submit = onSubmit; return <div>{children}</div>; } }));
beforeAll(() => loadCatalog("ko"));
beforeEach(() => { state.cursor = 0; state.layout = "directory"; state.last = null; state.manage = true; state.navigate.mockClear(); state.mutate.mockClear(); });
const render = (query = {}, sel: Selection = NO_SELECTION) => renderToStaticMarkup(<RosterExportDialog query={query} total={2054} sel={sel} shown={["entity", "hired"]} exited={false} close={() => {}} />);

/** The columns ticked in the dialog. */
const ticked = (html: string) => [...html.matchAll(/<input type="checkbox"([^>]*)\/><span><bdi>([^<]*)/g)].filter((m) => m[1]!.includes("checked")).map((m) => m[2]);

test("the staff list is chosen beforehand, with the columns on screen and the fields the company added", () => {
  const html = render();
  expect(html).toContain("근로자 명부");
  expect(ticked(html)).toEqual([t("import.target.company"), t("import.target.hire_date"), "Locker"]);
});
test("the ticked people are chosen beforehand, the whole list stays one choice away", () => {
  expect(render()).not.toContain(t("roster.export.whom"));
  state.cursor = 0;
  const html = render({}, { kind: "ids", ids: new Set(["a", "b", "c"]) });
  expect(html).toContain(t("roster.export.ticked", { count: 3 }));
  expect(html).toContain(t("roster.export.list", { count: 2054 }));
  state.cursor = 0;
  expect(render({}, ALL_MATCHING)).toContain(t("roster.export.ticked", { count: 2054 }));
});
test("more ticked people than one download names leave the whole list, with the reason", () => {
  const html = render({}, { kind: "ids", ids: new Set(Array.from({ length: 201 }, (_, n) => String(n))) });
  expect(html).toContain(t("roster.export.mostNamed", { count: 200 }));
  expect(html).toContain(`>${t("roster.export.commit", { count: 2054 })}<`);
});
test("nothing is offered for download before the list is counted", () => {
  const button = (total?: number) => renderToStaticMarkup(<RosterExport query={{}} total={total} sel={NO_SELECTION} shown={[]} exited={false} />);
  expect(button()).toContain("disabled");
  expect(button(2)).not.toContain("disabled");
});
test("the purpose given last is taken again without a question", () => {
  state.last = "AUDIT_RESPONSE";
  render();
  state.submit!();
  expect(state.mutate).toHaveBeenCalledOnce();
});
test("the register opens under filings at the list's workplace, without downloading directory rows", () => {
  state.layout = "register";
  const html = render({ workplace_id: "site-1" });
  expect(html).not.toContain("내려받는 용도");
  state.submit!();
  expect(state.mutate).not.toHaveBeenCalled();
  expect(state.navigate).toHaveBeenCalledWith({ to: "/statutory", search: { tab: "register", site: "site-1" } });
});
test("a reader who may not open the register is offered the directory alone", () => {
  state.manage = false;
  const html = render();
  expect(html).not.toContain(t("roster.head.register"));
  expect(html).not.toContain(t("import.target.birth_date"));
  expect(html).toContain(t("roster.export.purpose.AUTHORITY_SUBMISSION"));
});
test("the first download asks for its purpose before anything is read", () => {
  expect(render()).toContain("내려받는 용도");
  state.submit!();
  expect(state.mutate).not.toHaveBeenCalled();
});
