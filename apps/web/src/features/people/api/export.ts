// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, ApiError, filePasskey, unwrap } from "@console/api";
import type { ExportPurpose } from "../../../reference/directory/domain/export";

const ASK_AGAIN_MS = 3_000;
const WAIT_MS = 120_000;
/** Only a few downloads run at once: while others do, `onWait` is told and the request made again, for two minutes. */
export async function whenFree<T>(request: () => Promise<T>, onWait: () => void): Promise<T> {
  for (const until = Date.now() + WAIT_MS; ;) {
    try {
      return await request();
    } catch (error) {
      if (!(error instanceof ApiError && error.code === "export_busy") || Date.now() >= until) throw error;
      onWait();
      await new Promise((done) => setTimeout(done, ASK_AGAIN_MS));
    }
  }
}
/** The chosen columns of the people `query` names, as CSV; the server logs the download, its purpose and the file's name first. */
export async function exportRoster(query: object, purpose: ExportPurpose, file: { asked: string; personal: boolean; name: string }, onWait: () => void) {
  const header = file.personal ? await filePasskey("employees/export", file.asked, purpose) : {};
  const params = { query: { ...query, export_purpose: purpose, columns: file.asked, file_name: file.name }, header };
  return (await whenFree(() => unwrap(api.GET("/api/v1/employees/export.csv", { params, parseAs: "text" })), onWait)) as string;
}
