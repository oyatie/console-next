import { enOperations } from "./operations/en";
import { enUiFlexibleColumns } from "./en/ui-flexible-columns";
import { enUiLedger } from "./en/ui-ledger";
import { enGovernanceRefusals } from "./en/governance";
import { enAccountLinkRefusals } from "./en/account_link";
import { enPeriodUnlockRefusals } from "./en/period_unlock";
import { enPrivacyRefusals } from "./en/privacy";
import { enLeave } from "./en/leave";
import { enOrgChangeRefusals } from "./en/org_change";
import { enPayroll } from "./en/payroll";
import { enPayrollRun } from "./en/payroll-run";
import { enPayslip } from "./en/payslip";
import { enUiShiftBar } from "./en/ui-shift-bar";
import { enNts } from "./en/nts";
import { enCases } from "./en/cases";
import { enSupport } from "./en/support";
import { enSupportAccess } from "./en/support-access";
import { enCommon } from "./en/common";
import { enOpsRecovery } from "./en/ops-recovery";
import { enImportRollback } from "./en/import-rollback";
import { enComposer } from "./en/composer";
import { enStatutory } from "./en/statutory";
import { enRequestOutcome } from "./en/request-outcome";
import { enFormat } from "./en/format";
import { enAsof } from "./en/asof";
import { enTimeline } from "./en/timeline";
import { enHome } from "./en/home";
import { enApprovals } from "./en/approvals";
import { enOrg } from "./en/org";
import { enPeople } from "./en/people";
import { enExit } from "./en/exit";
import { enAccounts } from "./en/accounts";
import { enAccess } from "./en/access";
import { enAccessReview } from "./en/access-review";
import { enAccessLog } from "./en/access-log";
import { enInternalCalendar } from "./en/internal-calendar";
import { enBenefits } from "./en/benefits";
import { enAudit } from "./en/audit";
import { enAccessCodes } from "./en/access-codes";
import { enDenied } from "./en/denied";
import { enAccessGrants } from "./en/access-grants";
import { enAccount } from "./en/account";
import { enAccountPhone } from "./en/account-phone";
import { enPeriodLocks } from "./en/period-locks";
import { enAttendance } from "./en/attendance";
import { enAttendanceSchedule } from "./en/attendance-schedule";
import { enAttendancePatterns } from "./en/attendance-patterns";
import { enAttendanceHolidays } from "./en/attendance-holidays";
import { enAttendanceCrews } from "./en/attendance-crews";
import { enAttendanceOverview } from "./en/attendance-overview";
import { enAttendanceClose } from "./en/attendance-close";
import { enAttendanceRecords } from "./en/attendance-records";
import { enCollaboration } from "./collaboration/en";
import { enEvaluation } from "./en/evaluation";
import { enMe } from "./en/me";
import { enTeam } from "./en/team";
import { enImport } from "./en/import";
import { enImportReference } from "./en/import-reference";
import { enImportSheet } from "./en/import-sheet";
import { enImportReview } from "./en/import-review";
import { enBulletin } from "./en/bulletin";
import { enNotice } from "./en/notice";
import { enRenew } from "./en/renew";
import { enImportChanges } from "./en/import-changes";
import { enImportValues } from "./en/import-values";
import { enImportEntry } from "./en/import-entry";
import { enImportJob } from "./en/import-job";
import { enImportReconcile } from "./en/import-reconcile";
import { enIdentifiers } from "./en/identifiers";
import { enTenants } from "./en/tenants";
import { enEnum } from "./en/enum";
import { enLive } from "./en/live";
import { enUiField } from "./en/ui-field";
import { enUiReason } from "./en/ui-reason";
import { enUiChoice } from "./en/ui-choice";
import { enUiDate } from "./en/ui-date";
import { enUiBlocker } from "./en/ui-blocker";
import { enUiConflict } from "./en/ui-conflict";
import { enUiReceipt } from "./en/ui-receipt";
import { enUiDeadlineChip } from "./en/ui-deadline-chip";
import { enUiChainStepper } from "./en/ui-chain-stepper";
import { enUiApprovalCard } from "./en/ui-approval-card";
import { enUiRecordVerbs } from "./en/ui-record-verbs";
import { enUiRecordActions } from "./en/ui-record-actions";
import { enEmpContact } from "./en/emp-contact";
import { enEmpPhoto } from "./en/emp-photo";
import { enUiOverrideSheet } from "./en/ui-override-sheet";
import { enUiHandoff } from "./en/ui-handoff";
import { enUiLongTable } from "./en/ui-long-table";
import { enUiServerPicker } from "./en/ui-server-picker";
import { enUiSetupRail } from "./en/ui-setup-rail";
import { enUiStepLine } from "./en/ui-step-line";
import { enUiSectionConfirm } from "./en/ui-section-confirm";
import { enUiFileDrop } from "./en/ui-file-drop";
import { enUiCodePicker } from "./en/ui-code-picker";
import { enUiAddressField } from "./en/ui-address-field";
import { enUiSheet } from "./en/ui-sheet";
import { enUiCrumbs } from "./en/ui-crumbs";
import { enRoster } from "./en/roster";
import { enPerson } from "./en/person";
import { enFacts } from "./en/facts";
import { enGroupTransfer } from "./en/group-transfer";
import { enLifecycle } from "./en/lifecycle";
import { enBulk } from "./en/bulk";
import { enOrgTree } from "./en/org-tree";
import { enOrgPropose } from "./en/org-propose";
import { enOrgChange } from "./en/org-change";
import { enUiTimelineLanes } from "./en/ui-timeline-lanes";
import { enEntity } from "./en/entity";
import { enWorkplace } from "./en/workplace";
import { enWorkplaceRegChange } from "./en/workplace-reg-change";
import { enCapture } from "./en/capture";
import { enEntityCreate } from "./en/entity-create";
import { enEntityHistoryField } from "./en/entity-history-field";
import { enEntityQuick } from "./en/entity-quick";
import { enEntityRecord } from "./en/entity-record";
import { enEntityRecordClose } from "./en/entity-record-close";
import { enEntityOps } from "./en/entity-ops";
import { enEntityReissue } from "./en/entity-reissue";
import { enOrgStructure } from "./en/org-structure";
import { enOrgUnit } from "./en/org-unit";
import { enBulkMove } from "./en/bulk-move";
import { enPlacement } from "./en/placement";
import { enSetup } from "./en/setup";
import { enSetupStartOver } from "./en/setup-start-over";
import { enReason } from "./en/reason";
import { enProfile } from "./en/profile";
import { enIdentity } from "./en/identity";
import { enRequests } from "./en/requests";
import { enTitles } from "./en/titles";
import { enRosterFields } from "./en/roster-fields";
import { enOrgBulk } from "./en/org-bulk";
import { enOrgHistory } from "./en/org-history";
import { enOrgChangeAccess } from "./en/org-change-access";
import { enOrgConflict } from "./en/org-conflict";
import { enStructure } from "./en/structure";
import { enStructureChart } from "./en/structure-chart";
import { enUiOrgCanvas } from "./en/ui-org-canvas";
import { enUiCommandPalette } from "./en/ui-command-palette";
import { enCrud } from "./en/crud";
import { enRegister } from "./en/register";
import { enUnplaced } from "./en/unplaced";
import { enBulkGrid } from "./en/bulk-grid";
import { enDataHealth } from "./en/data-health";
import { enUiRecord } from "./en/ui-record";
import { enEmpCard } from "./en/emp-card";
import { enRosterFacts } from "./en/roster-facts";
import { enEmpFix } from "./en/emp-fix";
import { enEmpRec } from "./en/emp-rec";
import { enEmpDoc } from "./en/emp-doc";
import { enPeopleJump } from "./en/people-jump";

