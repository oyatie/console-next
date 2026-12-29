import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { branchesQuery } from "../../../reference/org/api";
import { ScopePickerConsole } from "./scope-picker-console";
import { useAttendanceRights, useScheduleTree } from "./use-attendance-rights";
import s from "./records.module.css";

const ALL_KEY = "__all__";
const ENTITY_PREFIX = "entity:";

export type ScopeSelection =
  | { kind: "ALL" }
  | { kind: "LEGAL_ENTITY"; id: string }
  | { kind: "WORKPLACE"; id: string };

/** The legal entity or workplace a records view shows (labelled "unit", never a second "scope" beside the topbar's): every unit in reach. */
export function ScopePicker({
  value,
  entityId,
  onChange,
  onSelectScope,
  compact,
  includeEntities = false,
}: {
  value?: string;
  entityId?: string;
  onChange: (id: string | undefined) => void;
  onSelectScope?: (scope: ScopeSelection) => void;
  compact?: boolean;
  includeEntities?: boolean;
}) {
  const { schedules } = useAttendanceRights();
  const tree = useScheduleTree();
  const nodes = Array.isArray(tree.data?.nodes) ? tree.data.nodes : [];
  const treeEntities = includeEntities ? nodes.filter((n) => n.kind === "LEGAL_ENTITY") : [];
  const treePlaces = nodes.filter((n) => n.kind === "WORKPLACE");
  const branches = useQuery({
    ...branchesQuery,
    enabled: Boolean(tree.data && !tree.error && treePlaces.length === 0),
  });
  const activeBranches = (branches.data ?? []).filter((b) => !b.deactivated_at);
  const places: { id: string; label: string }[] =
    treePlaces.length > 0
      ? treePlaces.map((n) => ({ id: n.id, label: t("attendanceRecords.scope.place", { name: n.name, count: n.people }) }))
      : activeBranches.map((b) => ({ id: b.id, label: b.name }));
  const scopedOptions: { id: string; label: string }[] =
    treeEntities.length > 0
      ? [
          ...treeEntities.flatMap((entity) => [
            { id: `${ENTITY_PREFIX}${entity.id}`, label: t("attendance.scope.entityOption", { name: entity.name, count: entity.people }) },
            ...treePlaces
              .filter((place) => place.parent_id === entity.id)
              .map((place) => ({ id: place.id, label: t("attendanceRecords.scope.place", { name: place.name, count: place.people }) })),
          ]),
          ...treePlaces
            .filter((place) => !treeEntities.some((entity) => entity.id === place.parent_id))
            .map((place) => ({ id: place.id, label: t("attendanceRecords.scope.place", { name: place.name, count: place.people }) })),
        ]
      : places;
  const allLabel =
    tree.data && !tree.error && places.length > 0
      ? t("attendanceRecords.scope.all", { count: places.length })
      : t("attendanceRecords.scope.allUnknown");
  const selectedKey = includeEntities && entityId ? `${ENTITY_PREFIX}${entityId}` : value;
  const consoleOptions = [
    ...(selectedKey && !scopedOptions.some((n) => n.id === selectedKey)
      ? [{ id: selectedKey, label: t(tree.isPending ? "common.loading" : "attendanceRecords.scope.unavailable") }]
      : []),
    { id: ALL_KEY, label: allLabel },
    ...scopedOptions,
  ];
  const handleSelect = (next: string | undefined) => {
    if (!next) {
      if (onSelectScope) onSelectScope({ kind: "ALL" });
      else onChange(undefined);
      return;
    }
    if (next.startsWith(ENTITY_PREFIX)) {
      const id = next.slice(ENTITY_PREFIX.length);
      if (onSelectScope) onSelectScope({ kind: "LEGAL_ENTITY", id });
      else onChange(undefined);
      return;
    }
    if (onSelectScope) onSelectScope({ kind: "WORKPLACE", id: next });
    else onChange(next);
  };
  // A team is the whole range of whoever has only one: there is nothing to choose.
  if (!schedules) return null;
  return (
    <div className={compact ? s.scopeCompact : s.scopeSelect}>
      <ScopePickerConsole
        compact={compact}
        value={selectedKey}
        allKey={ALL_KEY}
        allLabel={allLabel}
        options={consoleOptions}
        onChange={handleSelect}
      />
    </div>
  );
}
