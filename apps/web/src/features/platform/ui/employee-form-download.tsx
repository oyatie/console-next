// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { saveFile } from "../../../lib/download";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button";
import { employeeFormWorkbook } from "../api";

/** The form a client fills in before it has an account here, as the running release writes it. */
export function EmployeeFormDownload() {
  const download = useCommand({ run: employeeFormWorkbook, forget: true, onSuccess: (blob) => saveFile(blob, t("import.form.file")) });
  return <>
    <Button size="sm" variant="secondary" disabled={download.isPending} onClick={() => download.mutate(undefined)}>{t("tenants.employeeForm")}</Button>
    {download.error && <CommandError error={download.error} read />}
  </>;
}