// Source catalog for the screens: English defines every id; ko.ts must cover each one, and any other
// locale may be partial and falls back to English. Sign-in, shell and shared-state copy (app., auth.,
// common., shell.) is in boot-en.ts. ICU MessageFormat; Korean particles via `{name|을를}` in ko/.
// Never put an ASCII apostrophe before `{` (ICU quoting) — use “ ” for quotes.
// One file per id prefix: `<ns>.` ids live in en/<ns>.ts and ko/<ns>.ts (kebab-case file name).
// A new namespace appends one import and one spread line here and in ko.ts.
export const en = {
  ...enUiFlexibleColumns,
  ...enSettingsHub,
  ...enGovernanceRefusals,
  ...enAccountLinkRefusals,
  ...enPeriodUnlockRefusals,
  ...enLeave,
  ...enOrgChangeRefusals,
  ...enUiShiftBar,
  ...enStatutory,
  ...enFormat,
  ...enAsof,
  ...enHome,
  ...enApprovals,
  ...enOrg,
  ...enPeople,
  ...enExit,
  ...enAccounts,
  ...enAccess,
  ...enAccessReview,
  ...enAccessLog,
  ...enInternalCalendar,
  ...enBenefits,
  ...enAudit,
  ...enAccessCodes,
  ...enDenied,
  ...enAccessGrants,
  ...enAccount,
  ...enAccountPhone,
  ...enPeriodLocks,
  ...enAttendance,
  ...enAttendanceSchedule,
  ...enAttendancePatterns,
  ...enAttendanceHolidays,
  ...enAttendanceCrews,
  ...enAttendanceRecords,
  ...enAttendanceOverview,
  ...enAttendanceClose,
  ...enImport, ...enImportReference,
  ...enImportRollback,
  ...enImportSheet,
  ...enImportReview,
  ...enNotice,
  ...enBulletin,
  ...enRenew,
  ...enImportChanges,
  ...enImportValues,
  ...enImportEntry,
  ...enImportJob,
  ...enImportReconcile,
  ...enIdentifiers,
  ...enTenants,
  ...enEnum,
  ...enLive,
  ...enUiField,
  ...enUiReason,
  ...enUiChoice,
  ...enUiDate,
  ...enUiBlocker,
  ...enUiConflict,
  ...enUiReceipt,
  ...enUiDeadlineChip,
  ...enUiChainStepper,
  ...enUiApprovalCard,
  ...enUiRecordVerbs,
  ...enUiRecordActions,
  ...enEmpContact,
  ...enEmpPhoto,
  ...enUiOverrideSheet,
  ...enUiHandoff,
  ...enUiLongTable,
  ...enUiServerPicker,
  ...enUiSetupRail,
  ...enUiStepLine,
  ...enUiSectionConfirm,
  ...enUiFileDrop,
  ...enUiCodePicker,
  ...enUiAddressField,
  ...enUiSheet,
  ...enComposer,
  ...enUiCrumbs,
  ...enRoster,
  ...enPerson,
  ...enFacts,
  ...enGroupTransfer,
  ...enLifecycle,
  ...enBulk,
  ...enOrgTree,
  ...enOrgPropose,
  ...enOrgChange, ...enOrgChangeAccess, ...enOrgConflict,
  ...enUiTimelineLanes,
  ...enEntity,
  ...enWorkplace,
  ...enWorkplaceRegChange,
  ...enCapture,
  ...enEntityCreate,
  ...enEntityHistoryField,
  ...enEntityQuick,
  ...enEntityRecord,
  ...enEntityRecordClose,
  ...enEntityOps,
  ...enEntityReissue,
  ...enOrgStructure,
  ...enOrgUnit,
  ...enBulkMove,
  ...enPlacement,
  ...enSetup, ...enSetupStartOver,
  ...enReason,
  ...enProfile,
  ...enIdentity,
  ...enRequests,
  ...enTitles,
  ...enRosterFields,
  ...enOrgBulk,
  ...enOrgHistory,
  ...enStructure,
  ...enStructureChart,
  ...enUiOrgCanvas,
  ...enUiCommandPalette,
  ...enCrud,
  ...enRegister,
  ...enUnplaced,
  ...enBulkGrid,
  ...enDataHealth,
  ...enTimeline,
  ...enRequestOutcome,
  ...enUiRecord,
  ...enEmpCard, ...enRosterFacts,
  ...enEmpFix,
  ...enEmpRec,
  ...enEmpDoc,
  ...enPeopleJump,
  ...enOpsRecovery,
  ...enNts, ...enPayroll, ...enPayrollRun, ...enPayslip,
  ...enCommon,
  ...enCases, ...enSupport, ...enSupportAccess,
  ...enPrivacyRefusals,
  ...enDirectoryViews,
  ...enUiWorklist,
  ...enUiLedger,
  ...enOperations, ...enCollaboration, ...enEvaluation, ...enMe, ...enTeam, ...enShellRoutes, ...enAccessPolicies, ...enAccessCheck, ...enAuth,
} as const;

export type ScreenMessageId = keyof typeof en;
import { enAccessCheck } from "./en/access-check";
import { enAccessPolicies } from "./en/access-policies";
import { enAuth } from "./en/auth";
import { enDirectoryViews } from "./en/directory-views";
import { enSettingsHub } from "./en/settings-hub";
import { enShellRoutes } from "./en/shell-routes";
import { enUiWorklist } from "./en/ui-worklist";
