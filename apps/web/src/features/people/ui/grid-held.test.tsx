// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, beforeAll, expect, test, vi } from "vitest";
import { createMemoryHistory, createRootRoute, createRouter, RouterContextProvider } from "@tanstack/react-router";
import { loadCatalog, t } from "@console/i18n";

const { post, passkey } = vi.hoisted(() => ({ post: vi.fn(), passkey: vi.fn() }));
vi.mock("@console/api", async (original) => ({
  ...await original<typeof import("@console/api")>(), api: { POST: post }, assertBoundPasskeyHash: passkey,
}));
const { commitBulkCorrection } = await import("../api/bulk-correction");
const { previewCounts, refusedCells, unsavedCells } = await import("../domain/grid");
const { GridDone } = await import("./grid-done");

beforeAll(() => loadCatalog("ko"));
afterEach(() => { vi.resetAllMocks(); });

const body = { rows: [{ employee_id: "a", changes: { hire_date: "2024-01-15", job: "Welding" } }], reason_code: "TYPO" } as never;
const preview = (step_up_required: boolean) => ({ preview_id: "preview", preview_digest: "a".repeat(64), step_up_required, rows: [] }) as never;
const sent = () => post.mock.calls[0]![1].body as Record<string, unknown>;

test("a sole holder's bulk save signs the check it was shown and sends the proof", async () => {
  passkey.mockResolvedValue({ assertion: "verified" });
  post.mockResolvedValue({ data: {}, response: new Response(null, { status: 200 }) });
  await commitBulkCorrection(body, preview(true), "key");
  expect(passkey).toHaveBeenCalledExactlyOnceWith("EXCEPTION_DECIDE", "preview", "a".repeat(64));
  expect(sent()).toMatchObject({ preview_digest: "a".repeat(64), step_up: { assertion: "verified" } });
});

test("a cancelled passkey still saves: the server holds what needed it; nothing is asked when nothing needs it", async () => {
  passkey.mockRejectedValue(new Error("passkey_cancelled"));
  post.mockResolvedValue({ data: {}, response: new Response(null, { status: 200 }) });
  await commitBulkCorrection(body, preview(true), "key");
  expect(sent()).not.toHaveProperty("step_up.assertion");
  passkey.mockClear();
  await commitBulkCorrection(body, preview(false), "key");
  expect(passkey).not.toHaveBeenCalled();
});

const result = {
  bulk_correction_id: "job", review_required: false, counts: { selected: 2, change: 1, pending: 0, unchanged: 0, refused: 1 },
  rows: [
    { employee_id: "a", outcome: "CHANGE", applied: ["job"], held: ["hire_date"] },
    { employee_id: "b", outcome: "REFUSED", applied: [], held: ["hire_date"], code: "step_up_required" },
  ],
} as never;

test("the cells not saved stay in the grid: held ones by name, every cell of a refused row", () => {
  const unsaved = unsavedCells(result);
  expect([unsaved("a", "hire_date"), unsaved("a", "job"), unsaved("b", "hire_date"), unsaved("b", "job")]).toEqual([true, false, true, true]);
});

test("the done page counts only what was saved and names the held cells", () => {
  const router = createRouter({ routeTree: createRootRoute(), history: createMemoryHistory({ initialEntries: ["/"] }) });
  const out = renderToStaticMarkup(
    <RouterContextProvider router={router}><GridDone result={result} cells={3} now={3} reason="TYPO" left={0} held={0} onFix={() => undefined} /></RouterContextProvider>,
  );
  expect(out).toContain(t("bulkGrid.done.line", { n: 1, cells: 1, now: 1, reason: "TYPO" }));
  expect(out).toContain(t("bulkGrid.done.nextHeld", { n: 2 }));
  expect(out).toContain(t("bulkGrid.done.again", { n: 2 }));
  expect(out).not.toContain(t("bulkGrid.done.nextNone"));
});

test("a cell the server refuses beside cells it takes is marked, and the row still counts as saved", () => {
  const refusals = [{ field: "hire_date", code: "employee_correction_sole_holder_refused", message: "" }];
  const p = { rows: [{ employee_id: "a", outcome: "CHANGE", fields: [{ field: "job", path: "NOW" }], refusals }] } as never;
  expect(refusedCells(p)).toEqual({ a: { hire_date: "employee_correction_sole_holder_refused" } });
  expect(previewCounts(p)).toMatchObject({ people: 1, cells: 1 });
});
