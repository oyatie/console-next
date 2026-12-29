// The one topic → reads map (decision #27): a `change` frame names a topic (`type`) and an id, and this map says
// which reads it can make stale. Features add nothing: a screen's queries are derived from API paths (lib/query.ts),
// so a path listed here covers every screen that reads it. Events are hints; a stale read costs one GET.
//
// `detail`: the collection whose `${detail}/{param}…` reads belong to one record, matched by the frame's id (a
// coalesced frame, `id: null`, matches them all). `paths`: every path prefix the topic can change, lists included.

export type Topic = { detail?: string; paths: readonly string[] };
export type Match = (path: string, params: unknown) => boolean;

const EMPLOYEE_READS = ["/api/v1/employees", "/api/v1/directory", "/api/v1/employment-assignments", "/api/v1/hr/exit-cases", "/api/v1/change-sets", "/api/v1/statutory", "/api/v1/me/action-inbox"];
// Attendance lists entities, workplaces and units in the chart's order: its scope tree and the day board's groups.
const ATTENDANCE_ORG_READS = ["/api/v1/attendance/schedule/tree", "/api/v1/attendance/days"];
const STRUCTURE_READS = ["/api/v1/org-units", "/api/v1/org-structure", "/api/v1/branches", "/api/v1/workplaces", "/api/v1/onboarding", ...ATTENDANCE_ORG_READS];
// A person-day's reads: the grid, the day board and the person cards.
const ATTENDANCE_DAY_READS = ["/api/v1/attendance/month", "/api/v1/attendance/days", "/api/v1/attendance/people"];
const ENTITY_READS = ["/api/v1/entity-setup/batches", "/api/v1/org-structure", "/api/v1/legal-entities", "/api/v1/business-registrations", "/api/v1/entity-documents", "/api/v1/workplaces", "/api/v1/onboarding", "/api/v1/me/action-inbox"];

// Keys are the `change` types the hub emits (the BE-RT event contract, "Topics"): a subscriber gets a type only when it
// passes that resource's REST read check, and never an unknown one.
export const TOPICS: Readonly<Record<string, Topic>> = {
  lifecycle_case: { paths: ["/api/v1/lifecycle-cases", "/api/v1/employees/{id}/lifecycle-cases", "/api/v1/statutory", "/api/v1/hr/exit-cases", "/api/v1/me/action-inbox"] },
  lifecycle_case_item: { paths: ["/api/v1/lifecycle-cases", "/api/v1/employees/{id}/lifecycle-cases", "/api/v1/statutory", "/api/v1/hr/exit-cases", "/api/v1/me/action-inbox"] },
  // Go-live, setup steps, terms and renames change what every screen offers.
  support_session: { paths: ["/api/v1/support-sessions", "/api/v1/me/action-inbox"] },
  tenant_erase: { paths: ["/api/platform/orgs"] },
  ops_recovery: { paths: ["/api/platform/orgs", "/api/v1/tenant/ops-recovery"] },
  // A registered or removed passkey comes under this name too.
  inbox: { paths: ["/api/v1/me/action-inbox", "/api/v1/auth/passkeys"] },
  command_outcome: { paths: ["/api/v1/requests"] },
  tenant: { paths: ["/api/v1"] },
  identifier_correction: { detail: "/api/v1/entity-identifier-corrections", paths: ["/api/v1/entity-identifier-corrections", "/api/v1/me/action-inbox"] },
  legal_entity: { detail: "/api/v1/legal-entities", paths: [...ENTITY_READS, "/api/v1/employment-assignments", ...ATTENDANCE_ORG_READS] },
  business_registration: { detail: "/api/v1/business-registrations", paths: ENTITY_READS },
  workplace: { detail: "/api/v1/workplaces", paths: [...ENTITY_READS, ...STRUCTURE_READS] },
  org_unit: { detail: "/api/v1/org-units", paths: ["/api/v1/org-changes", ...STRUCTURE_READS, ...EMPLOYEE_READS] },
  org_change: { detail: "/api/v1/org-changes", paths: ["/api/v1/org-changes", "/api/v1/legal-entities", "/api/v1/me/action-inbox", ...STRUCTURE_READS] },
  entity_setup_batch: { paths: [...ENTITY_READS, ...STRUCTURE_READS] },
  employee: { detail: "/api/v1/employees", paths: ["/api/v1/org-structure", "/api/v1/legal-entities", ...EMPLOYEE_READS, "/api/v1/org-units", "/api/v1/onboarding", "/api/v1/workplaces", "/api/v1/employee-import-runs"] },
  // An exit ends the login and its roles, and one taken back returns them.
  exit_case: { detail: "/api/v1/hr/exit-cases", paths: [...EMPLOYEE_READS, "/api/v1/users", "/api/v1/access", "/api/v1/org-structure", "/api/v1/legal-entities", "/api/v1/workplaces", "/api/v1/employee-import-runs"] },
  change_request: { paths: ["/api/v1/change-requests", ...EMPLOYEE_READS, "/api/v1/employee-import-runs"] },
  // In setup the file also makes legal entities, workplaces and departments.
  import_run: { paths: [...EMPLOYEE_READS, "/api/v1/employee-import-runs", "/api/v1/legal-entities", ...STRUCTURE_READS] },
  // A bulk job's batch: its progress, the caller's list of jobs the roster follows it by, and the people it changed (their
  // own employee events land inside the submitting tab's echo window while the job's do not).
  bulk_job: { detail: "/api/v1/employees/bulk-jobs", paths: [...EMPLOYEE_READS, "/api/v1/org-structure", "/api/v1/legal-entities", "/api/v1/workplaces"] },
  // The same changes for the job's submitter, keyed by their account: a submitter whose grants cover part of the tenant.
  bulk_job_own: { paths: [...EMPLOYEE_READS, "/api/v1/org-structure", "/api/v1/legal-entities", "/api/v1/workplaces"] },
  console_rollout: { paths: ["/api/v1/console/rollout", "/api/v1/me/workspace"] },
  workspace: { paths: ["/api/v1/me/workspace"] },
  // Tenant-wide policy (settings, module enrollment, go-live) reaches every session: it re-reads its own access, both the
  // capability read the screens decide from and the effective access the main menu is drawn from at the next navigation.
  tenant_settings: { paths: ["/api/v1/settings", "/api/v1/me/authz", "/api/v1/access/me", "/api/v1/me/action-inbox"] },
  user: { detail: "/api/v1/users", paths: ["/api/v1/me/authz", "/api/v1/users", "/api/v1/directory", "/api/v1/access", "/api/v1/onboarding", "/api/v1/me/action-inbox"] },
  // A role or its assignment changes who may do what, this user's own grants included.
  role: { paths: ["/api/v1/policy", "/api/v1/access", "/api/v1/me/authz", "/api/v1/users", "/api/v1/directory", "/api/v1/onboarding", "/api/v1/me/action-inbox"] },
  // A lock, its unlock request or the second person's decision: the lock page, Home's unlock queue, and whether a closed
  // attendance month takes writes (its unlock reopens it, its re-lock closes it).
  period_lock: { paths: ["/api/v1/period-locks", "/api/v1/me/action-inbox", ...ATTENDANCE_DAY_READS] },
  // work schedule (patterns, layers, crew, company holiday): one coalesced topic; every attendance read may show a schedule.
  attendance_schedule: { paths: ["/api/v1/attendance"] },
  // Leave filed, decided or withdrawn, keyed by the account it is told to: the applicant and whoever may decide it. Each
  // attendance read may show the days, and the month's close names the requests that still wait.
  leave: { paths: ["/api/v1/approvals", "/api/v1/me/action-inbox", "/api/v2/leave", "/api/v2/me/leave", "/api/v1/leave", "/api/v1/attendance"] },
  // A save, batch undo, correction or void of a person-day: the grid, the day board and the person cards re-read.
  attendance_day: { paths: ATTENDANCE_DAY_READS },
};

