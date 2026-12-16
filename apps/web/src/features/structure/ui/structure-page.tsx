import { SetupDelete, UnitEdit } from "../../../reference/org/ui/use-unit-edit";
import { useStructureEdit } from "./use-structure-gestures";
import type { OrgStructure } from "@console/api/pending";
import { lazy, Suspense, useRef, useState, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { getRouteApi } from "@tanstack/react-router";
import { todayKst } from "../../../lib/pure/today";
import { t } from "@console/i18n";
import { chunk } from "../../../lib/chunk-guard";
import { freshOnOpen, get } from "../../../lib/query";
import type { ViewCommands } from "./page-head";
import { ChartSkeleton } from "./chart-skeleton";
import { useStructure } from "./use-structure";
import { useStructureCommands } from "./use-structure-commands";
import { unitEnd } from "../api";
import { deletesAtOnce } from "../../../reference/org/domain/setup-delete";

/** The served node of `id` in the tree, with its head roles. */
const rawNode = (nodes: readonly OrgStructure["entities"][number][], id: string): OrgStructure["entities"][number] | undefined => {
  for (const n of nodes) {
    const hit = n.id === id ? n : rawNode(n.children, id);
    if (hit) return hit;
  }
  return undefined;
};

const route = getRouteApi("/app/org");
const StructureConsole = lazy(() => chunk(import("./structure-console")).then(m => ({ default: m.StructureConsole })));
/** The acts that open a proposal card (the governed path a link may name); the structure sheets take the rest. */
const PROPOSAL_ACTS: readonly string[] = ["create", "rename", "move", "dissolve", "reassign"];

/**
 * company structure (spec S1): one page, three views of the same tree and the same selection (org chart · list · outline), the
 * phase stated in the head, one toolbar for all three. An empty tenant shows the first run (S10) in the chart's place.
 * One selected workplace or department opens its panel (S5, S6) as the column beside the view, in every view, and its
 * acts open the structure sheets over the page; a proposal card a link names (`?act=create` …) takes that column instead.
 */
export function StructurePage({ proposal, panel, sheets }: {
  /** The proposal card for `?act=` (the org slice). */
  proposal: ReactNode;
  /** The side panel of the one selected box (the org and entity slices). */
  panel: (sel: string, snapshot: OrgStructure, readOnly: boolean) => ReactNode;
  /** The sheets a panel's acts open (`?act=`), over the page. */
  sheets: ReactNode;
}) {
  const search = route.useSearch();
  const [find, setFind] = useState("");
  const commands = useRef<ViewCommands>(null);
  const { view, focus, act, sel: picked } = search;
  const navigate = route.useNavigate();
  const { s, tree, ready, diff } = useStructure(search);
  const dates = freshOnOpen(useQuery({ ...get("/api/v1/org-structure/change-dates", { params: { query: { from: "0001-01-01", to: "9999-12-31", known_at: search.known_at } } }), refetchOnMount: "always" }));
  const pageRead = { ...ready, refetch: () => Promise.all([ready.refetch(), dates.refetch()]) };
  // The chart and the outline keep the latest receipt; the list shows none.
  const cmd = useStructureCommands(!s || s.readOnly, view !== "list");
  const canEdit = useStructureEdit(s?.phase === "SETUP", cmd.readOnly);
  // A place picked elsewhere (⌘K, a link) arrives as `sel` and becomes the selection; a pick from outside the chart
  // re-centres it. The values this page writes itself (one box chosen on the chart) arrive the same way, a frame or two
  // later and possibly between two clicks, so each is recognised and passed over: a Shift-click is never undone by the
  // URL catching up with the click before it.
  const [sel, setSel] = useState<ReadonlySet<string>>(() => new Set(picked ? [picked] : []));
  // A pick from outside (⌘K, a link, a sheet that lands on a unit) is brought into view on the chart in place.
  const [jump, setJump] = useState<{ id: string; n: number }>();
  // `arrived`: the URL value last seen; `own`: values written here and not yet seen; `last`: the latest one written or seen.
  const [url, setUrl] = useState<{ arrived?: string; own: readonly (string | undefined)[]; last?: string }>({ arrived: picked, own: [], last: picked });
  if (picked !== url.arrived) {
    const mine = url.own.indexOf(picked);
    // The latest write has landed (every earlier one is behind it), or an earlier one passes on its way.
    if (picked === url.last) setUrl({ arrived: picked, own: [], last: picked });
    else if (mine >= 0) setUrl({ ...url, arrived: picked, own: url.own.filter((_, i) => i !== mine) });
    else {
      setUrl({ arrived: picked, own: [], last: picked });
      setSel(new Set(picked ? [picked] : []));
      if (picked) setJump((j) => ({ id: picked, n: (j?.n ?? 0) + 1 }));
    }
  }
  // One box selected is written to the URL (`sel`), so its panel and the sheets its acts open find it; more than one
  // keeps the selection here only, and so does one gathered with Shift or Ctrl (`gather`: the start of several, so no
  // side panel opens and narrows the chart under the next click).
  const select = (next: ReadonlySet<string>, gather = false) => {
    setSel(next);
    const one = next.size === 1 && !gather ? [...next][0] : undefined;
    if (one === url.last) return;
    setUrl({ ...url, own: [...url.own, one], last: one });
    // The panel opening beside the chart relays the boxes; a box moved in the page drops focus, so it is put back
    // on the box that had it (its keys, A · M · F2 · Del, keep working).
    const had = document.activeElement?.getAttribute("role") === "treeitem" ? document.activeElement.id : undefined;
    void navigate({ search: (q) => ({ ...q, sel: one, act: undefined }), replace: true }).then(() =>
      requestAnimationFrame(() => {
        if (had && document.activeElement === document.body) document.getElementById(had)?.focus({ preventScroll: true });
      }),
    );
  };
  const proposing = Boolean(act && PROPOSAL_ACTS.includes(act) && (!s?.readOnly || (act === "create" && s?.asOf && s.asOf > todayKst() && !s.knownAt && !diff)));
  // Reserve the selected panel in the click's render, before its URL write arrives and moves the chart controls.
  const one = url.last && sel.size === 1 ? s?.byId.get(url.last) : undefined;
  const paneled = one && (one.kind === "site" || one.kind === "dept") && tree.data ? one : undefined;
  const side = proposing ? { id: "proposal", label: t("structure.side"), onClose: () => void navigate({ search: (q) => ({ ...q, act: undefined }), replace: true }), children: proposal }
    : paneled && {
        id: paneled.id,
        label: paneled.name,
        onClose: () => select(new Set()),
        // The box or row the panel was opened from, in whichever view is shown. A close from the view itself (Esc on
        // a row or box) leaves focus where it is: returning it a frame later would pull it back from the next key press.
        returnFocus: () => document.activeElement?.closest('[role="tree"], [role="grid"]') ? null
          : document.getElementById(`node-${paneled.id}`) ?? document.getElementById(`outline-${paneled.id}`) ?? document.querySelector<HTMLElement>(`[data-row-id="${CSS.escape(paneled.id)}"]`),
        children: panel(paneled.id, tree.data!, cmd.readOnly),
      };
  const onFocus = (id: string | undefined) => void navigate({ search: (q) => ({ ...q, focus: id }) });
  const erase = s?.phase === "SETUP" && canEdit ? (id: string) => {
    const n = s.byId.get(id);
    if (!n || n.kind !== "dept") return;
    // Read fresh: a transfer scheduled into it since the chart was read keeps the sheet.
    void unitEnd(id).then((end) => (deletesAtOnce(end, rawNode(tree.data?.entities ?? [], id) ?? {}) ? end : null), () => null).then((end) => {
      if (!end) return void navigate({ search: (q) => ({ ...q, sel: id, act: "dept-delete", kind: undefined }) });
      // As the delete sheet did: the department's parent is chosen in its place.
      select(new Set(n.parentId ? [n.parentId] : []));
      cmd.apply({ ops: [{ op: "DISSOLVE", org_unit_id: n.id, expected_version: end.version }], message: t("structure.receipt.deleted", { name: n.name }) });
    });
  } : undefined;
  return (
    <UnitEdit.Provider value={canEdit}>
    <SetupDelete.Provider value={erase}>
      <Suspense fallback={<ChartSkeleton />}>
        <StructureConsole
          s={s}
          view={view}
          cmd={cmd}
          pageRead={pageRead}
          dates={dates}
          diff={diff}
          find={find}
          onFind={setFind}
          commands={commands}
          inline={canEdit}
          focus={focus}
          act={act}
          jump={jump}
          sel={sel}
          onSelect={select}
          onFocus={onFocus}
          proposing={proposing}
          proposal={proposal}
          side={side}
          sheets={sheets}
        />
      </Suspense>
    </SetupDelete.Provider>
    </UnitEdit.Provider>
  );
}
