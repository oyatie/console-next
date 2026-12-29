import type { QueryClient } from "@tanstack/react-query";
import { createElement } from "react";
import { ReadSkeleton } from "../ui/skeleton/skeleton";
import { peopleReadAccess, readRequirement } from "./route-reads";
import { createRoute, lazyRouteComponent, notFound } from "@tanstack/react-router";
import { chunk } from "../lib/chunk-guard";
import { released, releaseTogglesRead } from "../lib/release-toggles";
import type { PeopleSearch } from "../features/people/People";
import type { ExitFilter } from "../features/people/api";
import { accountsSearch, type AccountsSearch } from "../features/people/domain/accounts";
import { parsePeopleTab, parseExitFilter } from "../features/people/domain/people-tabs";
import { app, day, gridDays, screen, str } from "./app";

const unplaced = createRoute({ getParentRoute: () => app, path: "/people/unplaced", staticData: { access: readRequirement("/people/unplaced"), floorplan: "P-03" }, component: lazyRouteComponent(screen(() => import("../features/people/ui/unplaced-page")), "UnplacedPage") });
const bulk = createRoute({ getParentRoute: () => app, path: "/people/bulk", staticData: { access: readRequirement("/people/bulk"), floorplan: "P-04", pattern: "wizard" }, component: lazyRouteComponent(screen(() => import("../features/people/ui/bulk-page")), "BulkPage") });
const run = createRoute({ getParentRoute: () => app, path: "/people/run", staticData: { access: readRequirement("/people/run"), floorplan: "P-04", pattern: "wizard" }, component: lazyRouteComponent(screen(() => import("../features/people/ui/register-run-page")), "RegisterRunPage") });
// Appointment notices (spec E5-notice): made from a bulk batch (or named events), then read and printed as a document.
const notices = createRoute({ getParentRoute: () => app, path: "/people/notices", staticData: { access: readRequirement("/people/notices"), floorplan: "P-01", pattern: "list-record" }, component: lazyRouteComponent(screen(() => import("../features/people/ui/notice-list-page")), "NoticeListPage") });
const noticeNew = createRoute({
  getParentRoute: () => app,
  path: "/people/notices/new", staticData: { access: readRequirement("/people/notices/new"), floorplan: "P-04", pattern: "wizard" },
  validateSearch: (s: Record<string, unknown>): { batch?: string; events?: string; count?: number } => ({ batch: str(s.batch), events: str(s.events), count: typeof s.count === "number" ? s.count : undefined }),
  component: lazyRouteComponent(screen(() => import("../features/people/ui/notice-new-page")), "NoticeNewPage"),
});
const notice = createRoute({ getParentRoute: () => app, path: "/people/notices/$noticeId", staticData: { access: "signed-in", floorplan: "P-02", pattern: "record" }, component: lazyRouteComponent(screen(() => import("../features/people/ui/notice-page")), "NoticePage") });
const certificates = createRoute({ getParentRoute: () => app, path: "/people/certificates", staticData: { access: readRequirement("/people/certificates"), floorplan: "P-01", pattern: "list-record" }, validateSearch: (s: Record<string, unknown>): { employee?: string } => ({ employee: str(s.employee) }), component: lazyRouteComponent(screen(() => import("../features/people/ui/certificates-page")), "CertificatesPage") });
const certificate = createRoute({ getParentRoute: () => app, path: "/people/certificates/$certificateId", staticData: { access: "signed-in", floorplan: "P-02", pattern: "record" }, remountDeps: ({ params }) => params.certificateId, component: lazyRouteComponent(screen(() => import("../features/people/ui/certificate-page")), "CertificatePage") });
const renew = createRoute({ getParentRoute: () => app, path: "/people/renew", staticData: { access: readRequirement("/people/renew"), floorplan: "P-04", pattern: "wizard" }, component: lazyRouteComponent(screen(() => import("../features/people/ui/renew-page")), "RenewPage") });
const grid = createRoute({ getParentRoute: () => app, path: "/people/grid", staticData: { access: readRequirement("/people/grid"), floorplan: "P-04", pattern: "wizard" }, component: lazyRouteComponent(screen(() => import("../features/people/ui/grid-page")), "GridPage") });
const CARD_TABS = ["events", "docs", "ledger", "access"] as const;
type CardTab = (typeof CARD_TABS)[number];

