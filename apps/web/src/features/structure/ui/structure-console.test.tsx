// SPDX-License-Identifier: LicenseRef-Proprietary
import { createRef, type ComponentProps, type ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { ApiError } from "../../../reference/authz/api";
import { buildStructure } from "../domain/model";
import type { Commands } from "./use-structure-commands";
import { StructureConsole } from "./structure-console";

vi.mock("@tanstack/react-router", () => ({
  getRouteApi: () => ({ useSearch: () => ({}), useNavigate: () => vi.fn() }),
  useNavigate: () => vi.fn(),
  Link: ({ children }: { children: ReactNode }) => <span>{children}</span>,
}));
vi.mock("@tanstack/react-query", async original => ({ ...await original<object>(), useQuery: () => ({ isPending: true }) }));
vi.mock("./chart-view", () => ({ ChartView: () => <div data-chart /> }));

beforeAll(() => loadCatalog("ko"));

const s = buildStructure({ tenant_name: "Org", phase: "OPERATING", entities: [], unplaced: [] });
s.root.children.push({ id: "entity", kind: "entity", name: "Entity", headcount: 0, chips: [], depth: 1, children: [] });
const diff = { a: "2026-12-01", b: "2026-12-04", structure: { tenant_name: "Org", phase: "OPERATING", entities: [], unplaced: [] }, marks: [], changes: [] } as ComponentProps<typeof StructureConsole>["diff"];
const read = (state: { data?: true; error?: unknown; isPending?: boolean; isPlaceholderData?: boolean; fetchStatus?: "paused" }) => ({ isPending: false, error: null, data: undefined, refetch: vi.fn(), ...state }) as ComponentProps<typeof StructureConsole>["pageRead"];
const render = (pageRead: ComponentProps<typeof StructureConsole>["pageRead"], structure?: typeof s) => renderToStaticMarkup(
  <StructureConsole s={structure} cmd={{ readOnly: true } as Commands} pageRead={pageRead} dates={read({ data: true }) as never} diff={diff} find="" onFind={() => {}}
    commands={createRef()} inline={false} sel={new Set()} onSelect={() => {}} onFocus={() => {}} proposing={false} proposal={null} sheets={null} />,
);
const records = () => `aria-label="${t("asof.changes")}"`;

test("a dated comparison's records show with the chart they follow", () => {
  expect(render(read({ data: true }), s)).toContain(records());
});

test("a dated comparison's records are withheld whenever the chart is: refused, failed, still read or offline before an answer", () => {
  for (const status of [403, 404, 503]) expect(render(read({ error: new ApiError(status, "refused", "refused") })), String(status)).not.toContain(records());
  expect(render(read({ isPending: true }))).not.toContain(records());
  expect(render(read({ fetchStatus: "paused" }))).not.toContain(records());
});

test("a dated comparison's records wait with the next comparison: the last one's placeholder never shows them, as the shell may hold a refusal over it", () => {
  expect(render(read({ data: true, isPlaceholderData: true }), s)).not.toContain(records());
});
