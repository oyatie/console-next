// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { EMPLOYMENT_TYPE, label } from "../../../lib/labels";
import { narrowings } from "./roster-narrowed";

beforeAll(() => loadCatalog("ko"));

const nothing = {
  unit: undefined, ids: [], status: "current" as const, review: [], inProbation: false, addressMissing: false, empTypes: new Set<never>(), hired: { from: undefined, to: undefined },
  activeChosung: null, soonDays: 60, setFilter: vi.fn(), setEmpTypes: vi.fn(), setActiveChosung: vi.fn(), places: [{ id: "le:a", name: "Alpha", children: [{ id: "d1", name: "Sales", children: [] }] }],
};

test("the plain list has nothing to remove", () => {
  expect(narrowings(nothing)).toEqual([]);
});

test("each thing that narrows the list is named once and removes only itself", () => {
  const setFilter = vi.fn(), setEmpTypes = vi.fn(), setActiveChosung = vi.fn();
  const chips = narrowings({
    ...nothing, setFilter, setEmpTypes, setActiveChosung,
    unit: "d1", ids: ["p1", "p2"], status: "ON_LEAVE", review: ["register", "failed"], inProbation: true, addressMissing: true, empTypes: new Set(["REGULAR", "INTERN"] as const),
    hired: { from: "2024-01-01", to: undefined }, activeChosung: "B",
  });
  expect(chips.map(c => c.name)).toEqual([
    "Sales", t("people.narrowed.picked", { count: 2 }), t("roster.status.ON_LEAVE"), t("people.rail.missingAny"), t("roster.review.failed", { days: 60 }),
    t("people.rail.inProbation"), t("people.rail.addressMissing"), label(EMPLOYMENT_TYPE, "REGULAR"), label(EMPLOYMENT_TYPE, "INTERN"),
    t("people.hired.since", { from: "2024-01-01" }), `${t("people.index.label")} B`,
  ]);
  for (const chip of chips) chip.remove();
  expect(setFilter.mock.calls.map(([patch]) => patch)).toEqual([
    { unit: null }, { ids: null }, { status: "current" }, { review: ["failed"] }, { review: ["register"] }, { inProbation: false }, { addressMissing: false }, { hired: {} },
  ]);
  expect([...setEmpTypes.mock.calls[0]![0](new Set(["REGULAR", "INTERN"]))]).toEqual(["INTERN"]);
  expect(setActiveChosung).toHaveBeenCalledWith(null);
});

test("a place the reader cannot name still says what kind of thing narrows the list", () => {
  expect(narrowings({ ...nothing, unit: "gone" }).map(c => c.name)).toEqual([t("people.rail.org")]);
});
