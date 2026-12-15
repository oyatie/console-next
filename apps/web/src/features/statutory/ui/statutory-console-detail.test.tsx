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
const EVIDENCE = "Insurer confirmed; evidence kept";
const LOSS_REASON = "Contract term ended";

// A filing's free text is the loss's specific reason on a loss, and the evidence for the reason on a not-applicable record.
test("a not-applicable filing's pane names its free text as the evidence for the reason, not a loss reason", () => {
  const html = pane({ ...filingTask, state: "NOT_APPLICABLE", record_action: "NOT_APPLICABLE", not_applicable_reason: "OTHER_LEGAL_GROUND", detail: EVIDENCE } as FilingTask);
  expect(html).toContain(term(t("statutory.reasonEvidence")));
  expect(html).toContain(EVIDENCE);
  expect(html).not.toContain(term(t("statutory.detail")));
});

test("a recorded loss keeps its specific loss reason", () => {
  const html = pane({ ...filingTask, kind: "LOSE", state: "DONE", record_action: "COMPLETE", completed_on: "2026-09-10", detail: LOSS_REASON } as FilingTask);
  expect(html).toContain(term(t("statutory.detail")));
  expect(html).toContain(LOSS_REASON);
  expect(html).not.toContain(term(t("statutory.reasonEvidence")));
});

test("a reported acquisition whose hire date was corrected names the corrected date and the separate report", () => {
  const html = pane({ ...filingTask, state: "DONE", record_action: "COMPLETE", completed_on: "2026-09-10", corrected_hire_date: "2026-08-17" } as FilingTask);
  expect(html).toContain(term(t("statutory.correctedHire")));
  expect(html).toContain(t("statutory.correctedHire.refile"));
  expect(pane(filingTask)).not.toContain(t("statutory.correctedHire.refile"));
});
