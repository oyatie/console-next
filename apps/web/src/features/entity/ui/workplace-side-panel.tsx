import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { MapPin } from "lucide-react";
import type { LegalEntity, Workplace } from "@console/api/pending";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { labeled, RECORD_STATUS } from "../../../lib/labels";
import { freshOnOpen } from "../../../lib/query";
import { QueryState } from "../../../lib/react/query-state";
import { Skeleton } from "../../../ui/skeleton/skeleton";
import { Chip } from "../../../ui/chip";
import { entityQuery, kindsQuery, workplaceEndQuery, workplaceHistoryQuery } from "../api";
import { workplaceName } from "../domain/view";
import { History } from "./history-tab";
import { descendants, direct } from "../../../reference/org/domain/structure";
import type { WorkplacePanelProps } from "../../../reference/org/ui/use-structure-slots";
import { kindName } from "../present";
import { FullIcon, PanelShell, Sec, Stats } from "../../../reference/org/ui/panel-shell";
import { WorkplaceInsurance } from "./workplace-insurance-table";
import { Members } from "../../../reference/org/ui/structure-members";
import { WorkplaceActions } from "./workplace-actions";
import { WorkplaceClosureFilings } from "./workplace-closure-filings";
import { WorkplaceFacts } from "./workplace-facts";
import { lockOf, RecordLockProvider } from "./use-record-lock";

/** A workplace beside the chart (S5-panel): its numbers, facts with their verbs, social insurance, people, actions and history. */
export function WorkplaceSidePanel({ place, tenant, setup, onClose, onAct, as_of, known_at, readOnly = false }: WorkplacePanelProps) {
  const q = useQuery(entityQuery(place.entity.id, { as_of, known_at }));
  return (
    <QueryState q={q}>
      {(e) => {
        const w = e.workplaces.find((x) => x.id === place.node.id);
        return w ? <RecordLockProvider value={readOnly ? "asof" : lockOf(e)}><Body e={e} w={w} place={place} tenant={tenant} setup={setup} onClose={onClose} onAct={onAct} as_of={as_of} known_at={known_at} readOnly={readOnly || Boolean(e.read_only)} /></RecordLockProvider> : null;
      }}
    </QueryState>
  );
}

function Body({ e, w, place, setup, onClose, onAct, as_of, known_at, readOnly = false }: WorkplacePanelProps & { e: LegalEntity; w: Workplace }) {
  const kinds = useQuery(kindsQuery).data?.items;
  const history = useQuery({ ...workplaceHistoryQuery(w.id), retry: false, select: (data) => ({ ...data, items: data.items.filter((r) => (!as_of || r.effective_from <= as_of) && (!known_at || Date.parse(r.recorded_at) <= Date.parse(known_at))) }) });
  // The end options decide which end actions it draws, and its delete sheet reads them again: drawn from an earlier
  // answer, the panel grew an action behind the sheet when the new one landed. It opens once a fresh answer is in.
  const acts = !readOnly && w.can_manage;
  const end = freshOnOpen(useQuery({ ...workplaceEndQuery(w.id), refetchOnMount: "always", retry: false, enabled: acts }));
  if (acts && end.isPending) return <Skeleton bones={["line"]} label={t("common.loading")} />;
  const n = place.node;
  const name = readOnly ? n.name : workplaceName(w);
  const st = labeled(RECORD_STATUS, w.current?.status ?? "CONTINUING");
  return (
    <PanelShell
      crumb={[...place.path, name]}
      icon={<MapPin size={18} aria-hidden />}
      title={name}
      chips={
        <>
          {w.kind_code && <Chip>{kindName(kinds, w.kind_code)}</Chip>}
          <Chip tone={st.tone}>{st.label}</Chip>
          {as_of && <Chip>{t("orgStructure.asOf", { date: fmtDate(as_of) })}</Chip>}
        </>
      }
      open={<Link to="/org/entities/$id" params={{ id: e.id }} search={{ wp: w.id, as_of, known_at }} className="btn btn--ghost" aria-label={t("orgStructure.openFull", { name })}><FullIcon /></Link>}
      anchors={[
        { id: "wp-basic", label: t("orgStructure.tab.basic") },
        { id: "wp-insurance", label: t("workplace.field.insurance") },
        ...(!readOnly ? [{ id: "wp-actions", label: t("orgStructure.tab.actions") }] : []),
        { id: "wp-people", label: t("orgStructure.tab.people") },
        { id: "wp-history", label: t("orgStructure.tab.history", { count: history.data?.items.length ?? 0 }) },
      ]}
      onClose={onClose}
    >
      <Sec id="wp-basic" title={t("orgStructure.tab.basic")}>
        <Stats
          items={[
            { label: t("orgStructure.stat.people"), value: n.headcount },
            { label: t("orgStructure.stat.siteDirect"), value: direct(n) },
            { label: t("orgStructure.stat.depts"), value: descendants(n).length },
          ]}
        />
        <WorkplaceFacts e={e} w={w} place={place} onAct={onAct} />
      </Sec>
      <Sec id="wp-insurance" title={t("orgStructure.wp.insurance")}>
        <WorkplaceInsurance e={e} w={w} />
      </Sec>
      {!readOnly && <Sec id="wp-actions" title={t("orgStructure.tab.actions")}>
        {w.can_manage ? <WorkplaceActions place={place} setup={setup} onAct={onAct} /> : <p className="muted">{t("entityOps.lock.reachWorkplace")}</p>}
      </Sec>}
      <Sec id="wp-people" title={t("orgStructure.wp.people", { count: direct(n) })}>
        <Members unitId={n.org_unit_id} total={n.headcount} expected={direct(n)} as_of={as_of} known_at={known_at} />
      </Sec>
      {w.can_manage && !readOnly && <WorkplaceClosureFilings workplaceId={w.id} closed={Boolean(w.closed_on)} />}
      <Sec id="wp-history" title={t("entity.history.title")}>
        <History target={{ id: e.id, wp: w.id }} q={history} subject={name} />
      </Sec>
    </PanelShell>
  );
}
