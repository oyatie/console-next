// SPDX-License-Identifier: LicenseRef-Proprietary
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { IMPORT_CLASSIFICATION } from "../../../lib/labels";
import type { ImportPreview } from "../domain/contract";
import { initialPicks } from "../domain/steps";
import { PreviewStep } from "./preview-step";

beforeAll(() => loadCatalog("ko"));
const noop = () => undefined;
const preview: ImportPreview = {
  run_id: "classification", entity_type: "employee_hr", source_filename: "synthetic.xlsx", source_sha256: "a".repeat(64),
  input_rows: 1, candidate_rows: 1, preserved_rows: 0, sealed_identities: 0,
  columns: IMPORT_CLASSIFICATION.values.map(classification => ({ source_header: classification, normalized_header: classification, classification, preview_allowed: false })),
  sample_rows: [], mapping_profile: {}, sheets: [], sheets_needing_mapping: 0, available_targets: [],
};

test("classification effects read tones from the registry while retaining their contextual words", () => {
  const tones = IMPORT_CLASSIFICATION.tone!;
  const original = tones.restricted;
  const client = new QueryClient();
  try {
    tones.restricted = "danger";
    const out = renderToStaticMarkup(<QueryClientProvider client={client}>
      <PreviewStep preview={preview} picks={initialPicks()} mapping={{}} rereading={false} onRemap={noop} onAnswer={noop} onReread={() => Promise.reject(new Error())} onDryRun={noop} onExpired={noop} onRestart={noop} />
    </QueryClientProvider>);
    expect(out).toContain('<span class="chip chip--danger">저장하지 않음</span>');
    expect(out).toContain('<span class="chip chip--ok">직원 정보로 반영</span>');
    expect(out).toContain('<span class="chip chip--neutral">원본만 보관</span>');
    expect(out).toContain('<span class="chip chip--info">위치 정보(가림)</span>');
  } finally {
    tones.restricted = original;
    client.clear();
  }
});

test("a column no field takes stays listed under its letter as not imported and not stored", () => {
  const client = new QueryClient();
  const marker: ImportPreview = { ...preview, columns: [{ source_header: "Synthetic marker", normalized_header: "synthetic_marker", column: "I", target: null, classification: "restricted", preview_allowed: false }] };
  try {
    const out = renderToStaticMarkup(<QueryClientProvider client={client}>
      <PreviewStep preview={marker} picks={initialPicks()} mapping={{}} rereading={false} onRemap={noop} onAnswer={noop} onReread={() => Promise.reject(new Error())} onDryRun={noop} onExpired={noop} onRestart={noop} />
    </QueryClientProvider>);
    // The sheet's only column: its letter, its header, and both answers.
    for (const shown of ["<span class=\"code\">I</span>", "Synthetic marker", t("import.col.notImported"), t("import.class.restricted")]) expect(out).toContain(shown);
  } finally {
    client.clear();
  }
});

test("days and hours left out for want of a pay period offer the period to read the file again with", () => {
  const client = new QueryClient();
  const render = (p: ImportPreview) => renderToStaticMarkup(<QueryClientProvider client={client}>
    <PreviewStep preview={p} picks={initialPicks()} mapping={{}} rereading={false} onRemap={noop} onAnswer={noop} onReread={() => Promise.reject(new Error())} onPeriod={noop} onDryRun={noop} onExpired={noop} onRestart={noop} />
  </QueryClientProvider>);
  try {
    const missing = render({ ...preview, mapping_profile: { notes: [{ reason: "work_period_missing", blocking: false, sheet: "근태" }] } });
    expect(missing).toContain(t("importReview.reason.work_period_missing"));
    expect(missing).toContain(t("import.period.reread"));
    // A file with no days or hours, or one read with its period, asks for none.
    expect(render(preview)).not.toContain(t("import.period.reread"));
  } finally {
    client.clear();
  }
});
