// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { CommandError } from "../../../lib/react/command-error";
import { useDownload } from "../../../lib/react/download";
import { Button } from "../../../ui/button/button";
import { formWorkbook } from "../api";

/**
 * The standardized import form as an .xlsx in the reader's language: required columns marked, a list for every fixed
 * value and for this company's departments and workplaces. An upload that keeps its header row maps every column.
 */
export function FormDownload() {
  const download = useDownload(formWorkbook, t("import.form.file"));
  return <>
    <Button pending={download.isPending} onClick={download.start}>{t("import.form.download")}</Button>
    {download.error && <CommandError error={download.error} read />}
  </>;
}
