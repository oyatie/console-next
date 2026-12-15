import { getRouteApi } from "@tanstack/react-router";
import { myAccessQuery } from "../reference/authz/api";
import { accessRefusal } from "../reference/authz/domain/access";
import { AccessGate } from "../reference/authz/ui/access-gate";
import { useQuery } from "@tanstack/react-query";
import { lazy, Suspense } from "react";
import { chunk } from "../lib/chunk-guard";
import { useFreshOnArrival } from "../lib/react/arrival";
import { StructurePanel } from "../features/org/ui/structure-selection";
import { StructurePage } from "../features/structure/ui/structure-page";
import { unitsQuery } from "../reference/org/api";
import { StructureSlots, type StructureSlotsValue } from "../reference/org/ui/use-structure-slots";

const WorkplaceSidePanel = lazy(() => chunk(import("../features/entity/ui/workplace-side-panel")).then(m => ({ default: m.WorkplaceSidePanel })));
const WorkplaceSheet = lazy(() => chunk(import("../features/entity/ui/workplace-sheets")).then(m => ({ default: m.WorkplaceSheet })));
const ProposeSlot = lazy(() => chunk(import("../features/org/ui/propose-card")).then(m => ({ default: m.ProposeSlot })));
const StructureSheets = lazy(() => chunk(import("../features/org/ui/structure-sheets")).then(m => ({ default: m.StructureSheets })));

const slots: StructureSlotsValue = {
  workplacePanel: (p) => <Suspense fallback={null}><WorkplaceSidePanel {...p} /></Suspense>,
  workplaceSheet: (p) => <Suspense fallback={null}><WorkplaceSheet {...p} /></Suspense>,
};

/** A proposal card for `?act=` (the org slice's governed path, kept for links that name one). */
function Proposal() {
  // Units a command changed since they were cached are read again first, so the card never opens on a stale tree.
  const units = useFreshOnArrival(useQuery(unitsQuery), unitsQuery);
  return <Suspense fallback={null}><ProposeSlot units={units.data?.items ?? []} /></Suspense>;
}

/**
 * /org: the company structure chart (structure slice) composed with the selection's side panel and the structure
 * sheets (org slice, the entity slice's workplace panel and sheets through the slots) and the proposal card a link may name. Routes compose slices; slices never import each other.
 */
const route = getRouteApi("/app/org");
const WORKPLACE_EDIT = { domain: "org", level: "edit" } as const;
export function OrgScreen() {
  const { act } = route.useSearch();
  const access = useQuery(myAccessQuery);
  const content = (
    <StructureSlots.Provider value={slots}>
      <StructurePage
        proposal={<Proposal />}
        panel={(sel, snapshot, readOnly) => <StructurePanel sel={sel} snapshot={snapshot} readOnly={readOnly} />}
        sheets={act && <Suspense fallback={null}><StructureSheets /></Suspense>}
      />
    </StructureSlots.Provider>
  );
  // The route's own gate has read these grants and shows their notices; a workplace sheet's gate stands only to refuse.
  const refused = act?.startsWith("wp-") && (!access.data || accessRefusal(access.data, WORKPLACE_EDIT) !== null);
  return refused ? <AccessGate {...WORKPLACE_EDIT} layout="grid">{content}</AccessGate> : content;
}
