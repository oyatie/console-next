// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, vi } from "vitest";
import { ApiError, configure } from "@console/api";
import { loadCatalog, t } from "@console/i18n";
import { failureText } from "../../lib/refusal";
import { buildAuditExportQuery, exportAuditLog, parseAuditExportHeaders } from "./api";

test("buildAuditExportQuery preserves active filters, cursor, format, and limit", () => {
  expect(
    buildAuditExportQuery({
      format: "csv",
      target_type: "org_unit",
      target_id: "00000000-0000-4000-8000-000000000001",
      actor: "00000000-0000-4000-8000-000000000002",
      trace_id: "trace-42",
      cursor: "1733731200000000000:00000000-0000-4000-8000-000000000099",
      limit: 500,
    }),
  ).toEqual({
    format: "csv",
    target_type: "org_unit",
    target_id: "00000000-0000-4000-8000-000000000001",
    actor: "00000000-0000-4000-8000-000000000002",
    trace_id: "trace-42",
    cursor: "1733731200000000000:00000000-0000-4000-8000-000000000099",
    limit: 500,
  });

  expect(buildAuditExportQuery({ format: "jsonl" })).toEqual({ format: "jsonl" });
});

test("parseAuditExportHeaders extracts cursor, exported row count, and filename", () => {
  const headers = new Headers({
    "X-Next-Cursor": "1733731200000000000:00000000-0000-4000-8000-000000000099",
    "X-Export-Count": "250",
    "Content-Disposition": 'attachment; filename="audit-export.jsonl"',
  });
  expect(parseAuditExportHeaders(headers, "jsonl")).toEqual({
    nextCursor: "1733731200000000000:00000000-0000-4000-8000-000000000099",
    count: 250,
    filename: "audit-export.jsonl",
  });

  expect(parseAuditExportHeaders(new Headers(), "csv")).toEqual({
    nextCursor: null,
    count: 0,
    filename: "audit-export.csv",
  });
});

test("a narrow audit export grant is refused in Korean words, not the server's English", async () => {
  await loadCatalog("ko");
  configure({ baseUrl: "https://console.example", refresh: { kind: "cookie" }, passkeys: { get: async () => null, create: async () => null } });
  vi.stubGlobal("fetch", vi.fn(async () => Response.json(
    { error: { code: "scope_tenant_wide_only", message: "audit export requires a tenant-wide audit:export grant" } },
    { status: 403 },
  )));
  try {
    const refusal = await exportAuditLog({ format: "csv" }).catch((error: unknown) => error);
    expect(refusal).toBeInstanceOf(ApiError);
    // The words the audit page shows under its export actions.
    expect(failureText(refusal)).toBe(t("common.failed.code.scope_tenant_wide_only"));
    expect(failureText(refusal)).toMatch(/[가-힣]/);
  } finally {
    vi.unstubAllGlobals();
  }
});
