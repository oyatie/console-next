// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { saveFile } from "../../../lib/download";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button";
import { formWorkbook, generalFormWorkbook } from "../api";

/**
 * The standardized import form as an .xlsx in the reader's language: required columns marked, a list for every fixed
 * value and for this company's departments and workplaces. An upload that keeps its header row maps every column.
 * `general`: the form without any company's names, for someone who has no company of their own here.
 */
export function FormDownload({ general = false }: { general?: boolean }) {
  const download = useCommand({ run: general ? generalFormWorkbook : formWorkbook, forget: true, onSuccess: (blob) => saveFile(blob, t("import.form.file")) });
  return <>
    <Button disabled={download.isPending} onClick={() => download.mutate(undefined)}>{t(general ? "import.form.downloadGeneral" : "import.form.download")}</Button>
    {download.error && <CommandError error={download.error} read />}
  </>;
}
