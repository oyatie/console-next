// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { FilingTask } from "../../../reference/statutory/api";
import { filingTask } from "../../../../../../e2e/mock/filings";
import { buildFilingSidePane } from "./statutory-console-detail";

beforeAll(() => loadCatalog("ko"));

const pane = (task: FilingTask) =>
  renderToStaticMarkup(<>{buildFilingSidePane({ task, onClose: vi.fn(), onRecord: vi.fn(), onRequest: vi.fn(), onUndo: vi.fn(), undoing: false }).children}</>);
const term = (label: string) => `>${label}</dt>`;

// A filing's free text is the loss's specific reason on a loss, and the evidence for the reason on a not-applicable record.
test("a not-applicable filing's pane names its free text as the evidence for the reason, not a loss reason", () => {
  const html = pane({ ...filingTask, state: "NOT_APPLICABLE", record_action: "NOT_APPLICABLE", not_applicable_reason: "OTHER_LEGAL_GROUND", detail: "공단 확인 · 근거 보관" } as FilingTask);
  expect(html).toContain(term(t("statutory.reasonEvidence")));
  expect(html).toContain("공단 확인 · 근거 보관");
  expect(html).not.toContain(term(t("statutory.detail")));
});

test("a recorded loss keeps its specific loss reason", () => {
  const html = pane({ ...filingTask, kind: "LOSE", state: "DONE", record_action: "COMPLETE", completed_on: "2026-09-10", detail: "계약 기간 만료" } as FilingTask);
  expect(html).toContain(term(t("statutory.detail")));
  expect(html).toContain("계약 기간 만료");
  expect(html).not.toContain(term(t("statutory.reasonEvidence")));
});
