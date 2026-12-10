import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { branchesQuery } from "../../../reference/org/api";
import { treeQuery } from "../api";
import { ScopePickerConsole } from "./scope-picker-console";
import s from "./records.module.css";

const ALL_KEY = "__all__";

/** The workplace a records view shows (labelled "unit", never a second "scope" beside the topbar's): every workplace in reach. */
export function ScopePicker({ value, onChange, compact }: { value?: string; onChange: (id: string | undefined) => void; compact?: boolean }) {
  const tree = useQuery(treeQuery());
  const treePlaces = (tree.data?.nodes ?? []).filter((n) => n.kind === "WORKPLACE");
  const branches = useQuery({
    ...branchesQuery,
    enabled: Boolean(tree.data && !tree.error && treePlaces.length === 0),
  });
  const activeBranches = (branches.data ?? []).filter((b) => !b.deactivated_at);
  const places: { id: string; label: string }[] =
    treePlaces.length > 0
      ? treePlaces.map((n) => ({ id: n.id, label: t("attendanceRecords.scope.place", { name: n.name, count: n.people }) }))
      : activeBranches.map((b) => ({ id: b.id, label: b.name }));
  const allLabel =
    tree.data && !tree.error && places.length > 0
      ? t("attendanceRecords.scope.all", { count: places.length })
      : t("attendanceRecords.scope.allUnknown");
  const consoleOptions = [
    ...(value && !places.some((n) => n.id === value)
      ? [{ id: value, label: t(tree.isPending ? "common.loading" : "attendanceRecords.scope.unavailable") }]
      : []),
    { id: ALL_KEY, label: allLabel },
    ...places,
  ];
  return (
    <div className={compact ? s.scopeCompact : s.scopeSelect}>
      <ScopePickerConsole
        compact={compact}
        value={value}
        allKey={ALL_KEY}
        allLabel={allLabel}
        options={consoleOptions}
        onChange={onChange}
      />
    </div>
  );
}
