// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { buildAuditExportQuery, parseAuditExportHeaders } from "./api";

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
