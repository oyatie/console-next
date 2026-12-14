// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { ImportCrews as Crews } from "../domain/contract";
import { ImportCrews } from "./import-crews";

const state = vi.hoisted(() => ({ preview: undefined as unknown, options: {} as { run?: (input: undefined, key: string) => unknown; onSuccess?: (r: unknown) => void }, calls: [] as unknown[][] }));
vi.mock("@tanstack/react-query", () => ({ useQuery: () => ({ data: state.preview }) }));
vi.mock("../../../lib/react/command", () => ({ useCommand: (options: typeof state.options) => {
  state.options = options;
  return { isPending: false, error: null, mutate: vi.fn() };
} }));
vi.mock("../api", () => ({ crewsQuery: () => ({}), assignCrews: (...args: unknown[]) => state.calls.push(args) }));
beforeAll(() => loadCatalog("en"));
beforeEach(() => { state.calls = []; });

const SITE = "00000000-0000-4000-8000-000000000001";
const PERSON = "00000000-0000-4000-8000-000000000002";
const preview: Crews = {
  run_id: "00000000-0000-4000-8000-000000000003",
  applied: false,
  crews: [
    { workplace_id: SITE, workplace_name: "Synthetic Site", name: "Day Crew", crew_id: null, created: true, joined: 2, unchanged: 0, held: [] },
    { workplace_id: SITE, workplace_name: "Synthetic Site", name: "Night Crew", crew_id: SITE, created: false, joined: 0, unchanged: 1, held: [{ employee_id: PERSON, name: "Casey Moore", reason: "crew_membership_overlap" }] },
  ],
  held: [],
};

test("the preview lists each crew, the crew to make and who is held, and the confirmation sends the run's command", () => {
  state.preview = preview;
  const html = renderToStaticMarkup(<ImportCrews runId={preview.run_id} />);
  expect(html).toContain(t("importReview.crews.crew", { name: "Day Crew", workplace: "Synthetic Site", joined: 2, unchanged: 0 }));
  expect(html).toContain(t("importReview.crews.toMake"));
  expect(html).toContain(`Casey Moore · ${t("importReview.crews.reason.crew_membership_overlap")}`);
  expect(html).toContain(t("importReview.crews.assign", { count: 2 }));
  state.options.run!(undefined, "key-1");
  expect(state.calls).toEqual([[preview.run_id, "key-1"]]);
});

test("nothing shows when the file names no crew", () => {
  state.preview = { ...preview, crews: [], held: [] };
  expect(renderToStaticMarkup(<ImportCrews runId={preview.run_id} />)).toBe("");
});
