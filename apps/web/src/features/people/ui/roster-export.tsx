// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense, useState } from "react";
import { t } from "@console/i18n";
import { chunk } from "../../../lib/chunk-guard";
import { Button } from "../../../ui/button/button";
import { selectionCount } from "../../../ui/long-table/selection";

const ExportDialog = lazy(() => chunk(import("./roster-export-dialog")).then(module => ({ default: module.RosterExportDialog })));

/** Until the list is counted its filter is not known either: the file would hold everybody. */
export function RosterExport({ total, ...props }: Omit<Parameters<typeof ExportDialog>[0], "close" | "total"> & { total: number | undefined }) {
  const [open, setOpen] = useState(false);
  const ticked = selectionCount(props.sel, total ?? 0);
  return <>
    <Button aria-haspopup="dialog" aria-expanded={open} disabled={total === undefined} onClick={() => setOpen(true)}>{ticked ? t("roster.export.ticked", { count: ticked }) : t("roster.export")}</Button>
    {open && total !== undefined && <Suspense fallback={null}><ExportDialog {...props} total={total} close={() => setOpen(false)} /></Suspense>}
  </>;
}
