// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { startNotes } from "./present";

beforeAll(() => loadCatalog("en"));

test("every place one press away says who starts there later than their hire date, and who has none", () => {
  type Args = Parameters<typeof startNotes>;
  const people = [{ hire_date: "2024-03-04" }, { hire_date: "2026-12-30" }, { hire_date: null }] as unknown as Args[0];
  const place = (workplaceId: string) => ({ workplaceId, site: workplaceId });
  const places = [undefined, place("Seoul"), place("Busan"), place("Busan"), place("Jeju"), { ...place(""), workplaceId: null }] as Args[1];
  const workplaces = [["Seoul", "2026-12-29"], ["Busan", "2027-01-01"], ["Jeju", null], ["Elsewhere", "2027-01-01"]].map(([id, placement_admits_from]) => ({ id, placement_admits_from }));
  const entities = [{ workplaces }] as unknown as Args[2];
  expect(startNotes(people, places, entities)).toEqual([
    t("unplaced.opensLater", { site: "Seoul", date: fmtDate("2026-12-29"), n: 1 }),
    t("unplaced.opensLater", { site: "Busan", date: fmtDate("2027-01-01"), n: 2 }),
    t("unplaced.noHire", { n: 1 }),
  ]);
  expect(startNotes(people.slice(1, 2), places.slice(0, 2), entities)).toEqual([]);
});
