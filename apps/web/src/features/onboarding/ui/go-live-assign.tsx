// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button";
import { Muted } from "../../../ui/muted/muted";
import { SelectField } from "../../../ui/select/select-field";
import { assignEntity } from "../../../reference/entity/api";
import { entitiesRef } from "../../../reference/entity/api/reads";
import { entityName } from "../../../reference/entity/domain/names";
import { SETUP_READS } from "../api";
import { onboardingError } from "../present";

/** The legal-entity blocker fixed in place: everyone with none is placed at one in a single click (the only one, preset). */
export function AssignEntity({ count }: { count: number }) {
  const entities = useQuery(entitiesRef);
  const open = (entities.data?.items ?? []).filter((e) => !e.closed_on);
  const [chosen, setChosen] = useState<string | null>(null);
  const entity = chosen ?? (open.length === 1 ? (open[0]?.id ?? null) : null);
  const run = useCommand({
    run: (_: undefined, key: string) => assignEntity(key, { legal_entity_id: entity! }),
    invalidates: SETUP_READS,
    announce: (r) => t("setup.golive.assign.done", { count: r.placed }),
  });
  return <>
    {open.length > 1 && <SelectField label={t("setup.golive.assign.entity")} placeholder={t("setup.golive.assign.placeholder")}
      options={open.map((e) => ({ id: e.id, label: entityName(e) }))} value={entity} onChange={setChosen} />}
    <Muted>{t("setup.golive.assign.how")}</Muted>
    <Button variant="primary" aria-disabled={!entity || undefined} disabled={run.isPending} onClick={() => entity && run.mutate(undefined)}>
      {t("setup.golive.assign.run", { count })}
    </Button>
    <CommandError error={run.error} own={onboardingError} />
  </>;
}
