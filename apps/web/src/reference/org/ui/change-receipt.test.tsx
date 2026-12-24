// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { ChangeReceipt } from "./change-receipt";
import { OtherChanges } from "./other-changes";
import type { ChangeNote } from "./use-change-note";

const shown = vi.hoisted(() => ({ note: undefined as unknown }));
vi.mock("./use-change-note", () => ({ noteChange: vi.fn(), useChangeNote: () => shown.note }));
vi.mock("@tanstack/react-router", async (original) => ({ ...(await original<typeof import("@tanstack/react-router")>()), Link: (p: { params: { id: string }; children?: React.ReactNode }) => <span data-to={p.params.id}>{p.children}</span> }));
beforeAll(() => loadCatalog("en"));

test("a receipt says what the check met, links each change the reader may open and counts the rest", () => {
  const note: ChangeNote = {
    id: "c1", code: "OC-1", message: "Hiring was closed",
    found: [{ code: "OTHER_OPEN_CHANGE", label: "raw", count: 2, changes: [{ id: "c2", code: "OC-2", effectiveDate: "2026-11-20", draftedByName: "Synthetic Drafter" }] }],
  };
  shown.note = note;
  const html = renderToStaticMarkup(<ChangeReceipt others={(found) => <OtherChanges found={found} />} />);
  expect(html).toContain(`Hiring was closed\n${t("orgChange.preflight.code.OTHER_OPEN_CHANGE", { count: 2 })}`);
  expect(html).toContain(`<span data-to="c2">${t("orgChange.preflight.other", { code: "OC-2", date: fmtDate("2026-11-20") })} · Synthetic Drafter</span>`);
  expect(html).toContain(t("orgChange.preflight.other.hidden", { count: 1 }));
  expect(html).not.toContain("raw");
});

test("a receipt stands where its change was made, on the chart or on the inbox, and warns of what stands in the way", () => {
  shown.note = { id: "c1", code: "OC-1", message: "Moved", on: "inbox", tone: "warn" } satisfies ChangeNote;
  expect(renderToStaticMarkup(<ChangeReceipt />)).toBe("");
  expect(renderToStaticMarkup(<ChangeReceipt on="inbox" />)).toContain("triangle-alert");
  shown.note = { id: "c1", code: "OC-1", message: "Hiring was closed" } satisfies ChangeNote;
  expect(renderToStaticMarkup(<ChangeReceipt on="inbox" />)).toBe("");
  expect(renderToStaticMarkup(<ChangeReceipt />)).not.toContain("triangle-alert");
});
