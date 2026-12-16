// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, type Page } from "@playwright/test";
import { rosterXlsx } from "../workbook";

/**
 * People through the import API (preview → dry run → apply bound to its digest) under the page's own session: every
 * row is created by the product, as an import makes them, without driving the import screen thousands of rows deep.
 * In batches: one apply of thousands of rows outlasts the server's 30 s request timeout (408).
 */
export async function importRows(page: Page, authorization: string, company: string, rows: string[][], batch = 250) {
  const post = async <T>(path: string, body: { multipart?: Record<string, unknown>; data?: unknown }): Promise<T> => {
    const res = await page.request.post(path, { headers: { authorization }, timeout: 60_000, ...(body as object) });
    expect(res.status(), `${path}: ${await res.text()}`).toBe(200);
    return (await res.json()) as T;
  };
  for (let at = 0; at < rows.length; at += batch) {
    const part = rows.slice(at, at + batch);
    const file = { name: `roster-${at}.xlsx`, mimeType: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", buffer: await rosterXlsx(company, part) };
    const { run_id } = await post<{ run_id: string }>("/api/v1/employees/import/preview", { multipart: { file, mapping: JSON.stringify({ sheets: { [company]: { header_row: 1, columns: { A: "employee_number", B: "name", C: "org_unit", D: "position", E: "hire_date", F: "rrn" } } } }), pay_period_start: "2026-10-01", pay_period_end: "2026-10-31" } });
    const { dry_run_digest } = await post<{ dry_run_digest: string }>(`/api/v1/employees/import/${run_id}/dry-run`, { data: { decisions: {} } });
    const report = await post<{ inserted: number }>(`/api/v1/employees/import/${run_id}/apply`, { data: { dry_run_digest } });
    expect(report.inserted).toBe(part.length);
  }
}
