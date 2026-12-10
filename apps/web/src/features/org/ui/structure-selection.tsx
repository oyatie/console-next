import { useQuery } from "@tanstack/react-query";
import { useReleaseToggle } from "../../../lib/release-toggles";
import { QueryState } from "../../../lib/react/query-state";
import type { ReactNode } from "react";
import { getRouteApi } from "@tanstack/react-router";
import type { OrgStructure } from "@console/api/pending";
import { unitsQuery } from "../../../reference/org/api";
import type { StructureAct } from "../../../reference/org/domain/structure";
import { useStructure } from "../../../reference/org/ui/use-structure";
import { useStructureSlots } from "../../../reference/org/ui/use-structure-slots";
import { DeptPanel } from "./dept-panel";
import { DissolvedDeptPanel } from "./dissolved-dept-panel";

const route = getRouteApi("/app/org");

/**
 * The selection's side panel on the company structure page: a workplace (by its id or its own unit's; the panel
 * comes from the page's slots), an active department, or a dissolved department with undo-dissolve history.
 */
export function StructurePanel({ sel, snapshot, readOnly = snapshot?.read_only ?? false, fallback }: { sel?: string; snapshot?: OrgStructure; readOnly?: boolean; fallback?: ReactNode }) {
  const navigate = route.useNavigate();
  const slots = useStructureSlots();
  const s = useStructure(sel, snapshot);
  const reactivateEnabled = useReleaseToggle("org-unit-reactivate");
  const units = useQuery({ ...unitsQuery, enabled: reactivateEnabled && !snapshot && !!sel && !s.at });
  const asOf = { as_of: snapshot?.as_of, known_at: snapshot?.known_at ?? undefined };
  const close = () => void navigate({ search: (x) => ({ ...x, sel: undefined, act: undefined }), replace: true });
  const onAct = (act: StructureAct) => void navigate({ search: (x) => ({ ...x, act }) });
  if (s.at?.kind === "workplace" && slots) return <div key={s.at.node.id}>{slots.workplacePanel({ place: s.at, tenant: s.tenant, setup: s.setup, onClose: close, onAct, ...asOf, readOnly })}</div>;
  if (s.at?.kind === "dept") return <DeptPanel key={s.at.node.id} place={s.at} setup={s.setup} onClose={close} {...asOf} readOnly={readOnly} />;
  if (!snapshot && sel) {
    if (reactivateEnabled) {
      const allUnits = units.data?.items ?? [];
      const dissolved = allUnits.find(u => u.id === sel && u.status === "DISSOLVED" && u.kind !== "SITE" && u.kind !== "COMPANY");
      if (dissolved) {
        return <DissolvedDeptPanel key={dissolved.id} unit={dissolved} units={allUnits} setup={s.setup} onClose={close} readOnly={readOnly} />;
      }
    }
    return <QueryState q={s.q} layout="record">{() => fallback}</QueryState>;
  }
  return fallback;
}