// BW-15: the unlock request under review lives in the URL (Home's unlock queue opens it); `unlock` opens one lock's
// unlock (a closed attendance month links to the lock behind its close); a person's days with it are where it leads on to.
const periodLocks = createRoute({ getParentRoute: () => app, path: "/people/period-locks", staticData: { access: readRequirement("/people/period-locks"), floorplan: "P-05", pattern: "settings" }, validateSearch: (s: Record<string, unknown>): { review?: string; unlock?: string; row?: string; from?: string; to?: string } => ({ review: str(s.review), unlock: str(s.unlock), ...gridDays(s) }), component: lazyRouteComponent(screen(() => import("../features/periods/ui/period-lock-page")), "PeriodLockPage") });
const peopleImport = createRoute({ getParentRoute: () => app, path: "/people/import", staticData: { access: readRequirement("/people/import"), floorplan: "P-04", pattern: "wizard" }, errorComponent: lazyRouteComponent(() => chunk(import("../lib/react/route-error")), "RouteError"), validateSearch: (s: Record<string, unknown>): { mode?: "paste" | "sheet"; run?: string } => ({ mode: s.mode === "paste" || s.mode === "sheet" ? s.mode : undefined, run: str(s.run) }), component: lazyRouteComponent(screen(() => import("../features/import/ui/import-page")), "ImportPage") });
const peopleRecordsImport = createRoute({ getParentRoute: () => app, path: "/people/records/import", staticData: { access: readRequirement("/people/records/import"), floorplan: "P-04", pattern: "wizard" }, component: lazyRouteComponent(screen(() => import("../features/people/ui/records-import-page")), "RecordsImportPage") });
const dataHealth = createRoute({ getParentRoute: () => app, path: "/people/data-health", staticData: { access: readRequirement("/people/data-health"), floorplan: "P-01", pattern: "list-record" }, component: lazyRouteComponent(screen(() => import("../features/people/ui/data-health-page")), "DataHealthPage") });
// The registration sheet opens over the roster (spec E3): a child of /people, drawn in its outlet.
const registerEmployee = createRoute({
  getParentRoute: () => people,
  path: "new", staticData: { access: readRequirement("/people/new"), floorplan: "P-04", pattern: "wizard" },
  component: lazyRouteComponent(screen(() => import("../features/people/ui/register-route")), "RegisterRoute"),
  // While its code loads nothing is drawn in the roster's outlet: a page skeleton there would squeeze the roster under it.
  pendingComponent: () => null,
});
const loadEmployeeRecord = () => chunk(import("./employee-record"));
const employee = createRoute({
  getParentRoute: () => app,
  path: "/people/$id", staticData: { access: "signed-in", floorplan: "P-02", pattern: "record" },
  remountDeps: ({ params }) => params.id,
  loader: async ({ params: { id }, context, preload, abortController }) => {
    if (preload) return;
    const { queryClient } = context as { queryClient: QueryClient };
    // The page owns read failures; warming its cache must not replace its refusal or retry UI.
    const record = await loadEmployeeRecord();
    if (!abortController.signal.aborted) void Promise.allSettled(record.cardReads(id).map(query => queryClient.ensureQueryData<unknown>(query)));
  },
  // `act` opens an HR action's sheet (a queue on Home links straight to it); the server's allowed events still decide.
  // `back` is the sheet a detour started from (a refusal's "cancel that reservation"): its receipt offers the way back.
  // `tab` is the record's tab (personnel card when absent): action history, documents, change history, access.
  validateSearch: (s: Record<string, unknown>): { act?: string; back?: string; tab?: CardTab } => ({ act: str(s.act), back: str(s.back), tab: CARD_TABS.find((x) => x === s.tab) }),
}).lazy(() => loadEmployeeRecord().then(m => m.employee));
const REQUEST_LANES = ["all", "me", "role", "filed"] as const;
const REQUEST_STATUSES = ["OPEN", "APPLIED", "DECLINED", "WITHDRAWN", "ALL"] as const;
const changeRequests = createRoute({
  getParentRoute: () => app,
  // Named handlers can read their own requests without a directory grant.
  path: "/people/requests", staticData: { access: "signed-in", floorplan: "P-01", pattern: "list-record" },
  // BW-17: HR's lane, the status view, the open request and the page live in the URL (Home links to a lane).
  validateSearch: (s: Record<string, unknown>): { lane?: (typeof REQUEST_LANES)[number]; status?: (typeof REQUEST_STATUSES)[number]; sel?: string; page?: number } => ({
    lane: REQUEST_LANES.find((l) => l === s.lane),
    status: REQUEST_STATUSES.find((x) => x === s.status),
    sel: str(s.sel),
    page: typeof s.page === "number" && s.page > 0 ? Math.floor(s.page) : undefined,
  }),
  component: lazyRouteComponent(screen(() => import("../features/people/ui/requests-page")), "RequestsPage"),
});
// The card, the roster and its export show an added field only once this is released: until then nobody can add one.
const rosterFields = createRoute({ getParentRoute: () => app, path: "/people/roster-fields", staticData: { access: readRequirement("/people/roster-fields"), floorplan: "P-05", pattern: "settings" }, beforeLoad: async () => { await releaseTogglesRead; if (!released("hr-custom-fields")) throw notFound(); }, component: lazyRouteComponent(screen(() => import("../features/people/ui/roster-fields-page")), "RosterFieldsPage") });
const jobTitles = createRoute({ getParentRoute: () => app, path: "/people/job-titles", staticData: { access: readRequirement("/people/job-titles"), floorplan: "P-05", pattern: "settings" }, component: lazyRouteComponent(screen(() => import("../features/people/ui/job-titles-page")), "JobTitlesPage") });
const exitCases = createRoute({
  getParentRoute: () => app,
  path: "/people/exits", staticData: { access: readRequirement("/people/exits"), floorplan: "P-01", pattern: "list-record" },
  // The status filter lives in the URL so Home can link to the open cases.
  validateSearch: (s: Record<string, unknown>): { status?: ExitFilter } => ({ status: parseExitFilter(s.status) }),
  component: lazyRouteComponent(screen(() => import("../features/people/ui/exit-list")), "ExitCaseList"),
});
const exitCase = createRoute({
  getParentRoute: () => app,
  path: "/people/exits/$id", staticData: { access: "signed-in", floorplan: "P-02", pattern: "document-decision" },
  validateSearch: (s: Record<string, unknown>): { act?: string } => ({ act: str(s.act) }),
  component: lazyRouteComponent(screen(() => import("../features/people/ui/exit-page")), "ExitCasePage"),
});
const peopleAccess = () => ({
  roster: readRequirement("/people"),
  team: readRequirement("/team"),
  appointments: readRequirement("/people/bulk"),
  notices: readRequirement("/people/notices"),
  exits: readRequirement("/people/exits"),
  unplaced: readRequirement("/people/unplaced"),
});
const flag = (v: unknown) => (v === true || v === "true" || v === 1 || v === "1" ? true : undefined);
const appointments = createRoute({
  getParentRoute: () => app,
  path: "/people/appointments",
  staticData: { access: readRequirement("/people/appointments"), floorplan: "P-01", pattern: "list-record" },
  beforeLoad: () => ({ peopleAccess: peopleAccess() }),
  validateSearch: (s: Record<string, unknown>): { bulk?: "paste"; sort?: string; review?: string } => ({
    bulk: s.bulk === "paste" ? "paste" : undefined,
    sort: str(s.sort),
    review: str(s.review),
  }),
  component: lazyRouteComponent(screen(() => import("../features/people/ui/appointments-content")), "AppointmentsRoute"),
});
const people = createRoute({
  getParentRoute: () => app,
  path: "/people", staticData: { preloadUserCapabilities: true, access: peopleReadAccess, floorplan: "P-01", pattern: "list-record" },
  beforeLoad: () => ({ peopleAccess: peopleAccess() }),
  // The search term (a person's name) stays out of the URL and so out of history; only ids, filters and the view go here.
  // The accounts view adds its role chip, inactive toggle, open sheet (`act`) and the person to invite.
  validateSearch: (s: Record<string, unknown>): PeopleSearch & AccountsSearch & { full?: 1 } => ({
    ...accountsSearch(s),
    tab: parsePeopleTab(s.tab) === "roster" ? undefined : parsePeopleTab(s.tab),
    exitStatus: parseExitFilter(s.exitStatus),
    placement: s.placement === "unplaced" ? "unplaced" : undefined,
    sel: str(s.sel),
    sel2: str(s.sel2),
    full: str(s.sel) && (s.full === 1 || s.full === "1") ? 1 : undefined,
    view: s.view === "accounts" || s.view === "names" ? s.view : undefined,
    unit: str(s.unit),
    ids: str(s.ids),
    status: str(s.status),
    // The list's order (domain/roster.ts parseSort drops what it does not know).
    sort: str(s.sort),
    // Comma-joined attention chips; the roster drops tokens it does not know (domain/roster.ts parseReview).
    review: str(s.review),
    inProbation: flag(s.inProbation),
    addressMissing: flag(s.addressMissing),
    hiredFrom: day(s.hiredFrom),
    hiredTo: day(s.hiredTo),
    // `bulk=paste` opens the bulk appointment sheet from a paste, `bulk=logins` the logins of everybody listed (pushed: Back closes it).
    bulk: s.bulk === "paste" || s.bulk === "logins" ? s.bulk : undefined,
  }),
  component: lazyRouteComponent(screen(() => import("../features/people/ui/people-route")), "PeopleRoute"),
  // Its own, so a cold load of the sheet's address waits in the roster's shape, not in the sheet's empty one.
  pendingComponent: () => createElement(ReadSkeleton, { layout: "list" }),
});

export const peopleRoutes = [people.addChildren([registerEmployee]), appointments, peopleImport, peopleRecordsImport, unplaced, dataHealth, bulk, run, renew, notices, noticeNew, notice, certificates, certificate, grid, periodLocks, exitCases, exitCase, changeRequests, jobTitles, rosterFields, employee];
