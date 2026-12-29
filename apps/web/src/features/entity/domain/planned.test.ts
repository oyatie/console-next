// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import type { LegalEntity } from "@console/api/pending";
import { plannedDays, plannedEntity, plannedRegistration, plannedWorkplace } from "./planned";

const state = (effective_from: string, version: number, over: object = {}) => ({ effective_from, version, status: "CONTINUING", name: `v${version}`, ...over });
const days = (r: Parameters<typeof plannedDays>[0]) => plannedDays(r).map((d) => [d.from, d.before.version, d.state.version, d.open]);

test("each planned day gives its last state, the one it follows, and only the last day can be taken back", () => {
  const current = state("2026-01-01", 1);
  expect(days({ current, scheduled: [state("2027-06-01", 4), state("2027-03-01", 2), state("2027-03-01", 3)] })).toEqual([["2027-03-01", 1, 3, false], ["2027-06-01", 3, 4, true]]);
  expect(days({ current, scheduled: [state("2027-03-01", 2, { status: "CLOSED" })] })).toEqual([["2027-03-01", 1, 2, false]]);
  expect(days({ current })).toEqual([]);
  // A record that starts ahead gives its first state twice: there is nothing to go back to.
  expect(days({ current: state("2027-03-01", 1), scheduled: [state("2027-03-01", 1)] })).toEqual([]);
  expect(days({ current: null, scheduled: [state("2027-03-01", 1)] })).toEqual([]);
});

test("the undo sends the planned state whole, against the version read after it was taken back", () => {
  const officer = { role: "CEO", name: "R", appointed_on: null };
  const [current, scheduled] = [state("2026-01-01", 1), [state("2027-03-01", 2, { status: "SUSPENDED", status_since: "2027-03-01" })]];
  const company = { ...state("2027-03-01", 2), representatives: ["R"], directors: [{ ...officer, id: "row" }] };
  const e = {
    id: "e", biz_kind: "CORPORATION", current: { ...state("2026-01-01", 1), representatives: ["R"], directors: [] }, scheduled: [company],
    registrations: [{ id: "r", current: { ...current, business_types: [] }, scheduled: scheduled.map((x) => ({ ...x, business_types: [] })) }],
    workplaces: [{ id: "w", current, scheduled }],
  } as unknown as LegalEntity;
  const sent = { effective_from: "2027-03-01", reason_code: "CHANGE", expected_version: 7 };
  const [r, w] = [e.registrations[0]!, e.workplaces[0]!];
  // The record is read again before the undo is pressed: the plan is no longer in it.
  const gone = { ...w, scheduled: [] };
  expect(plannedWorkplace(e, gone, plannedDays(w)[0]!, 7)).toMatchObject({ ...sent, name: "v2", status: "SUSPENDED", status_since: "2027-03-01" });
  expect(plannedRegistration(e, "r", plannedDays(r)[0]!, 7)).toMatchObject({ ...sent, status: "SUSPENDED", status_since: "2027-03-01", status_until: null });
  expect(plannedEntity(e, plannedDays(e)[0]!, 7)).toMatchObject({ ...sent, name: "v2", directors: [officer] });
  const unseen = { ...plannedDays(e)[0]!, state: { ...company, representatives: null } } as unknown as Parameters<typeof plannedEntity>[1];
  expect(plannedEntity(e, unseen, 7), "a reader who may not see the representatives").toBeNull();
});
