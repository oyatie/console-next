// SPDX-License-Identifier: LicenseRef-Proprietary
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { Drafts } from "../domain/grid";
import { parts } from "./attendance-parts";
import { DaySavePaneBody } from "./day-console-rail";
import { SaveDock } from "./save-dock";
import { usePreview } from "./use-preview";

vi.mock("./use-preview", async importOriginal => {
  const actual = await importOriginal<typeof import("./use-preview")>();
  return { ...actual, usePreview: vi.fn(actual.usePreview) };
});

// Hours entry is released, so typed hours are sendable drafts.
vi.mock("../../../lib/release-toggles", async importOriginal => ({
  ...await importOriginal<typeof import("../../../lib/release-toggles")>(),
  useReleaseToggle: (name: string) => name === "attendance-declared-hours",
}));

beforeAll(() => loadCatalog("ko"));

function render(drafts: Drafts) {
  const client = new QueryClient();
  const html = renderToStaticMarkup(
    <QueryClientProvider client={client}><SaveDock kindOf={() => "WORK"} drafts={drafts} rows={[{ employee_id: "person", name: "Person" }]} month="2026-10" onClose={() => {}} onSaved={() => {}} onFocusCell={() => {}} /></QueryClientProvider>,
  );
  client.clear();
  return html;
}

test("the save dock is absent without drafts even when called directly", () => {
  expect(render({})).toBe("");
});

test("a draft waits for the preview before showing evidence or save controls", () => {
  const html = render({ "person|2026-10-06": { value: "=", base: null } });
  expect(html).toContain("<aside");
  expect(html).toContain(t("attendanceRecords.save.title", { count: 1 }));
  expect(html).toContain(t("attendanceRecords.save.previewing"));
  expect(html).not.toContain(t("attendanceRecords.evidence.label"));
  expect(html).not.toContain(t("attendanceRecords.save.commit", { count: 1 }));
});

test("a resolved preview requires evidence before Save is enabled", () => {
  vi.mocked(usePreview).mockReturnValueOnce({
    data: { cells: [], ok: 1, unchanged: 0, refused: 0, conflicts: 0, closes: { blocking: 0, decision: 0, info: 0 }, opens: { blocking: 0, decision: 0, info: 0 } },
    stale: undefined, error: undefined, pending: false,
  });
  const html = render({ "person|2026-10-06": { value: "=", base: null } });
  expect(html).toContain(t("attendanceRecords.evidence.label"));
  expect(html).toContain(t("attendanceRecords.save.needsEvidence"));
  const save = html.match(/<button[^>]*>.*?<\/button>/g)?.find(button => button.includes(t("attendanceRecords.save.commit", { count: 1 })));
  expect(save).toContain('aria-disabled="true"');
  expect(save).toContain(t("attendanceRecords.save.commit", { count: 1 }));
});

function previewed(approves: number[]) {
  vi.mocked(usePreview).mockReturnValueOnce({
    data: {
      cells: approves.map((n, i) => ({ employee_id: "person", work_date: `2026-10-0${i + 6}`, status: "OK" as const, ...(n ? { approves_minutes: n } : {}) })),
      ok: approves.length, unchanged: 0, refused: 0, conflicts: 0, closes: { blocking: 0, decision: 0, info: 0 }, opens: { blocking: 0, decision: 0, info: 0 },
    },
    stale: undefined, error: undefined, pending: false,
  });
}

test("the dock says the save approves the typed overtime the server's preview counts for the saver", () => {
  previewed([120, 60]);
  const html = render({ "person|2026-10-06": { value: "8h+2", base: null }, "person|2026-10-07": { value: "8h+1", base: null } });
  expect(html).toContain(t("attendanceRecords.save.commit", { count: 2 }));
  expect(html).toContain(t("attendance.hours.approves", { open: "3:00" }));
});

test("no approval line shows when the preview gives none, as for a person outside the saver's scope", () => {
  previewed([0]);
  const html = render({ "person|2026-10-06": { value: "8h+2", base: null } });
  expect(html).toContain(t("attendanceRecords.save.commit", { count: 1 }));
  expect(html).not.toContain(t("attendance.hours.approves", { open: "2:00" }).split("2:00")[0]);
});

test("Console day view: the save body inside the record pane adds no landmark of its own", async () => {
  await Promise.all(parts.map((fetched) => fetched()));
  const client = new QueryClient();
  const html = renderToStaticMarkup(
    <QueryClientProvider client={client}><DaySavePaneBody kindOf={() => "WORK"} drafts={{ "person|2026-10-06": { value: "=", base: null } }} rows={[]} month="2026-10" onClose={() => {}} onSaved={() => {}} /></QueryClientProvider>,
  );
  client.clear();
  expect(html).toContain(t("attendanceRecords.save.previewing"));
  expect(html).not.toContain("<aside");
});
