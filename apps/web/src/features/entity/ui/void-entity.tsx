import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import type { LegalEntity } from "@console/api/pending";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { EntityError } from "./entity-error";
import { Button } from "../../../ui/button/button";
import { DisabledReason } from "../../../ui/disabled-reason/disabled-reason";
import { ChoiceField } from "../../../ui/choice/choice-field";
import { Dialog } from "../../../ui/dialog";
import { ENTITY_READS, voidEntity } from "../api";
import { entityName } from "../../../reference/entity/domain/names";
import { removePlace, setupRemovalQuery } from "../../../reference/org/api";
import { ownRefusal } from "../../../reference/crud/present";
import { NO_REMOVAL, removalBody, removalReady } from "../domain/removal";
import { RemovalChoice } from "./removal-choice";

const REASONS = ["DUPLICATE", "TEST_ENTRY", "WRONG_DOCUMENT"] as const;

/**
 * Removing a mistaken legal entity while the tenant is still in setup (challenge B-2.1): its workplaces,
 * registrations and placements go with it, the evidence stays under retention, and the audit keeps the
 * reason. The server refuses once operations start or once anything outside setup depends on it. In setup no reason is
 * asked (owner): the server records the setup-delete marker, and the people placed there move to a workplace of another
 * entity (their open employments go with them) or have their registrations cancelled, asked only when someone is there.
 */
export function VoidEntity({ e, operating, onClose }: { e: LegalEntity; operating: boolean; onClose: () => void }) {
  const name = entityName(e);
  const nav = useNavigate();
  const [reason, setReason] = useState<string | null>(null);
  const [removal, setRemoval] = useState(NO_REMOVAL);
  const read = useQuery({ ...setupRemovalQuery({ legal_entity_id: e.id }), enabled: !operating, refetchOnMount: "always" });
  const people = read.data;
  // Only people placed there need the removal (and its people-directory door); an empty or unread entity is voided as before.
  const crowded = !operating && people && people.people > 0 ? people : undefined;
  const run = useCommand({
    run: (_: undefined, key: string) =>
      crowded ? removePlace({ legal_entity_id: e.id, ...removalBody(removal, crowded) }) : voidEntity(key, e.id, reason ?? undefined),
    invalidates: ENTITY_READS,
    announce: () => t("entity.void.done", { name }),
    onSuccess: () => void nav({ to: "/org/entities" }),
  });
  // In setup the dialog opens once the people read has answered, so it draws whole: drawn before, its foot traded
  // the waiting line for the button (and an entity with people grew its choice above it), moving the back button
  // under the pointer.
  if (!operating && read.isPending) return null;
  return (
    <Dialog open title={t("entity.void.title")} onClose={onClose}>
      <p>{t("entity.void.consequence", { name, workplaces: e.workplaces.length, registrations: e.registrations.length })}</p>
      {crowded && <RemovalChoice people={crowded} target={(_, entity) => entity !== e.id} nowhere={t("crud.removal.nowhereElse")} value={removal} onChange={setRemoval} />}
      {operating && <ChoiceField label={t("entity.void.reason")} required options={REASONS.map((r) => ({ value: r, label: t(`entity.void.reason.${r}`) }))} value={reason} onChange={setReason} />}
      <EntityError error={run.error} own={ownRefusal} />
      <div className="form__actions">
        <Button onClick={onClose}>{t("common.back")}</Button>
        {(operating ? reason : read.isError || removalReady(removal, people)) ? <Button variant="danger" disabled={run.isPending} onClick={() => run.mutate(undefined)}>{t("entity.void.confirm")}</Button> : <DisabledReason layout="inline" reason={t(operating ? "entity.void.reasonNeeded" : people ? "crud.removal.needed" : "crud.loading")} control={(p) => <Button variant="danger" {...p}>{t("entity.void.confirm")}</Button>} />}
      </div>
    </Dialog>
  );
}
