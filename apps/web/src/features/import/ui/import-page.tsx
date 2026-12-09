// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense } from "react";
import { chunk } from "../../../lib/chunk-guard";
import { AccessGate } from "../../../reference/authz/ui/access-gate";
import { ReadSkeleton } from "../../../ui/skeleton/skeleton";

const ImportConsole = lazy(() => chunk(import("./import-console")).then((m) => ({ default: m.ImportConsole })));

/**
 * Roster import (BW-10, MR-7, IMPORT-2): upload any layout, check (and if need be set) each sheet's header row and
 * columns, a dry run whose needs-review queue the user settles item by item, then an apply bound to that dry run's
 * digest. The file stays in memory so a remapped sheet, or a run that expired, is read again without choosing it twice.
 */
export function ImportPage() {
  return (
    <AccessGate domain="hr_basic" level="edit" tenant>
      <Suspense fallback={<ReadSkeleton layout="form" />}>
        <ImportConsole />
      </Suspense>
    </AccessGate>
  );
}
