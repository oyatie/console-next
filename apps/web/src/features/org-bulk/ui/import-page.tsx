// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense } from "react";
import { chunk } from "../../../lib/chunk-guard";
import { AccessGate } from "../../../reference/authz/ui/access-gate";
import { ReadSkeleton } from "../../../ui/skeleton/skeleton";

const ImportConsole = lazy(() => chunk(import("./import-console")).then((m) => ({ default: m.ImportConsole })));

/** S7 org sheet import: file → columns → values (exact names only) → preview → apply, one undo for the whole import. */
export function ImportPage() {
  return (
    <AccessGate domain="org" level="edit">
      <Suspense fallback={<ReadSkeleton layout="form" />}>
        <ImportConsole />
      </Suspense>
    </AccessGate>
  );
}
