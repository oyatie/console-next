// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";

const api = vi.hoisted(() => ({
  createPattern: vi.fn(async (body: { name: string }) => ({ id: "made", name: body.name })),
  assignSchedule: vi.fn(async (_body: unknown, _key: string) => ({ people_changed: 3, layers: [] })),
}));
vi.mock("./api", () => api);
const { applyStandardSchedule } = await import("./api/standard-week");

beforeAll(() => loadCatalog("ko"));
beforeEach(() => {
  api.createPattern.mockClear();
  api.assignSchedule.mockClear();
});

const work = { kind: "WORK", shift: { start: 540, end: 1080, breaks: [{ start: 720, end: 780 }] } };

test("one press adds the standard week and gives it to every legal entity from the month shown", async () => {
  await applyStandardSchedule({ patterns: [], entities: ["a", "b"], month: "2026-10", key: "intent-key-0123456789" });
  expect(api.createPattern).toHaveBeenCalledWith(
    { name: t("attendance.firstRun.standard.name"), kind: "WEEKLY", days: [work, work, work, work, work, { kind: "REST_DAY" }, { kind: "WEEKLY_HOLIDAY" }] },
    "intent-key-0123456789-pattern",
  );
  expect(api.assignSchedule).toHaveBeenCalledWith(
    { targets: [{ scope_kind: "LEGAL_ENTITY", scope_id: "a" }, { scope_kind: "LEGAL_ENTITY", scope_id: "b" }], pattern_id: "made", effective_from: "2026-10-01", reason: "STANDARD" },
    "intent-key-0123456789-assign-0",
  );
});

test("an active standard pattern already added is reused, never added twice", async () => {
  const name = t("attendance.firstRun.standard.name");
  await applyStandardSchedule({
    patterns: [{ id: "old", name, status: "RETIRED" }, { id: "kept", name: ` ${name} `, status: "ACTIVE" }],
    entities: ["a"], month: "2026-10", key: "intent-key-0123456789",
  });
  expect(api.createPattern).not.toHaveBeenCalled();
  expect(api.assignSchedule.mock.calls[0]![0]).toMatchObject({ pattern_id: "kept" });
});

test("more legal entities than one assignment takes go in batches of twenty, each with its own key", async () => {
  const entities = Array.from({ length: 45 }, (_, i) => `e${i}`);
  await applyStandardSchedule({ patterns: [], entities, month: "2026-10", key: "intent-key-0123456789" });
  const calls = api.assignSchedule.mock.calls as [{ targets: unknown[] }, string][];
  expect(calls.map(([body, key]) => [body.targets.length, key])).toEqual([
    [20, "intent-key-0123456789-assign-0"], [20, "intent-key-0123456789-assign-20"], [5, "intent-key-0123456789-assign-40"],
  ]);
});
