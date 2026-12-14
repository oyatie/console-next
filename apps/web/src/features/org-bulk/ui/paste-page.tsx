// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense } from "react";
import { chunk } from "../../../lib/chunk-guard";
import { AccessGate } from "../../../reference/authz/ui/access-gate";
import { ReadSkeleton } from "../../../ui/skeleton/skeleton";

const PasteConsole = lazy(() => chunk(import("./paste-console")).then((m) => ({ default: m.PasteConsole })));

/** S7 paste a list: a full page under one legal entity (`?entity=`) or one workplace (`?workplace=`); without one it asks where. */
export function PastePage() {
  return (
    <AccessGate domain="org" level="edit">
      <Suspense fallback={<ReadSkeleton layout="form" />}>
        <PasteConsole />
      </Suspense>
    </AccessGate>
  );
}
