// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense } from "react";
import { chunk } from "../../../lib/chunk-guard";
import { AccessGate } from "../../../reference/authz/ui/access-gate";
import { ReadSkeleton } from "../../../ui/skeleton/skeleton";

const DataHealthConsole = lazy(() => chunk(import("./data-health-console")).then((m) => ({ default: m.DataHealthConsole })));

export function DataHealthPage() {
  return (
    <AccessGate domain="hr_basic" level="view">
      <Suspense fallback={<ReadSkeleton layout="list" />}>
        <DataHealthConsole />
      </Suspense>
    </AccessGate>
  );
}
