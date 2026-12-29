// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { ImportCrews as Crews } from "../domain/contract";
import { ApiError } from "../api";
import { ImportCrews } from "./import-crews";

const state = vi.hoisted(() => ({ preview: undefined as unknown, error: null as unknown, options: {} as { run?: (input: undefined, key: string) => unknown; onSuccess?: (r: unknown) => void }, calls: [] as unknown[][] }));
// The read as TanStack hands it over: pending while it has neither an answer nor a failure.
vi.mock("@tanstack/react-query", () => ({
  useQuery: () => ({ data: state.preview, error: state.error, isPending: state.preview === undefined && !state.error, fetchStatus: "idle", refetch: () => undefined }),
}));
vi.mock("../../../lib/react/command", async (actual) => ({ ...(await actual<object>()), useCommand: (options: typeof state.options) => {
  state.options = options;
  return { isPending: false, error: null, mutate: vi.fn() };
} }));
vi.mock("../api", async (actual) => ({ ...(await actual<object>()), crewsQuery: () => ({}), assignCrews: (...args: unknown[]) => state.calls.push(args) }));
beforeAll(() => loadCatalog("en"));
beforeEach(() => { state.calls = []; state.error = null; });

const SITE = "00000000-0000-4000-8000-000000000001";
const PERSON = "00000000-0000-4000-8000-000000000002";
const preview: Crews = {
  run_id: "00000000-0000-4000-8000-000000000003",
  applied: false,
  crews: [
    { workplace_id: SITE, workplace_name: "Synthetic Site", name: "Day Crew", crew_id: null, created: true, joined: 2, unchanged: 0, held: [] },
    { workplace_id: SITE, workplace_name: "Synthetic Site", name: "Night Crew", crew_id: SITE, created: false, joined: 0, unchanged: 1, held: [{ employee_id: PERSON, name: "Casey Moore", reason: "crew_membership_overlap" }, { employee_id: SITE, name: "Avery Stone", reason: "schedule_month_closed" }] },
  ],
  held: [],
};

test("the preview lists each crew, the crew to make and who is held, and the confirmation sends the run's command", () => {
  state.preview = preview;
  const html = renderToStaticMarkup(<ImportCrews runId={preview.run_id} />);
  for (const k of ["crew", "workplace", "joining", "unchanged", "action"] as const) expect(html).toContain(t(`importReview.crews.col.${k}`));
  expect(html).toMatch(new RegExp(`<td[^>]*>Day Crew</td><td[^>]*>Synthetic Site</td><td[^>]*>2</td><td[^>]*>0</td><td[^>]*>${t("importReview.crews.toMake")}</td>`));
  expect(html).toContain(`<caption class="sr-only">${t("importReview.crews.heldList")}</caption>`);
  expect(html).toMatch(new RegExp(`<td[^>]*>Casey Moore</td><td[^>]*>${t("importReview.crews.reason.crew_membership_overlap")}</td>`));
  expect(html).toMatch(new RegExp(`<td[^>]*>Avery Stone</td><td[^>]*>${t("importReview.crews.reason.schedule_month_closed")}</td>`));
  expect(html).not.toContain("<li");
  expect(html).toContain(t("importReview.crews.assign", { count: 2 }));
  state.options.run!(undefined, "key-1");
  expect(state.calls).toEqual([[preview.run_id, "key-1"]]);
});

test("one's own line alone is named as left to somebody else, with nothing to press and no count of zero crews", () => {
  state.preview = { ...preview, crews: [], held: [{ employee_id: PERSON, name: "Casey Moore", reason: "own_record" }] };
  const html = renderToStaticMarkup(<ImportCrews runId={preview.run_id} />);
  expect(html).toMatch(new RegExp(`<td[^>]*>Casey Moore</td><td[^>]*>${t("importChanges.ownRecord")}</td>`));
  expect(html).not.toContain("<button");
  expect(html).not.toContain(t("importReview.crews.title", { count: 0 }));
  expect(html).toContain(t("importReview.crews.list"));
});

test("nothing shows when the file names no crew", () => {
  state.preview = { ...preview, crews: [], held: [] };
  expect(renderToStaticMarkup(<ImportCrews runId={preview.run_id} />)).toBe("");
});

test("an importer who cannot assign crews is told why instead of the card going missing", () => {
  state.preview = undefined;
  state.error = new ApiError(403, "forbidden", "crew assignment is not granted");
  const html = renderToStaticMarkup(<ImportCrews runId={preview.run_id} />);
  expect(html).toContain(t("importReview.crews.list"));
  expect(html).toContain(t("importReview.crews.noGrant"));
  expect(html).not.toContain(t("importReview.crews.assign", { count: 0 }));
});

test("a crews read that fails shows the failed read with a retry instead of the card going missing", () => {
  state.preview = undefined;
  state.error = new ApiError(503, "unavailable", "service temporarily unavailable");
  const html = renderToStaticMarkup(<ImportCrews runId={preview.run_id} />);
  expect(html).toContain(t("importReview.crews.readFailed"));
  expect(html).toContain(t("common.retry"));
});

test("a crews read still on its way shows the loading state", () => {
  state.preview = undefined;
  expect(renderToStaticMarkup(<ImportCrews runId={preview.run_id} />)).toContain(t("common.loading"));
});

test("when nobody would join a crew the assign control says why instead of a bare disabled button", () => {
  state.preview = { ...preview, crews: preview.crews.map((c) => ({ ...c, joined: 0 })) };
  const html = renderToStaticMarkup(<ImportCrews runId={preview.run_id} />);
  expect(html).toContain(t("importReview.crews.noneJoining"));
  expect(html).toMatch(/<button[^>]*aria-disabled="true"[^>]*aria-describedby=/);
  expect(html).not.toMatch(/<button[^>]*\sdisabled=""/);
});
