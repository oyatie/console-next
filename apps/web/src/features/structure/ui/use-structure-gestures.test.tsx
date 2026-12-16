// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import type { OrgStructureNode } from "@console/api/pending";
import { loadCatalog } from "@console/i18n";
import { todayKst } from "../../../lib/pure/today";
import { buildStructure } from "../domain/model";
import { useChartState, type ChartState } from "./use-chart-state";
import type { Commands } from "./use-structure-commands";
import { useStructureGestures } from "./use-structure-gestures";

vi.mock("@tanstack/react-router", () => ({ useNavigate: () => vi.fn(), getRouteApi: () => ({ useNavigate: () => vi.fn() }) }));
beforeAll(() => loadCatalog("en"), 60_000);

const n = (kind: OrgStructureNode["kind"], id: string, children: OrgStructureNode[] = []): OrgStructureNode => ({ kind, id, name: id, headcount: 0, direct_headcount: 0, dispatched_headcount: 0, chips: [], version: 1, children });
const s = buildStructure({ tenant_name: "T", phase: "SETUP", unplaced: [], entities: [n("LEGAL_ENTITY", "e1", [n("WORKPLACE", "w1", [n("DEPARTMENT", "d1"), n("DEPARTMENT", "d2")])])] });

/** The chart's state and its gestures in setup; `landed` sees the cursor writes the gestures make. */
function chart() {
  const apply = vi.fn();
  const landed = vi.fn();
  let c!: ChartState;
  let g!: ReturnType<typeof useStructureGestures>;
  function Probe() {
    c = useChartState(s, undefined, () => undefined, new Set(), () => undefined);
    g = useStructureGestures(s, { ...c, setCursor: landed }, { apply, readOnly: false } as unknown as Commands, { move: vi.fn(), remove: vi.fn(), onFocus: vi.fn() });
    return null;
  }
  renderToStaticMarkup(<Probe />);
  const cleared = vi.fn();
  const send = () => g.create("w1", "d3", { effectiveDate: todayKst(), reason: "", submit: true }, cleared);
  const save = () => (apply.mock.calls[0]![0] as { onDone: (ids: string[]) => void }).onDone(["d3"]);
  return { c, landed, cleared, send, save };
}

test("a department saved with the cursor where it was puts the cursor on the new box", () => {
  const { landed, cleared, send, save } = chart();
  send();
  save();
  expect(cleared).toHaveBeenCalledOnce();
  expect(landed).toHaveBeenCalledWith("d3");
});

test.each([
  ["another box found or chosen", "d1"],
  ["the box the cursor was already on, chosen again", "tenant"],
])("a department saved after the cursor has moved (%s) leaves it where it was put", (_, to) => {
  const { c, landed, cleared, send, save } = chart();
  send();
  // The person moves on before the save lands (its re-reads can take a while): a find, or a press on a box.
  c.setCursor(to);
  save();
  expect(cleared).toHaveBeenCalledOnce();
  expect(landed).not.toHaveBeenCalled();
});
