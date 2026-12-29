// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { EMPLOYEE_STATUS, label } from "../../../lib/labels";
import { entitiesRef } from "../../../reference/entity/api";
import { entityName } from "../../../reference/entity/domain/names";
import { FilterRail } from "../../../ui/filter-rail/filter-rail";
import { STATUSES, STEPS, type HealthStatus, type HealthWork, type WorkStep } from "../domain/data-health";

export type Place = { kind: "legal_entity_id" | "workplace_id"; id: string };

/** The last one checked stays: nothing at all is not a list to work through. */
const keepsOne = <T,>(hidden: ReadonlySet<T>, value: T, of: number) => hidden.has(value) || hidden.size < of - 1;

/** Which steps, statuses and place the list is for. The counts beside a step or a place are of people, each once. */
export function HealthRail({ work, hiddenSteps, onStep, hiddenStatuses, onStatus, place, onPlace, filtered, onReset }: {
  work: HealthWork | undefined;
  hiddenSteps: ReadonlySet<WorkStep>;
  onStep: (step: WorkStep) => void;
  hiddenStatuses: ReadonlySet<HealthStatus>;
  onStatus: (status: HealthStatus) => void;
  place: Place | null;
  onPlace: (place: Place | null) => void;
  /** A figure above the list is pressed too. */
  filtered: boolean;
  onReset: () => void;
}) {
  const entities = useQuery(entitiesRef).data?.items ?? [];
  const [open, setOpen] = useState<ReadonlySet<string> | null>(null);
  const countAt = (kind: Place["kind"], id: string) =>
    work?.places.filter((p) => p[kind] === id).reduce((sum, p) => sum + p.people, 0);
  const active = hiddenSteps.size + hiddenStatuses.size + (place ? 1 : 0) + (filtered ? 1 : 0);
  const node = (kind: Place["kind"], id: string, name: string) => ({
    id,
    label: name,
    checked: place?.id === id,
    count: countAt(kind, id),
    onChange: (on: boolean) => onPlace(on ? { kind, id } : null),
  });
  return (
    <FilterRail
      label={t("dataHealth.rail.label")}
      toggleLabel={t("people.rail.toggle")}
      activeCount={active}
      groups={[
        {
          id: "steps",
          title: t("dataHealth.rail.steps"),
          items: STEPS.map((step) => ({
            id: step,
            label: t(`dataHealth.step.${step}`),
            checked: !hiddenSteps.has(step),
            count: work && (work.steps.find((s) => s.step === step)?.people ?? 0),
            onChange: () => keepsOne(hiddenSteps, step, STEPS.length) && onStep(step),
          })),
        },
        {
          id: "status",
          title: t("dataHealth.rail.status"),
          items: STATUSES.map((status) => ({
            id: status,
            label: label(EMPLOYEE_STATUS, status),
            checked: !hiddenStatuses.has(status),
            onChange: () => keepsOne(hiddenStatuses, status, STATUSES.length) && onStatus(status),
          })),
        },
      ]}
      org={entities.length > 0 ? {
        last: true,
        title: t("dataHealth.rail.places"),
        all: { label: t("people.rail.allEntities"), checked: !place, onChange: (on) => on && onPlace(null) },
        nodes: entities.map((entity, at) => {
          const expanded = open ? open.has(entity.id) : at === 0;
          return {
            ...node("legal_entity_id", entity.id, entityName(entity)),
            expanded,
            expandLabel: t(expanded ? "people.rail.collapse" : "people.rail.expand", { name: entityName(entity) }),
            onToggleExpand: () => setOpen((was) => {
              const now = new Set(was ?? entities.slice(0, 1).map((e) => e.id));
              if (!now.delete(entity.id)) now.add(entity.id);
              return now;
            }),
            children: entity.workplaces.map((w) => node("workplace_id", w.id, w.current?.name ?? w.id)),
          };
        }),
      } : undefined}
      reset={{ label: t("dataHealth.rail.clear"), disabled: active === 0, onReset }}
    />
  );
}
