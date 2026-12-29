// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { todayKst } from "../../../lib/pure/today";
import { addDays } from "../../../ui/date/days";
import type { Crew, ScheduleTree } from "../api";
import { dateText, peopleText } from "../present";
import { CrewsView } from "./crews-view";

const read = vi.hoisted(() => ({ crews: [] as unknown[] }));
vi.mock("@tanstack/react-query", async original => ({ ...await original<typeof import("@tanstack/react-query")>(), useQuery: () => ({ isPending: false, isSuccess: true, error: null, data: { items: read.crews } }) }));
beforeAll(() => loadCatalog("ko"));

test("somebody who joins the crew later is shown with the day, beside who is in it today", () => {
  const from = addDays(todayKst(), 8);
  const member = (n: number, valid_from: string) => ({ employee_id: `p${n}`, employee_number: `N-${n}`, name: `Person ${n}`, valid_from });
  read.crews = [{ id: "a", workplace_id: "w", workplace_name: "Shop", name: "A", status: "ACTIVE", members: [member(1, "2026-01-01"), member(2, addDays(from, 1)), member(3, from)] }] satisfies Crew[];
  const html = renderToStaticMarkup(<CrewsView consoleMode tree={{ nodes: [] } as unknown as ScheduleTree} onAssign={() => {}} onDone={() => {}} />);
  expect(html).toContain(`>${peopleText(1)}<br/>${t("attendanceCrews.crews.joining", { count: 2, from: dateText(from) })}<`);
});
