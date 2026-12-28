// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, filePasskey, unwrap } from "@console/api";
import type { components } from "@console/api/schema";
import type { ExportPurpose } from "../../../reference/directory/domain/export";
import { whenFree } from "./export";

type RecordSegment = components["schemas"]["PersonRecordSectionSegment"];
type RecordImportRequest = components["schemas"]["PersonRecordImportRequest"];
export type RecordImportReport = components["schemas"]["PersonRecordImportReport"];

/** Every live entry of one personnel card section (`GET /api/v1/employee-records/{section}`), page after page, with one passkey for all of them. */
export async function exportRecordSheet(section: RecordSegment, exportPurpose: ExportPurpose, onWait: () => void) {
  const header = section === "family" ? await filePasskey("employee-records", section, exportPurpose) : {};
  const items: components["schemas"]["PersonRecordSheet"]["items"] = [];
  for (let after: string | undefined; ;) {
    const params = { path: { section }, query: { export_purpose: exportPurpose, limit: 10_000, after }, header };
    const page = await whenFree(() => unwrap(api.GET("/api/v1/employee-records/{section}", { params })), onWait);
    items.push(...page.items);
    if (!page.next_after) return items;
    after = page.next_after;
  }
}

/** Preview a parsed personnel card section sheet (`POST /api/v1/employee-records/{section}/import/preview`). */
export const previewRecordImport = (section: RecordSegment, body: RecordImportRequest) =>
  unwrap(
    api.POST("/api/v1/employee-records/{section}/import/preview", {
      params: { path: { section } },
      body,
    }),
  );

/** Apply a previewed personnel card section sheet (`POST /api/v1/employee-records/{section}/import/apply`). */
export const applyRecordImport = (
  section: RecordSegment,
  body: RecordImportRequest,
  key: string,
) =>
  unwrap(
    api.POST("/api/v1/employee-records/{section}/import/apply", {
      params: { path: { section }, header: { "Idempotency-Key": key } },
      body,
    }),
  );
