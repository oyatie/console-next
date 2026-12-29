import { lazy, Suspense, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { getRouteApi, Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { chunk } from "../../lib/chunk-guard";
import { QueryState } from "../../lib/react/query-state";
import { queryView, type ReadState } from "../../lib/react/query-view";
import { ToggleButton } from "../../ui/button/button";
import { ApiError, authzQuery, myAccessQuery } from "../../reference/authz/api";
import { useManagedLogins } from "../../reference/authz/ui/use-managed-logins";
import { operationAccess } from "../../reference/authz/domain/operation-access";
import { useReleaseToggle } from "../../lib/release-toggles";
import { PeopleHead } from "./ui/people-head";
import { RosterPage } from "./ui/roster-page";
import s from "./ui/roster.module.css";
import { PEOPLE_TABS, type PeopleTab } from "./domain/people-tabs";
import type { ExitFilter } from "./api";
import { useTabSearch } from "../../lib/react/use-tab-search";
import { Page } from "../../ui/page/page";
import { PageTabs } from "../../ui/tabs/page-tabs";
import { PeoplePageTabs } from "./ui/people-page-tabs";
import { AppointmentsContent } from "./ui/use-bulk-composer";
import { ReadSkeleton } from "../../ui/skeleton/skeleton";
import { AccessGate } from "../../reference/authz/ui/access-gate";
import { accessRefusal, type AccessRequirement } from "../../reference/authz/domain/access";
import { namesBeyondDirectory, peopleNamesAccess } from "../../reference/authz/domain/people-names";
import { joinLate } from "../../lib/query";

type PeopleView = "employees" | "accounts" | "names";

const ExitCaseListContent = lazy(() => chunk(() => import("./ui/exit-list")).then(module => ({ default: module.ExitCaseListContent })));
const Accounts = lazy(() => chunk(() => import("./Accounts")).then(module => ({ default: module.Accounts })));
const AccountsConsole = lazy(() => chunk(() => import("./ui/accounts-console")).then(module => ({ default: module.AccountsConsole })));
const PeopleNames = lazy(() => chunk(() => import("./ui/people-names")).then(module => ({ default: module.PeopleNames })));
const UnplacedRoster = lazy(() => chunk(() => import("./ui/unplaced-roster")).then(module => ({ default: module.UnplacedRoster })));

/**
 * The People page's URL: the view, the selected row, and the roster's filters (`status`: a status or "all",
 * nothing = current staff; `review`: comma-joined attention chips, see domain/roster.ts). The search term (a
 * person's name or number) stays out of the URL and so out of history. `bulk=paste` opens the bulk sheet from a paste.
 */
export type PeopleSearch = {
  tab?: PeopleTab;
  exitStatus?: ExitFilter;
  placement?: "unplaced";
  sel?: string;
  sel2?: string;
  view?: PeopleView;
  unit?: string;
  ids?: string;
  status?: string;
  sort?: string;
  review?: string;
  inProbation?: boolean;
  addressMissing?: boolean;
  hiredFrom?: string;
  hiredTo?: string;
  bulk?: "paste" | "logins";
};

const route = getRouteApi("/app/people");

export function People() {
  const tabs = useTabSearch(PEOPLE_TABS);
  const { exitStatus, view } = route.useSearch();
  const { peopleAccess } = route.useRouteContext();
  const navigate = route.useNavigate();
  const accountsD = useReleaseToggle("people-accounts-d");
  const access = useQuery(myAccessQuery).data;
  // A holder of an exit, salary account or appointment line finds their people here without reading the directory.
  const names = access && accessRefusal(access, peopleNamesAccess) === null && (view === "names" || (view !== "accounts" && accessRefusal(access, peopleAccess.roster) !== null));
  const accountsPage = (
    <Page floorplan="P-01" head={{ title: t("roster.head.title"), titleId: "people-title" }}>
      <PageTabs {...tabs} label={t("roster.head.title")} items={PEOPLE_TABS.map(({ id }) => ({ id, label: t(`roster.page.${id}`) }))}>
        {selected => (
          <Suspense fallback={<ReadSkeleton layout="list" />}>
            {selected === "roster" && <AccessGate {...peopleAccess.roster} layout="list"><PeopleDirectory /></AccessGate>}
            {selected === "appointments" && <AppointmentsContent />}
            {selected === "exits" && <AccessGate {...peopleAccess.exits} layout="list"><ExitCaseListContent status={exitStatus} onStatus={status => void navigate({ search: previous => ({ ...previous, exitStatus: status }), replace: true })} /></AccessGate>}
          </Suspense>
        )}
      </PageTabs>
    </Page>
  );
  const currentTab: PeopleTab = tabs.selected === "appointments" || tabs.selected === "exits" ? tabs.selected : "roster";
  const pageTabs = <PeoplePageTabs current={currentTab} onRoute="/people" />;

  return currentTab === "roster" && view === "accounts" && !accountsD ? (
    accountsPage
  ) : (
    <div className={s.tabHost} data-page-view={currentTab}>
      <Suspense fallback={<ReadSkeleton layout="list" />}>
        {currentTab === "roster" && names && <PeopleNames tabs={pageTabs} />}
        {currentTab === "roster" && !names && (
          <ConsoleTabGate tabs={pageTabs} need={peopleAccess.roster}>
            <PeopleDirectory tabs={pageTabs} />
          </ConsoleTabGate>
        )}
        {currentTab === "appointments" && <AppointmentsContent tabs={pageTabs} routePath="/people" />}
        {currentTab === "exits" && (
          <ConsoleTabGate tabs={pageTabs} need={peopleAccess.exits}>
            <ExitCaseListContent
              tabs={pageTabs}
              status={exitStatus}
              onStatus={status => void navigate({ search: previous => ({ ...previous, exitStatus: status }), replace: true })}
            />
          </ConsoleTabGate>
        )}
      </Suspense>
    </div>
  );
}

function ConsoleTabGate({ tabs, need, children }: { tabs: ReactNode; need: AccessRequirement; children: ReactNode }) {
  const access = useQuery(myAccessQuery);
  const view = queryView(access);
  const code = access.data && view !== "denied" && view !== "not-found" ? accessRefusal(access.data, need) : null;
  const reference = access.error instanceof ApiError ? access.error.operationId : undefined;
  const q = code ? { ...access, error: new ApiError(403, code, "", [], reference, false) } : access;
  if (q.data === undefined || q.error) {
    return (
      <>
        {tabs}
        <QueryState q={q} layout="list" need={need}>{() => null}</QueryState>
      </>
    );
  }
  return <>{children}</>;
}

/**
 * Employees (the roster) or accounts, decided by the server's effective access read: the one the page's gate admitted
 * the reader with, re-read on every open. The capability list cached at sign-in can predate a grant.
 */
export function PeopleDirectory({ tabs }: { tabs?: ReactNode } = {}) {
  const { view: asked, sel } = route.useSearch();
  const { peopleAccess } = route.useRouteContext();
  const navigate = route.useNavigate();
  const accountsD = useReleaseToggle("people-accounts-d");
  const authz = useQuery(authzQuery);
  const logins = useManagedLogins();
  const access = useQuery(myAccessQuery);
  const code = access.data ? accessRefusal(access.data, peopleAccess.roster) : null;
  const manage = Boolean(access.data && accessRefusal(access.data, operationAccess["POST /api/v1/employees"]) === null);
  const view = asked ?? "employees";
  const onView = (v: PeopleView) => void navigate({ search: (prev) => ({ ...prev, view: v === "accounts" ? v : undefined, sel: undefined, sel2: undefined }), replace: true });
  const head = (actions?: ReactNode, available = true) => <PeopleHead view={view} directory={available} onView={onView}>{actions}</PeopleHead>;
  // Not before both reads land (a fresh load): the roster's select column and its commands (some still read the
  // capability list) would appear after its rows and push every column aside.
  const reference = access.error instanceof ApiError ? access.error.operationId : undefined;
  const state: ReadState = code ? { ...access, error: new ApiError(403, code, "", [], reference, false) } : [access, authz].find(q => q.isPending || q.error) ?? access;
  return (
    <>
      {tabs && (state.isPending || state.error) ? tabs : null}
      <QueryState q={state} layout="list" need={peopleAccess.roster}>{() => {
      // Reading the accounts takes the right to invite them; the way back is there for whoever came by a link.
      const switcher = (logins !== null || view === "accounts") && (
        <div role="group" aria-label={t("people.tabs")} className="row">
          {(["employees", "accounts"] as const).map((v) => (
            <ToggleButton key={v} size="sm" pressed={view === v} onClick={() => onView(v)}>{t(v === "employees" ? "people.tab.employees" : "people.tab.accounts")}</ToggleButton>
          ))}
        </div>
      );
      if (view === "employees") return <Directory manage={manage} switcher={switcher} tabs={tabs} />;
      if (accountsD) return <AccountsConsole tabs={tabs} switcher={switcher} sel={sel} />;
      return <div className="page"><Accounts head={(available, search) => head(search, available)} sel={sel} /></div>;
      }}</QueryState>
    </>
  );
}

function Directory({ tabs, ...props }: Parameters<typeof RosterPage>[0]) {
  const { peopleAccess } = route.useRouteContext();
  const unplaced = route.useSearch().placement === "unplaced";
  const access = useQuery({ ...myAccessQuery, enabled: joinLate(unplaced) });
  const refused = access.data && accessRefusal(access.data, peopleAccess.unplaced) !== null;
  if (unplaced && !refused) {
    return (
      <>
        {tabs}
        <UnplacedRoster {...props} />
      </>
    );
  }
  return <RosterPage {...props} tabs={tabs} notice={unplaced ? t("roster.unplaced.unavailable") : access.data && namesBeyondDirectory(access.data) ? <Link to="/people" search={{ view: "names" }}>{t("people.names.beyond")}</Link> : undefined} />;
}
