// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import type { LegalEntity } from "@console/api/pending";
import { reviseEntity } from "../api";
import { plannedEntity, type EntityState } from "../domain/planned";
import { PlannedOutcome } from "./planned";
import { entityFacts } from "./planned-facts";
import { EntityPlan, usePlanned } from "./use-planned";

/** What is planned for the company, once for every card that shows one of its facts. */
export function EntityPlanProvider({ e, children }: { e: LegalEntity; children: ReactNode }) {
  const plan = usePlanned<EntityState>({
    e, kind: "entity", record: e, shows: (state) => entityFacts(e, state),
    again: (key, day, version) => { const body = plannedEntity(e, day, version); return body && reviseEntity(key, e.id, body); },
  });
  return <EntityPlan value={plan}>{children}<PlannedOutcome plan={plan} /></EntityPlan>;
}
