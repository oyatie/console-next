// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button";
import { SelectField } from "../../../ui/select/select-field";
import { assignEntity } from "../../../reference/entity/api";
import { assignableRef, entitiesRef } from "../../../reference/entity/api/reads";
import { entityName } from "../../../reference/entity/domain/names";
import { SETUP_READS } from "../api";
import { onboardingError } from "../present";

/**
 * The legal-entity blocker fixed in place in a single click: each person at their department's legal entity, and anyone
 * whose department names none at the chosen one (the only one, preset). The button counts only whom the click places.
 */
export function AssignEntity() {
  const entities = useQuery(entitiesRef);
  const open = (entities.data?.items ?? []).filter((e) => !e.closed_on);
  const [chosen, setChosen] = useState<string | null>(null);
  const entity = chosen ?? (open.length === 1 ? (open[0]?.id ?? null) : null);
  const count = useQuery(assignableRef(entity)).data?.placed ?? 0;
  const run = useCommand({
    run: (_: undefined, key: string) => assignEntity(key, { legal_entity_id: entity! }),
    invalidates: SETUP_READS,
    announce: (r) => t("setup.golive.assign.done", { count: r.placed }),
  });
  return <>
    {open.length > 1 && <SelectField label={t("setup.golive.assign.entity")} placeholder={t("setup.golive.assign.placeholder")}
      options={open.map((e) => ({ id: e.id, label: entityName(e) }))} value={entity} onChange={setChosen} />}
    <Button variant="primary" aria-disabled={!entity || count === 0 || undefined} disabled={run.isPending} onClick={() => entity && count > 0 && run.mutate(undefined)}>
      {t("setup.golive.assign.run", { count })}
    </Button>
    <CommandError error={run.error} own={onboardingError} />
  </>;
}
