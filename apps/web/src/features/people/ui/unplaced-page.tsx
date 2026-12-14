// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense } from "react";
import { chunk } from "../../../lib/chunk-guard";
import { ReadSkeleton } from "../../../ui/skeleton/skeleton";

const UnplacedConsole = lazy(() => chunk(import("./unplaced-console")).then((m) => ({ default: m.UnplacedConsole })));

/**
 * The unplaced screen (spec E8): people with no workplace or department, per company, grouped by the value their import gave;
 * pick people, then a place (a suggestion by number key, a search inside the company, or the workplace itself).
 */
export function UnplacedPage() {
  return (
    <Suspense fallback={<ReadSkeleton layout="list" />}>
      <UnplacedConsole />
    </Suspense>
  );
}
