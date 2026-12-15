// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { loadCatalog } from "@console/i18n";
import type { Node } from "../domain/structure";
import { DeptNameInline } from "./dept-name-inline";

const seen = vi.hoisted(() => ({ nav: vi.fn(), onSuccess: undefined as undefined | ((out: unknown, vars: { name: string }) => void) }));
vi.mock("@tanstack/react-router", () => ({ useNavigate: () => seen.nav, useSearch: () => ({}) }));
vi.mock("@tanstack/react-query", () => ({ useQuery: () => ({}) }));
vi.mock("../../../lib/react/command", () => ({ useCommand: (o: { onSuccess: typeof seen.onSuccess }) => { seen.onSuccess = o.onSuccess; return { isPending: false, error: null, mutate: vi.fn() }; } }));
vi.mock("./use-change-note", () => ({ noteChange: vi.fn() }));

beforeAll(() => loadCatalog("ko"));
beforeEach(() => { seen.nav.mockReset(); seen.onSuccess = undefined; });

const node = (id: string): Node => ({ id, name: id, kind: "DEPARTMENT", children: [], headcount: 0, direct_headcount: 0, dispatched_headcount: 0, chips: [] });
const applied = { id: "change", code: "OC-1", status: "APPLIED", sent: "sent", select: "created" };

// org-19: an add applied after go-live leaves the user on the chart with the department the server created selected.
test("an add applied after go-live selects the department the server created", () => {
  const done = vi.fn();
  renderToStaticMarkup(<DeptNameInline parent={node("parent")} setup={false} onDone={done} />);
  seen.onSuccess!(applied, { name: "Purchasing" });
  expect(seen.nav).toHaveBeenCalledTimes(1);
  const { to, search } = seen.nav.mock.calls[0]![0] as { to: string; search: (q: object) => object };
  expect([to, search({ view: "chart", act: "x" })]).toEqual(["/org", { view: "chart", sel: "created", act: undefined }]);
  expect(done).not.toHaveBeenCalled();
});

test("a rename applied after go-live still closes its field", () => {
  const done = vi.fn();
  renderToStaticMarkup(<DeptNameInline parent={node("parent")} unit={node("unit")} setup={false} onDone={done} />);
  seen.onSuccess!({ ...applied, select: "unit" }, { name: "Renamed" });
  expect(done).toHaveBeenCalledTimes(1);
});
