// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { Chip } from "../../../ui/chip";

/** A column's header as the sheet wrote it (or that it has none), and whether the workbook hides it. */
export function ColumnLabel({ label, hidden }: { label: string; hidden?: boolean }) {
  return (
    <>
      {label || <span className="muted">{t("importSheet.col.noHeader")}</span>}
      {hidden && <> <Chip tone="neutral">{t("importSheet.col.hidden")}</Chip></>}
    </>
  );
}
