// SPDX-License-Identifier: LicenseRef-Proprietary
import { OPS_COPY_KO } from "@console/i18n/ops-ko";
import { COPY_OC1 } from "./copy-oc1";
import { getOpsLocale } from "./lib/locale";

export const COPY_EN = {
  brand: "CossKorea Ops",
  envChip: "Stage 1",
  skipToMain: "Skip to main content",
  locale: {
    toggleToKo: "KO",
    toggleToEn: "EN",
    labelToKo: "Switch language to Korean",
    labelToEn: "Switch language to English",
  },
  nav: {
    label: "Primary navigation",
    phoneLabel: "Mobile navigation",
    now: "Now",
    alerts: "Alerts",
    incidents: "Incidents",
    running: "Running",
    obligations: "Obligations",
    recovery: "Recovery",
    sources: "Sources",
    more: "More",
    closeMore: "Close menu",
    moreSheetTitle: "All cockpit surfaces",
    unknownCountTitle: "Unknown: source down",
    unknownCountBadge: "?",
  },
  live: {
    Live: "Live",
    Paused: "Paused",
    Reconnecting: "Reconnecting",
    Offline: "Offline",
    pause: "Pause",
    resume: "Resume",
    showSuffix: "new · Show",
    pausedBanner: "Live updates paused; visible readings are held.",
    reconnectBanner: "Live stream disconnected; readings marked stale until resumed.",
    offlineBanner: "Live stream offline; click retry to reconnect.",
    retryStream: "Reconnect",
    staleClientReason: "this client reconnecting",
    offlineClientReason: "stream offline",
  },
  theme: {
    toggleLabel: "Toggle color theme",
    light: "Light",
    dark: "Dark",
  },
  status: {
    evaluatedAt: "Evaluated",
    lastEvent: "Last event",
    utcSuffix: "UTC",
    readOnly: "Read-only cockpit",
    auditLogged: "Audit-logged cockpit",
    operatorLabel: "Operator",
  },
  observed: {
    unknownPrefix: "Unknown: ",
    stalePrefix: "Stale: ",
    staleValuePrefix: "Unknown: stale ",
    monitoringTag: "Monitoring",
    sourceLabel: "Source",
    observedAtLabel: "Observed",
    notInstrumented: "not instrumented",
    noActiveReason: "Current",
  },
  o0: {
    accessMissingTitle: "Cloudflare Access session required",
    accessInvalidTitle: "Access session expired or invalid",
    accessAudTitle: "Access audience mismatch",
    notOperatorTitle: "Not an operator",
    grantNotLiveTitle: "Grant not live",
    actionDeniedTitle: "Permission missing",
    originRefusedTitle: "Origin refused",
    notFoundTitle: "Resource not found",
    unreachableTitle: "Ops cockpit unreachable",
    whoCanGrant: "An existing platform operator with grant authority can add your operator grant.",
    accessGuidance: "Authenticate through Cloudflare Access for ops.cosskorea.com, then reload this page.",
    notFoundGuidance: "The requested resource is not present in the current snapshot.",
    unreachableGuidance: "The ops API did not respond in time or returned a service error.",
    breakGlassLabel: "Break-glass runbook",
    breakGlassPath: "ops/runbooks/break-glass.md (operator local repository)",
    httpStatusPrefix: "HTTP",
    reasonLabel: "Reason",
    codeLabel: "Identifier",
    supportRefLabel: "Support ref",
    evaluatedAtLabel: "Evaluated at",
    retry: "Retry",
    reload: "Reload",
    reasons: {
      accessMissing: "Access token missing",
      accessInvalid: "Access token invalid",
      accessAudMismatch: "Access audience mismatch",
      notOperator: "Operator grant required",
      grantNotLive: "Operator grant not live",
      actionDenied: "Action permission required",
      originRefused: "Origin policy refused",
      notFound: "Resource not found",
      timeout: "Gateway timeout",
      configInvalid: "Configuration invalid",
      unavailable: "Service unavailable",
      ...COPY_OC1.errors,
    },
  },
  loading: {
    verifyingAccess: "Verifying operator access...",
    firstEventPending: "Loading · first snapshot pending",
    nowTitle: "Loading operational snapshot...",
    healthTitle: "Loading service health...",
    alertsTitle: "Loading alert groups...",
    alertDetailTitle: "Loading alert group detail...",
    silencesTitle: "Loading silences...",
    oncallTitle: "Loading on-call configuration...",
    incidentsTitle: "Loading incidents...",
    incidentDetailTitle: "Loading incident detail...",
    runningTitle: "Loading running inventory...",
    jobsTitle: "Loading scheduled jobs...",
    changesTitle: "Loading release gates and changes...",
    promoteTitle: "Loading staging promotion state...",
    actionsTitle: "Loading command hand-offs...",
    runbooksTitle: "Loading runbooks...",
    obligationsTitle: "Loading obligations...",
    obligationDetailTitle: "Loading obligation detail...",
    recoveryTitle: "Loading backup and recovery state...",
    sourcesTitle: "Loading evidence sources...",
  },
  now: {
    title: "Now",
    verdictLabel: "Verdict",
    launchReadinessLabel: "Launch readiness",
    launchReadinessLink: "Open obligations",
    quietVerdict: "All quiet · 0 pages · evidence fresh",
    worklistTitle: "Needs a human now",
    worklistEmpty: "No items need human action · checked worklist sources at ",
    changingTitle: "Changing now",
    changingEmpty: "No active rollout or maintenance window · checked deployment bundle at ",
    budgetsTitle: "Budgets",
    budgetsEmpty: "No error budgets configured · checked VictoriaMetrics at ",
    dataSafetyTitle: "Data safety",
    dataSafetyEmpty: "No backup repositories reported · checked textfile evidence at ",
    costTitle: "Cost",
    costEmpty: "No cost records reported · checked billing sources at ",
    evidenceTitle: "Evidence",
    evidenceIncomplete: "Verification is incomplete. Review the source list before proceeding.",
    evidenceAllFresh: "All monitored sources are fresh and verified.",
    viewSources: "All sources",
    cols: {
      kind: "Kind", title: "Item", component: "Component", state: "State", since: "Since",
      age: "Age", lead: "Lead", next: "Next", key: "Target", colour: "Slot",
      canaryStep: "Step", weight: "Weight", watchUntil: "Watch until", freeze: "Freeze",
      remaining: "Remaining", burn1h: "Burn 1h", burn6h: "Burn 6h", exhaustion: "Exhaustion",
      requests30d: "30d reqs", repository: "Repository", rpo: "RPO / Limit",
      lastBackup: "Last backup", lastRestore: "Last restore", mtd: "MTD", lag: "Lag",
      skus: "Billed SKUs", source: "Source", kindCol: "Kind", evidenceState: "State", reason: "Reason",
    },
    exhausted: "Exhausted",
    freezeActive: "Frozen",
    freezeClear: "Open",
    verifiedLabel: "Verified",
    monitoringLabel: "Monitoring",
    staleLabel: "Stale",
    unknownLabel: "Unknown",
    unassigned: "Unassigned",
  },
  alerts: {
    title: "Alerts",
    groupsTab: "Groups",
    silencesTab: "Silences",
    oncallTab: "On-call",
    groupsCountLabel: "Groups",
    membersCountLabel: "Active alerts",
    deliveryUnverifiedTitle: "Alert delivery unverified",
    deliveryUnverifiedSince: "since ",
    filterState: "State",
    filterSeverity: "Severity",
    filterComponent: "Component",
    filterComponentPlaceholder: "Filter component...",
    allStates: "All states",
    allSeverities: "All severities",
    clearFilters: "Clear filters",
    emptyGroups: "No matching alert groups · Alertmanager and vmalert checked at ",
    showingRange: "Showing",
    ofTotal: "of",
    groupsNoun: "groups",
    cols: {
      severity: "Severity", state: "State", group: "Alert group", component: "Component",
      value: "Value", members: "Members", since: "Since", lead: "Lead", action: "Inspect",
    },
    inspect: "Open",
    closeDetail: "Close",
    backToAlerts: "Back to alerts",
    detail: {
      summary: "Summary", impact: "Impact", valueAndSince: "Value & since",
      probableCause: "Probable cause", firstAction: "First action", notices: "Notices",
      noNotices: "No prior repeat notices recorded", rule: "Rule", ruleExpr: "Expression",
      ruleValue: "Current value", members: "Members", noMembers: "No firing member series returned",
      changes: "Changes in preceding 2h", noChanges: "No recorded changes in the preceding 2h",
      links: "Links", noLinks: "No runbook or dashboard links attached", footerKey: "Group key",
      fingerprint: "Fingerprint", labels: "Labels", copy: "Copy", copied: "Copied",
      copyFailed: "Copy failed. Select the text and copy it manually.",
    },
    silences: {
      countLabel: "Active silences",
      empty: "No active silences · Alertmanager checked at ",
      id: "Silence", matchers: "Matchers", starts: "Starts", ends: "Ends",
      author: "Author", comment: "Comment", action: "Action",
    },
  },
  running: {
    title: "Running",
    componentsTab: "Components",
    jobsTab: "Jobs",
    changesTab: "Changes",
    promoteTab: "Promote",
    actionsTab: "Actions",
    runbooksTab: "Runbooks",
    filterGroup: "Group",
    filterState: "Health",
    allGroups: "All groups",
    allStates: "All states",
    clearFilters: "Clear filters",
    hostsTitle: "Host roll-up",
    groupsTitle: "Group roll-up",
    componentsTitle: "Components",
    countLabel: "Components",
    emptyComponents: "No matching components · bundle and container evidence checked at ",
    cols: {
      key: "Component", group: "Group", host: "Host", health: "Health", drift: "Drift",
      membership: "Membership", observedAt: "Observed", age: "Age", runbook: "Runbook",
      lastError: "Last error", image: "Image", digest: "Digest", started: "Started", source: "Source",
    },
    jobs: {
      countLabel: "Scheduled jobs",
      empty: "No scheduled jobs reported · textfile metrics checked at ",
      name: "Job", state: "State", lastRun: "Last run", lastExit: "Last exit",
      budget: "Budget", nextRun: "Next run", notScheduled: "Not scheduled",
      action: "Action", rerun: "Rerun", exitPrefix: "exit", nextPrefix: "Next:",
      requiresRerunGrant: "Requires jobs.rerun grant",
    },
  },
  sources: {
    title: "Sources",
    empty: "No telemetry sources configured in evaluator.",
    cols: {
      name: "Name", kind: "Kind", producer: "Producer", interval: "Interval",
      observedAt: "Observed", age: "Age", state: "State", reason: "Reason",
    },
  },
  ...COPY_OC1,
} as const;

type DeepWiden<T> = T extends string
  ? string
  : T extends Record<string, unknown>
    ? { readonly [K in keyof T]: DeepWiden<T[K]> }
    : T;

export type OpsCopyCatalog = DeepWiden<typeof COPY_EN>;

const KO_CHECK: OpsCopyCatalog = OPS_COPY_KO;

function makeLocaleProxy<T extends Record<string, unknown>>(path: readonly string[] = []): T {
  return new Proxy({} as T, {
    get(_target, prop) {
      if (typeof prop !== "string") return undefined;
      const root: Record<string, unknown> = getOpsLocale() === "ko" ? KO_CHECK : COPY_EN;
      let cur: unknown = root;
      for (const seg of path) {
        if (cur && typeof cur === "object") cur = (cur as Record<string, unknown>)[seg];
      }
      const next = cur && typeof cur === "object" ? (cur as Record<string, unknown>)[prop] : undefined;
      if (next && typeof next === "object" && !Array.isArray(next)) {
        return makeLocaleProxy([...path, prop]);
      }
      return next;
    },
  });
}

export const COPY: OpsCopyCatalog = makeLocaleProxy<OpsCopyCatalog>();
