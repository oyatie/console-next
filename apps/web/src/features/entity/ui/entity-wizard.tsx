// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense } from "react";
import { getRouteApi } from "@tanstack/react-router";
import { chunk } from "../../../lib/chunk-guard";
import { AccessGate } from "../../../reference/authz/ui/access-gate";
import { ReadSkeleton } from "../../../ui/skeleton/skeleton";

const route = getRouteApi("/app/org/entities/new");
const EntityWizardConsole = lazy(() => chunk(import("./entity-wizard-console")).then((m) => ({ default: m.EntityWizardConsole })));

export function NewEntityScreen() {
  const { kind, name } = route.useSearch();
  return (
    <AccessGate domain="org" level="edit" tenant>
      <Suspense fallback={<ReadSkeleton layout="form" />}>
        <EntityWizardConsole kind={kind} name={name} />
      </Suspense>
    </AccessGate>
  );
}
