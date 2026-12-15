// SPDX-License-Identifier: LicenseRef-Proprietary
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { Check } from "../../../ui/button/button";
import { ChoiceField } from "../../../ui/choice/choice-field";
import { SelectField } from "../../../ui/select/select-field";
import { entitiesRef } from "../../../reference/entity/api";
import type { SetupRemovalPeople as People } from "../../../reference/org/api";
import type { Removal } from "../domain/removal";
import { entityName } from "../../../reference/entity/domain/names";

/**
 * In setup a workplace or legal entity goes with the people still placed there (owner: history never blocks a setup delete):
 * they move to another open workplace, or their registrations are cancelled. Asked only when someone is there. `target`
 * says which workplaces can take them: outside what is removed, and of the same legal entity (moving people to another
 * legal entity is a group transfer, not a correction).
 */
export function RemovalChoice({ people, target, value, onChange }: { people: People; target: (workplaceId: string, entityId: string) => boolean; value: Removal; onChange: (r: Removal) => void }) {
  const entities = useQuery(entitiesRef).data?.items ?? [];
  if (people.people === 0) return null;
  const options = entities
    .filter((e) => !e.closed_on)
    .flatMap((e) => e.workplaces.filter((w) => !w.closed_on && target(w.id, e.id)).map((w) => ({ id: w.id, label: `${w.current?.name ?? ""} · ${entityName(e)}` })));
  return (
    <>
      <ChoiceField
        label={t("crud.removal.label", { count: people.people })}
        required
        columns={2}
        options={[
          { value: "move", label: t("crud.removal.move"), disabled: options.length ? undefined : t("crud.removal.nowhere") },
          { value: "cancel", label: t("crud.removal.cancel") },
        ]}
        value={value.way}
        onChange={(way) => onChange({ ...value, way: way as Removal["way"] })}
      />
      {value.way === "move" && (
        <SelectField label={t("crud.removal.to")} options={options} value={value.to} onChange={(to) => onChange({ ...value, to })} placeholder={t("crud.removal.pick")} />
      )}
      {value.way === "cancel" && people.former_in_register > 0 && (
        <Check checked={value.kept} onChange={(kept) => onChange({ ...value, kept })}>{t("crud.person.registerKept")}</Check>
      )}
    </>
  );
}
