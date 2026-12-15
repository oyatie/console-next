import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Lock, MapPin, Trash2 } from "lucide-react";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { EntityError } from "./entity-error";
import { Button } from "../../../ui/button/button";
import { ChoiceField } from "../../../ui/choice/choice-field";
import { Composer } from "../../../ui/composer/composer";
import { Sheet } from "../../../ui/sheet/sheet";
import { voidWorkplace } from "../api";
import { removePlace, setupRemovalQuery, STRUCTURE_READS } from "../../../reference/org/api";
import { descendants, direct, type Place } from "../../../reference/org/domain/structure";
import { ownRefusal } from "../../../reference/crud/present";
import { NO_REMOVAL, removalBody, removalReady } from "../domain/removal";
import { RemovalChoice } from "./removal-choice";
import css from "../../../reference/org/ui/structure.module.css";

const REASONS = ["DUPLICATE", "TEST_ENTRY", "NOT_OURS"] as const;

type Props = { place: Place; setup: boolean; onClose: () => void; onDone: () => void };

/**
 * workplace delete: a mistaken workplace nothing ever used is removed (one that was used is closed instead, CRUD). In setup
 * nothing holds it (owner): its departments go with it, and the people placed there move to another workplace or have
 * their registrations cancelled, asked only when someone is there. After go-live anything still there is named first, the
 * delete waits until it has been moved, and it asks why. The server's refusal is said in words.
 */
export const WorkplaceDeleteSheet = (p: Props) => (p.setup ? <SetupDelete {...p} /> : <GovernedDelete {...p} />);

function SetupDelete({ place, onClose, onDone }: Props) {
  const n = place.node;
  const [removal, setRemoval] = useState(NO_REMOVAL);
  const read = useQuery({ ...setupRemovalQuery({ workplace_id: n.id }), refetchOnMount: "always" });
  const people = read.data;
  // Only people placed there need the removal (and its people-directory door); an empty or unread place is voided as before.
  const crowded = people && people.people > 0 ? people : undefined;
  const run = useCommand({
    run: (_: undefined, key: string) => (crowded ? removePlace({ workplace_id: n.id, ...removalBody(removal, crowded) }) : voidWorkplace(key, n.id)),
    invalidates: STRUCTURE_READS,
    announce: () => t("orgStructure.wp.deleted", { name: n.name }),
    onSuccess: onDone,
  });
  return (
    <Composer
      kicker={<><MapPin size={14} aria-hidden />{[...place.path].join(" › ")}</>}
      title={t("orgStructure.wp.deleteTitle", { name: n.name })}
      onClose={onClose}
      pending={run.isPending}
      loading={!people && !read.isError}
      error={run.error}
      notice={<EntityError error={run.error} own={ownRefusal} />}
      consequence={t("orgStructure.wp.deleteConsequence", { name: n.name, entity: place.entity.name })}
      action={{ kind: "entityRecord", mode: "remove" }}
      tone="danger"
      onSubmit={() => run.mutate(undefined)}
      blocked={crowded && !removalReady(removal, crowded) ? { reason: t("crud.removal.needed") } : undefined}
    >
      {crowded && <RemovalChoice people={crowded} target={(w, entity) => w !== n.id && entity === place.entity.id} nowhere={t("crud.removal.nowhere")} value={removal} onChange={setRemoval} />}
    </Composer>
  );
}

function GovernedDelete({ place, setup, onClose, onDone }: Props) {
  const n = place.node;
  const [reason, setReason] = useState<string | null>(null);
  const units = descendants(n).length;
  const people = direct(n);
  const blocked = units + people > 0;
  const run = useCommand({
    run: (_: undefined, key: string) => voidWorkplace(key, n.id, reason ?? undefined),
    invalidates: STRUCTURE_READS,
    announce: () => t("orgStructure.wp.deleted", { name: n.name }),
    onSuccess: onDone,
  });
  const reasonId = "wp-delete-reason";
  const ready = !blocked && (setup || reason !== null);
  return (
    <Sheet
      open
      kicker={<><MapPin size={14} aria-hidden />{[...place.path].join(" › ")}</>}
      title={t("orgStructure.wp.deleteTitle", { name: n.name })}
      onClose={onClose}
      pending={run.isPending}
      notice={<EntityError error={run.error} own={ownRefusal} />}
      consequence={
        ready ? (
          <span>{t("orgStructure.wp.deleteConsequence", { name: n.name, entity: place.entity.name })}</span>
        ) : (
          <span id={reasonId} className={blocked ? css.footWarn : css.footReason}>
            <Lock size={14} aria-hidden />
            {blocked ? t("orgStructure.wp.deleteBlocked", { depts: units, people }) : t("orgStructure.wp.deleteReasonNeeded")}
          </span>
        )
      }
      actions={
        <>
          <Button onClick={onClose}>{t("orgStructure.cancel")}</Button>
          {ready ? (
            <Button variant="danger" onClick={() => run.mutate(undefined)}><Trash2 size={16} aria-hidden />{t("orgStructure.wp.deleteTitle", { name: n.name })}</Button>
          ) : (
            <Button variant="danger" aria-disabled aria-describedby={reasonId}><Trash2 size={16} aria-hidden />{t("orgStructure.wp.deleteTitle", { name: n.name })}</Button>
          )}
        </>
      }
    >
      {!setup && <ChoiceField label={t("orgStructure.wp.deleteWhyLabel")} required options={REASONS.map((r) => ({ value: r, label: t(`orgStructure.void.${r}`) }))} value={reason} onChange={setReason} />}
    </Sheet>
  );
}
