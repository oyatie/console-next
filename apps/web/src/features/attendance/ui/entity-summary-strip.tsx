// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { ToggleButton } from "../../../ui/button/button";
import type { ScheduleTree } from "../api";
import type { ScopeSelection } from "./scope-picker";
import s from "./attendance-console.module.css";

type TreeNode = ScheduleTree["nodes"][number];

/** Compact legal-entity roll-up chips for switching or inspecting attendance across entities. */
export function EntitySummaryStrip({
  entities,
  activeEntityId,
  hasWorkplaceFilter,
  onSelect,
}: {
  entities: readonly TreeNode[];
  activeEntityId?: string;
  hasWorkplaceFilter?: boolean;
  onSelect: (scope: ScopeSelection) => void;
}) {
  if (entities.length === 0) return null;
  const totalPeople = entities.reduce((sum, node) => sum + node.people, 0);
  return (
    <div className={s.entityStrip} role="group" aria-label={t("attendance.scope.entitiesLabel")}>
      {entities.length > 1 ? (
        <ToggleButton
          size="sm"
          look="chip"
          pressed={!activeEntityId && !hasWorkplaceFilter}
          onClick={() => onSelect({ kind: "ALL" })}
          className={s.nowrap}
        >
          {t("attendance.scope.allEntities", { count: totalPeople })}
        </ToggleButton>
      ) : null}
      {entities.map(entity => {
        const active = activeEntityId === entity.id;
        return (
          <ToggleButton
            key={entity.id}
            size="sm"
            look="chip"
            pressed={active}
            onClick={() => onSelect(active ? { kind: "ALL" } : { kind: "LEGAL_ENTITY", id: entity.id })}
            className={s.nowrap}
          >
            {t("attendanceRecords.scope.place", { name: entity.name, count: entity.people })}
          </ToggleButton>
        );
      })}
    </div>
  );
}
