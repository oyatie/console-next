import { t } from "@console/i18n";
import { queryView } from "../../../lib/react/query-view";
import { ExperienceSwitch } from "../../../ui/patterns/pattern-shell";
import { useDocumentsServed } from "../../../reference/authz/ui/use-documents-served";
import { lazy, Suspense, useEffect, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { getRouteApi } from "@tanstack/react-router";
import type { components } from "@console/api/schema";
import { focusSoon } from "../../../lib/react/announce";
import { QueryState } from "../../../lib/react/query-state";
import { useFreshOnArrival } from "../../../lib/react/arrival";
import { usePageActive } from "../../../lib/react/page-active";
import { freshOnOpen } from "../../../lib/query";
import { todayKst } from "../../../lib/pure/today";
import { useKeys } from "../../../lib/react/use-keys";
import { contractsQuery, employeeQuery, endOptionsQuery, eventsQuery, exitCasesQuery, factsQuery, personBindingReviewsQuery } from "../api";
import { personalFactsQuery, registerFactsQuery, rrnStatusQuery } from "../api/record";
import { assignmentsRef, entitiesRef } from "../../../reference/entity/api";
import { unitsQuery } from "../../../reference/org/api";
import { authzApplies, authzQuery, granted } from "../../../reference/authz/api";
import { cardSections } from "../domain/keys";
import { verbStates } from "../domain/lifecycle";
import type { Done } from "./person-act";
import { CardBar, CardBody } from "./card-body";
import { CardHead, type CardTab } from "./card-head";
import { chunk } from "../../../lib/chunk-guard";
import { CardActionSheets } from "./card-action-sheets";
import { CardSkeleton } from "./card-states";
import { CardTabs } from "./card-tabs";
import { useCard } from "./use-card";
import { useQuick } from "./use-quick";
import { directorySearch } from "./use-linked-account";
import { PeopleJump } from "./people-jump";
import { CardConsole } from "./card-console";
import s from "./card.module.css";

const CardPrint = lazy(() => chunk(import("./card-print")).then(m => ({ default: m.CardPrint })));

type Detail = components["schemas"]["EmployeeDetail"];
const route = getRouteApi("/app/people/$id");

/** The personnel card route (E2): loading keeps the final geometry, a person outside the reader's grant reads as not found. */
export function EmployeeCard() {
  const { id } = route.useParams();
  const [opened, setOpened] = useState<string | null>(null);
  const record = employeeQuery(id), placement = assignmentsRef(id);
  const detail = useFreshOnArrival(useQuery(record), record);
  // The card's layout depends on the reader's grant (a manager's head carries verbs and field marks): hold the skeleton
  // until /me/authz has answered, so a cold load never draws a reader's head and then grows it under the pointer.
  const authz = useQuery({ ...authzQuery, enabled: authzApplies() });
  // So are the dated facts the record's rows are drawn with (its action history: a field's "since … · promotion" line; its
  // placement history), read alongside the person: a row never grows a line under the pointer when they land.
  const events = freshOnOpen(useQuery({ ...eventsQuery(id), refetchOnMount: "always" }));
  const placed = useFreshOnArrival(useQuery(placement), placement);
  const entities = useFreshOnArrival(useQuery(entitiesRef), entitiesRef);
  const units = useQuery(unitsQuery);
  const can = granted(authz.data?.capabilities, authz.isError);
  const manage = can("employee_directory_manage", "all");
  const users = can("user_manage");
  // Contracts and end-options change the height of sections and the action row: read them before exposing controls.
  const rrn = freshOnOpen(useQuery({ ...rrnStatusQuery(id), enabled: manage, retry: false, refetchOnMount: "always" }));
  const contracts = freshOnOpen(useQuery({ ...contractsQuery(id), enabled: manage, refetchOnMount: "always" }));
  const ends = freshOnOpen(useQuery({ ...endOptionsQuery(id), enabled: manage, refetchOnMount: "always" }));
  // The key becomes known after the employee read; a cached key must fetch even when this observer was already mounted.
  const account = freshOnOpen(useQuery({ ...directorySearch(detail.data?.employee.employee_number || detail.data?.employee.name || "", true), enabled: users && !!detail.data, staleTime: 0, refetchOnMount: "always" }));
  // The exit block's first answer changes section 4's height, so it settles before the controls appear too.
  const exits = freshOnOpen(useQuery({ ...exitCasesQuery({ employeeId: id }), refetchOnMount: "always" }));
  // Open binding evidence adds the identity review chip and button to the name row (wrapping it): it lands with the head.
  const binding = useQuery({ ...personBindingReviewsQuery(id), enabled: manage });
  // The sections draw once the person's facts answer (useCard): asked for only after the record mounted, they were one
  // more wait after this one, and the sections' verbs came seconds late on a slow server.
  const personal = useQuery({ ...personalFactsQuery(id), enabled: manage, retry: false });
  const register = useQuery({ ...registerFactsQuery(id), enabled: manage, retry: false });
  const facts = useQuery({ ...factsQuery(id), enabled: manage, retry: false });
  // Only until each first answers: a read the reader may not make (403) retries behind the card, never behind the skeleton.
  const first = (q: { isPending: boolean; failureCount: number }) => q.isPending && q.failureCount === 0;
  const view = queryView(detail);
  const loading = (authzApplies() && authz.isPending) || first(events) || first(placed) || first(entities) || first(units) || (manage && (first(contracts) || first(ends) || first(exits) || first(rrn) || first(binding) || first(personal) || first(register) || first(facts))) || (users && !!detail.data && first(account));
  if (detail.isSuccess && !loading && opened !== id) setOpened(id);

  const renderBaseline = () => {
    if (view === "denied" || view === "not-found" || (detail.error && !detail.data)) return <div className={s.page}><QueryState q={detail} layout="record" back={{ to: "/people", label: t("peopleJump.keys.group.roster") }}>{() => null}</QueryState></div>;
    if (detail.isPending || (opened !== id && loading)) return <CardSkeleton />;
    return <div className={s.page}><QueryState q={detail} layout="record" back={{ to: "/people", label: t("peopleJump.keys.group.roster") }}>{(d) => <Card key={d.employee.id} d={d} />}</QueryState></div>;
  };

  return (
    <ExperienceSwitch baseline={renderBaseline}>
      {() => <CardConsole id={id} detail={detail} loading={loading} opened={opened} baseline={renderBaseline} />}
    </ExperienceSwitch>
  );
}

function Card({ d }: { d: Detail }) {
  const c = useCard(d);
  const quick = useQuick(c);
  const { act, back, tab: requestedTab = "card" } = route.useSearch();
  // Keep action hosts mounted after their first use so closing a sheet preserves its receipt.
  const [actionsOpened, setActionsOpened] = useState(Boolean(act));
  if (act && !actionsOpened) setActionsOpened(true);
  const documents = useDocumentsServed();
  const tab = requestedTab === "docs" && !documents ? "card" : requestedTab;
  const navigate = route.useNavigate();
  // The identifiers page is its own route; an exit step opens on the personnel card tab, where the exit card lives.
  const open = (next: string, from?: string) =>
    next === "identifiers" ? void navigate({ to: "/people/$id/identifiers", params: { id: d.employee.id } }) : void navigate({ search: (p) => ({ ...p, act: next, back: from, tab: next.startsWith("exit.") ? undefined : p.tab }) });
  const close = () => void navigate({ search: (p) => ({ ...p, act: undefined, back: undefined }), replace: true });
  const onTab = (x: CardTab) => void navigate({ search: (p) => ({ ...p, tab: x === "card" ? undefined : x }), replace: true });
  const go = (other: string) => void navigate({ to: "/people/$id", params: { id: other }, search: { tab: tab === "card" ? undefined : tab } });
  const [done, setDone] = useState<Done | null>(null);
  const pageActive = usePageActive();
  const [current, setCurrent] = useState("s1");
  const jumpTo = (id: string) => (setCurrent(id), focusSoon(id));
  // The head and the section chips stay in view while the record scrolls (E2/E4: the field being changed shows under
  // them); sections keep their tops clear of it when jumped to.
  const held = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const el = held.current;
    if (!el) return;
    const page = el.parentElement!;
    const ro = new ResizeObserver(() => page.style.setProperty("--record-sticky", `${el.offsetHeight + 16}px`));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  // A receipt belongs to the screen it was made on: opening a sheet or another tab closes it.
  const { dismiss } = quick;
  useEffect(() => dismiss(), [act, tab, dismiss]);
  // A recorded action lands where it is recorded: the action history, its receipt on top and focus on its row
  // (a withdrawn record is hidden by default, so the history heading takes focus instead).
  const recorded = (r: Done) => {
    if (!pageActive()) return;
    setDone(r);
    // The receipt is in place before the history mounts, so the history never opens without it and then shifts.
    requestAnimationFrame(() => {
      if (!pageActive()) return;
      void navigate({ search: (p) => ({ ...p, act: undefined, back: undefined, tab: "events" }), replace: true });
      focusSoon(`ev-${r.eventId}`, "history");
    });
  };
  // J/K walk the unit's list, 1–8 jump to a section (outside fields; spec §3, WCAG 2.1.4 single keys only there).
  const keys = useRef<{ next?: () => void; prev?: () => void; jump: (n: number) => void; history: () => void }>({ jump: () => {}, history: () => {} });
  useEffect(() => {
    keys.current.jump = (n) => {
      // A digit whose section this record does not show does nothing, whichever tab is open. A reader's record shows
      // the employment section alone.
      if (!(c.readable ? cardSections(c.records.data?.sections, documents) : [2]).includes(n)) return;
      if (tab !== "card") onTab("card");
      jumpTo(`s${n}`);
    };
    // H: the record's history (change history), where every dated fact and correction of its sections is listed.
    keys.current.history = () => onTab("ledger");
  });
  // The print view replaces the card and is no dialog, so the card's keys are not bound while it is open.
  useKeys(act === "print" ? {} : {
    "card.section": (_, n) => keys.current.jump(Number(n)),
    "card.next": () => keys.current.next?.(),
    "card.prev": () => keys.current.prev?.(),
    "card.history": () => keys.current.history(),
  });
  // The print view replaces the whole card, so its code load needs the page-shaped wait.
  if (act === "print") return <Suspense fallback={<CardSkeleton />}><CardPrint c={c} onClose={close} /></Suspense>;
  const verbs = c.editable && d.employee.status !== "EXITED" ? verbStates(d, c.events.data?.items ?? []) : [];
  return (
    <>
      <div ref={held} className={s.held}>
        <CardHead c={c} onTab={onTab} onAct={open} onGo={go} onKeys={(next, prev) => Object.assign(keys.current, { next, prev })} />
        {tab === "card" && c.manage && <CardBar c={c} current={current} onJump={jumpTo} />}
      </div>
      {actionsOpened && <CardActionSheets c={c} act={act} back={back} onClose={close} onOpen={open} onRecorded={recorded} />}
      {tab === "card" ? (
        <CardBody c={c} quick={quick} act={act} onAct={open} onTab={onTab} onJump={jumpTo} />
      ) : (
        <CardTabs c={c} tab={tab} verbs={verbs} today={todayKst()} done={done} onAct={open} onDismiss={() => setDone(null)} />
      )}
      {quick.toast}
      <PeopleJump />
    </>
  );
}
