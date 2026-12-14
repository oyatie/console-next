import { readFileSync } from "node:fs";
import { beforeAll, expect, it } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { ReviewItem } from "./domain/contract";
import { candidateBasisLabel, importError, reviewReasonLabel } from "./present";
beforeAll(() => loadCatalog("ko"));
it("renders a certificate refusal by code and leaves unknown errors to the shared handler", () => {
  expect(importError("entity_certificate_unconfirmed")).toBe("등록증으로 확인된 법인만 연결할 수 있습니다. 원본 값은 확인 필요로 유지됩니다.");
  expect(importError("unrecognized_error")).toBeUndefined();
});
it("labels known matching evidence and preserves an unfamiliar basis", () => {
  expect(candidateBasisLabel("future_basis")).toBe("future_basis");
  expect(candidateBasisLabel("alias")).not.toBe("alias");
});

it.each(["en", "ko"] as const)("%s names both SQL apply refusals without database details", async locale => {
  await loadCatalog(locale);
  for (const code of ["import_apply_forbidden", "import_apply_timed_out"]) {
    expect(importError(code)).toBeTypeOf("string");
    expect(importError(code)).not.toContain(code);
  }
});

it.each(["en", "ko"] as const)("%s uses the shared timeout message", async locale => {
  await loadCatalog(locale);
  expect(importError("import_apply_timed_out")).toBe(t("import.timedOut", { rows: 1 }));
});

/** Every reason the review queue can carry: the contract's refusal codes, the notes the server keeps, and the literal reasons of the queue builders. */
function serverReviewReasons() {
  const read = (file: string) => readFileSync(new URL(`../../../../../backend/crates/${file}`, import.meta.url), "utf8");
  const reasons = new Set<string>();
  const refusals = /refusal_code:[\s\S]*?x-extensible-enum: \[([^\]]*)\]/.exec(read("orgchange/rest/openapi/schemas/EmployeeImportPlannedRow.yaml"))![1]!;
  for (const code of refusals.split(/[\s,]+/).filter(Boolean)) reasons.add(code);
  const notes = /const KNOWN: \[&str; \d+\] = \[([\s\S]*?)\];/.exec(read("hr/adapter-postgres/src/import/preview.rs"))![1]!;
  for (const [, code] of notes.matchAll(/"([a-z_0-9]+)"/g)) reasons.add(code!);
  for (const file of ["hr/domain/src/import/review.rs", "hr/domain/src/import/review_values.rs", "hr/domain/src/import/company_review.rs", "hr/adapter-postgres/src/import/review.rs"]) {
    for (const [, code] of read(file).matchAll(/(?:reason: |\.row\(\s*plan,\s*)"([a-z_0-9]+)"/g)) reasons.add(code!);
  }
  return reasons;
}

it.each(["en", "ko"] as const)("%s words every review reason the server can emit", async locale => {
  await loadCatalog(locale);
  const reasons = serverReviewReasons();
  expect(reasons).toContain("missing_hire_date");
  for (const reason of reasons) expect(reviewReasonLabel({ reason } as ReviewItem), reason).not.toBe(reason);
});