const under = (prefix: string, path: string) => path === prefix || path.startsWith(prefix + "/");
// A bulk job's people and their outcomes: they change only with that job's own frames (matched by its id below).
const JOB_ITEMS = "/api/v1/employees/bulk-jobs/{job_id}/items";
const pathValues = (params: unknown) => Object.values((params as { path?: Record<string, unknown> } | null)?.path ?? {});

/** Every read: an unmapped topic (or `me`, a changed grant) re-reads what is shown rather than leave it stale. */
export const ALL: Match = () => true;

/** The reads one `change` frame can make stale. */
export function matchChange(type: string, id: string | null): Match {
  const topic = TOPICS[type];
  if (!topic) return ALL;
  return (path, params) => {
    if (!topic.paths.some((p) => under(p, path))) return false;
    if (path === JOB_ITEMS && type !== "bulk_job") return false;
    if (id === null || !topic.detail || !path.startsWith(topic.detail + "/{")) return true;
    return pathValues(params).includes(id);
  };
}

const INBOX = "/api/v1/me/action-inbox";
/**
 * A second person's review of a decision taken alone, as the stream tells it: a change to a lock and to a number
 * correction, whatever the decision was about.
 */
export const REVIEW_READS = [INBOX, "/api/v1/period-locks", "/api/v1/entity-identifier-corrections"] as const;

/**
 * Whether a command that changes `reads` may have made a change of this topic. Nearly every command and topic names the
 * inbox, so sharing only that says nothing, but for the topic that has nothing else. Without `reads` or topic: it may.
 */
export function touches(type: string, reads: readonly string[] | undefined) {
  const paths = TOPICS[type]?.paths;
  if (!paths || !reads) return true;
  const says = (p: string) => type === "inbox" || !under(INBOX, p);
  return reads.some((r) => says(r) && paths.some((p) => says(p) && (under(p, r) || under(r, p))));
}

/** The record-detail reads of one `change` frame (a screen showing that record), or none for a list-only topic. */
export function matchRecord(type: string, id: string | null): Match | null {
  const detail = TOPICS[type]?.detail;
  if (!detail || id === null) return null;
  return (path, params) => path.startsWith(detail + "/{") && pathValues(params).includes(id);
}
