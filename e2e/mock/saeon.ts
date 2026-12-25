// SPDX-License-Identifier: LicenseRef-Proprietary
import type { components } from "@console/api";
import type { PayGroups } from "@console/api/pending";
import { createT } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { en } from "../../packages/i18n/src/catalogs/en";
import { ko } from "../../packages/i18n/src/catalogs/ko";
import { STEPS } from "../../apps/web/src/features/people/domain/data-health";
import raw from "./saeon-universe.json" with { type: "json" };

const t = createT({ en, ko });
import {
  brnChecksumValid,
  crnChecksumValid,
  formatBrn,
  formatCrn,
  maskMobilePhone,
  maskRrn,
  padDigits,
  rrnChecksumValid,
  syntheticBrn,
  syntheticCrn,
  syntheticInvalidRrn,
} from "./saeon-ids";
import {
  buildSaeonRoster,
  type SaeonEmploymentTypeCode,
  type SaeonEntity,
  type SaeonGradeCode,
  type SaeonMissingCode,
  type SaeonRoleCode,
  type SaeonRosterRow,
} from "./saeon-roster";

export {
  brnChecksumValid,
  crnChecksumValid,
  formatBrn,
  formatCrn,
  maskMobilePhone,
  maskRrn,
  rrnChecksumValid,
  syntheticBrn,
  syntheticCrn,
  syntheticInvalidRrn,
};

type S = components["schemas"];

const SAEON_AT = "2026-11-10T09:00:00Z";
const BASE_PAY_BY_GRADE: Record<SaeonGradeCode, number> = {
  STAFF: 2_700_000,
  SENIOR_STAFF: 3_100_000,
  ASSISTANT_MANAGER: 3_600_000,
  MANAGER: 4_300_000,
  DEPUTY_GM: 5_000_000,
  GENERAL_MANAGER: 5_800_000,
};

const entities: readonly SaeonEntity[] = raw.entities.map((entity, entityIndex) => {
  const crn = syntheticCrn(entityIndex + 1);
  return {
    id: `00000000-0000-4000-8100-${padDigits(entityIndex + 1, 12)}`,
    prefix: entity.prefix,
    name: entity.name,
    headcount: entity.headcount,
    crn,
    crnFormatted: formatCrn(crn),
    workplaces: entity.workplaces.map((site, siteIndex) => {
      const headOffice = siteIndex === 0;
      const brn = syntheticBrn(entityIndex + 1, siteIndex, headOffice);
      return {
        id: `00000000-0000-4000-8200-${padDigits((entityIndex + 1) * 100 + siteIndex + 1, 12)}`,
        name: site.name,
        headOffice,
        brn,
        brnFormatted: formatBrn(brn),
        departments: site.departments,
      };
    }),
  };
});

const heroRrn = syntheticInvalidRrn(raw.hero.birthDate, raw.hero.genderDigit as 1, 587);
const heroMobile = `010-0000-${raw.hero.phoneLastFour}`;

export const saeonUniverse = {
  tenantName: raw.tenantName,
  referenceDate: raw.referenceDate,
  referenceDateDisplay: raw.referenceDateDisplay,
  adminActor: raw.adminActor,
  counts: raw.counts,
  grades: raw.grades,
  roles: raw.roles,
  employmentTypes: raw.employmentTypes,
  missingLabels: raw.missingLabels,
  exitNotes: raw.exitNotes,
  requestNotes: raw.requestNotes,
  settings: raw.settings,
  entities,
  hero: {
    ...raw.hero,
    gradeCode: raw.hero.gradeCode as SaeonGradeCode,
    roleCode: raw.hero.roleCode as SaeonRoleCode,
    employmentTypeCode: raw.hero.employmentTypeCode as SaeonEmploymentTypeCode,
    entityName: entities[raw.hero.entityIndex]!.name,
    gradeLabel: raw.grades[raw.hero.gradeCode as SaeonGradeCode],
    roleLabel: raw.roles[raw.hero.roleCode as SaeonRoleCode],
    employmentTypeLabel: raw.employmentTypes[raw.hero.employmentTypeCode as SaeonEmploymentTypeCode],
    rrn: heroRrn,
    rrnMasked: maskRrn(heroRrn),
    mobilePhone: heroMobile,
    mobilePhoneMasked: maskMobilePhone(heroMobile),
  },
  rosterWindow: raw.rosterWindow.map(row => ({
    ...row,
    gradeCode: row.gradeCode as SaeonGradeCode,
    roleCode: row.roleCode as SaeonRoleCode | null,
    employmentTypeCode: row.employmentTypeCode as SaeonEmploymentTypeCode,
    missingCode: row.missingCode as SaeonMissingCode | null,
    entityName: entities[row.entityIndex]!.name,
    gradeLabel: raw.grades[row.gradeCode as SaeonGradeCode],
    roleLabel: row.roleCode ? raw.roles[row.roleCode as SaeonRoleCode] : "",
    employmentTypeLabel: raw.employmentTypes[row.employmentTypeCode as SaeonEmploymentTypeCode],
    missingLabel: row.missingCode ? raw.missingLabels[row.missingCode as SaeonMissingCode] : "",
  })),
  worklist: raw.worklist,
  approval: raw.approval,
  attendanceMonth: raw.attendanceMonth,
  ownMonth: raw.ownMonth,
  payrollRun: {
    ...raw.payrollRun,
    entityName: entities[raw.payrollRun.entityIndex]!.name,
    windowRows: raw.payrollRun.windowRows.map(row => ({
      ...row,
      gradeCode: row.gradeCode as SaeonGradeCode,
      gradeLabel: raw.grades[row.gradeCode as SaeonGradeCode],
    })),
  },
  heroDetails: raw.heroDetails,
  statusSamples: raw.statusSamples,
  reasonCodes: raw.reasonCodes,
  statutory: raw.statutory,
} as const;

let cachedRoster: readonly SaeonRosterRow[] | null = null;

/** Deterministic 2,054-row active roster placing the 22 boarded rows at 1278..1299 and hero 10587 at 1287. */
export function generateSaeonRoster(): readonly SaeonRosterRow[] {
  cachedRoster ??= buildSaeonRoster(entities, saeonUniverse.hero);
  return cachedRoster;
}

export function saeonPayrollRow(
  employeeNumber: string,
  gradeCode: SaeonGradeCode,
  overtimeHours: number,
  bankAccountRegistered: boolean,
) {
  const basePay = BASE_PAY_BY_GRADE[gradeCode];
  const overtimePay = Math.round(((basePay / 209) * 1.5 * overtimeHours) / 100) * 100;
  const mealAllowance = 200_000;
  const grossPay = basePay + overtimePay + mealAllowance;
  const taxablePay = grossPay - mealAllowance;
  const nationalPension = Math.floor((taxablePay * 45) / 1000);
  const healthInsurance = Math.floor((taxablePay * 3545) / 100_000);
  const longTermCare = Math.floor((healthInsurance * 1295) / 10_000);
  const employmentInsurance = Math.floor((taxablePay * 9) / 1000);
  const incomeTax = Math.round((taxablePay * 29_326) / 10_000_000) * 10;
  const localIncomeTax = Math.floor(incomeTax / 100) * 10;
  const totalDeductions =
    nationalPension + healthInsurance + longTermCare + employmentInsurance + incomeTax + localIncomeTax;
  return {
    employeeNumber,
    overtimeHours,
    basePay,
    overtimePay,
    mealAllowance,
    grossPay,
    taxablePay,
    nationalPension,
    healthInsurance,
    longTermCare,
    employmentInsurance,
    incomeTax,
    localIncomeTax,
    totalDeductions,
    netPay: grossPay - totalDeductions,
    bankAccountRegistered,
  };
}

export function saeonAttendanceSummary() {
  const { scheduledWorkDays, weekdayHolidays, members } = raw.attendanceMonth;
  let totalWorkDays = 0;
  let totalLeaveDays = 0;
  let totalApprovedOvertimeHours = 0;
  let openExceptionCount = 0;

  for (const member of members) {
    const annual = member.annualLeaveDays.length;
    const half = member.halfLeaveDays.length * 0.5;
    const absent = member.absentDays.length;
    const holidayWork = member.holidayWorkDays.length;
    const memberWorkDays = scheduledWorkDays - annual - half - absent + holidayWork;
    const memberLeaveDays = annual + half;
    const approvedHours = Object.values(member.approvedOvertime).reduce((sum, hours) => sum + Number(hours), 0);
    const unapprovedDays = Object.keys(member.unapprovedOvertime).length;

    totalWorkDays += memberWorkDays;
    totalLeaveDays += memberLeaveDays;
    totalApprovedOvertimeHours += approvedHours;
    openExceptionCount += member.lateDays.length + member.absentDays.length + unapprovedDays;
  }

  return {
    memberCount: members.length,
    scheduledWorkDays,
    weekdayHolidays,
    totalWorkDays,
    totalLeaveDays,
    totalApprovedOvertimeHours,
    openExceptionCount,
    canCloseMonth: openExceptionCount === 0,
  };
}

/** OpenAPI-typed desk HR administrator profile for mock screen specs. */
export function saeonAdminUser(): S["CurrentUser"] {
  return {
    id: "00000000-0000-4000-8000-000000000010",
    display_name: saeonUniverse.adminActor.name,
    employee_id: "00000000-0000-4000-8300-000000000001",
    employee_name: saeonUniverse.adminActor.name,
    employee_number: "10012",
    employee_company: saeonUniverse.entities[0]!.name,
    employee_org_unit: saeonUniverse.adminActor.unit,
    employee_position: saeonUniverse.adminActor.grade,
    employee_identity_review_required: false,
    employee_identity_resolution_confidence: "high",
    employee_link_status: "LINKED",
    phone: null,
    team: "MANAGEMENT",
    roles: [],
    branch_ids: [],
    is_active: true,
    is_tenant_ops: false,
    has_passkey: true,
    account_status: "ACTIVE",
    created_at: SAEON_AT,
    tenant: { name: saeonUniverse.tenantName, phase: "OPERATING", go_live_at: "2026-01-01T00:00:00Z" },
  };
}

/** OpenAPI-typed refresh token pair carrying the Saeon HR administrator claims. */
export function saeonAdminToken(orgId = "00000000-0000-4000-8000-000000000002"): S["TokenPairResponse"] {
  const admin = saeonAdminUser();
  const claims = {
    sub: admin.id,
    org: orgId,
    name: admin.display_name,
    exp: Math.floor(Date.now() / 1000) + 3600,
  };
  return {
    access_token: `${Buffer.from('{"alg":"none"}').toString("base64url")}.${Buffer.from(JSON.stringify(claims)).toString("base64url")}.mock`,
    token_type: "Bearer",
    refresh_expires_at: "2099-01-01T00:00:00Z",
    requires_passkey_setup: false,
    privacy_consent_accepted: true,
  };
}

/** OpenAPI-typed self-service employee profile (employee 10587) for phone screen specs. */
export function saeonHeroUser(): S["CurrentUser"] {
  const heroRow = generateSaeonRoster()[1286]!;
  return {
    id: "00000000-0000-4000-8000-000000000587",
    display_name: saeonUniverse.hero.name,
    employee_id: heroRow.id,
    employee_name: saeonUniverse.hero.name,
    employee_number: saeonUniverse.hero.employeeNumber,
    employee_company: saeonUniverse.hero.entityName,
    employee_org_unit: heroRow.place.split(" › ").at(-1) ?? null,
    employee_position: `${saeonUniverse.hero.gradeLabel} · ${saeonUniverse.hero.roleLabel}`,
    employee_grade: saeonUniverse.hero.gradeLabel,
    employee_hire_date: saeonUniverse.hero.hireDate,
    employee_employment_status: "ACTIVE",
    employee_identity_review_required: false,
    employee_identity_resolution_confidence: "high",
    employee_link_status: "LINKED",
    phone: saeonUniverse.hero.mobilePhoneMasked,
    team: "MAINTENANCE",
    roles: [],
    branch_ids: [heroRow.workplaceId],
    is_active: true,
    is_tenant_ops: false,
    has_passkey: true,
    account_status: "ACTIVE",
    created_at: SAEON_AT,
    tenant: { name: saeonUniverse.tenantName, phase: "OPERATING", go_live_at: "2026-01-01T00:00:00Z" },
  };
}

/** OpenAPI-typed `MeProfileResponse` for the Saeon self-service hero employee (10587). */
export function saeonHeroProfile(overrides?: Partial<S["MeProfileResponse"]>): S["MeProfileResponse"] {
  const hero = saeonHeroUser();
  return {
    employee_id: hero.employee_id!,
    employee_number: hero.employee_number ?? null,
    org_unit: hero.employee_org_unit ?? null,
    grade: hero.employee_grade ?? null,
    position: hero.employee_position ?? null,
    hire_date: hero.employee_hire_date ?? null,
    employment_status: "ACTIVE",
    phone_masked: saeonUniverse.hero.mobilePhoneMasked,
    emergency_contacts_registered: true,
    emergency_contacts_count: 1,
    emergency_contacts: [
      {
        name: saeonUniverse.heroDetails.emergencyContactName,
        relation: "SPOUSE",
        phone_masked: "010-••••-9012",
      },
    ],
    address_masked: saeonUniverse.hero.address,
    bank_account_registered: true,
    open_change_requests: [
      {
        id: "00000000-0000-4000-8800-000000000401",
        field: "address",
        status: "OPEN",
        masked_summary: saeonUniverse.hero.address,
        created_at: "2026-11-02T01:00:00Z",
      },
    ],
    ...overrides,
  };
}

/** OpenAPI-typed self-service `Certificate` fixtures for Saeon hero employee (10587). */
export function saeonHeroCertificates(): S["Certificate"][] {
  const hero = saeonHeroUser();
  return saeonUniverse.heroDetails.certificates.map((cert, index) => ({
    id: `00000000-0000-4000-8850-${padDigits(index + 1, 12)}`,
    employee_id: hero.employee_id!,
    certificate_no: cert.certificateNo,
    kind: cert.kind as S["Certificate"]["kind"],
    items: ["period", "position"],
    purpose: cert.purpose,
    snapshot: {
      name: hero.employee_name!,
      birth: saeonUniverse.hero.birthDate,
      period: { from: saeonUniverse.hero.hireDate, to: saeonUniverse.referenceDate },
      duty: hero.employee_org_unit ?? undefined,
      position: hero.employee_position ?? undefined,
      wage: undefined,
      issuer: saeonUniverse.hero.entityName,
      seal_text: saeonUniverse.hero.entityName,
      seal_png: null,
    },
    replaces_id: null,
    issued_by: hero.id,
    issued_at: cert.issuedAt,
    voided_at: null,
    void_reason: null,
  }));
}

/** OpenAPI-typed refresh token pair carrying the Saeon self-service employee claims. */
export function saeonHeroToken(orgId = "00000000-0000-4000-8000-000000000002"): S["TokenPairResponse"] {
  const hero = saeonHeroUser();
  const claims = {
    sub: hero.id,
    org: orgId,
    name: hero.display_name,
    exp: Math.floor(Date.now() / 1000) + 3600,
  };
  return {
    access_token: `${Buffer.from('{"alg":"none"}').toString("base64url")}.${Buffer.from(JSON.stringify(claims)).toString("base64url")}.mock`,
    token_type: "Bearer",
    refresh_expires_at: "2099-01-01T00:00:00Z",
    requires_passkey_setup: false,
    privacy_consent_accepted: true,
  };
}

function defaultHeroLeaveRequests(hero: S["CurrentUser"]): S["LeaveRequestV2View"][] {
  return [
    {
      id: "00000000-0000-4000-8800-000000000101",
      branch_id: hero.branch_ids[0]!,
      requester_user_id: hero.id,
      subject_employee_id: hero.employee_id!,
      leave_type: "half_day",
      days: 0.5,
      charge_units: "0.500000",
      charge_state: "resolved",
      charge_review_reasons: [],
      request_version: 1,
      charge_version: 1,
      partial_day_period: "am",
      start_date: "2026-11-06",
      end_date: "2026-11-06",
      status: "approved",
      decided_by: "00000000-0000-4000-8000-000000000010",
      decided_at: "2026-11-05T14:20:00+09:00",
      created_at: "2026-11-04T09:15:00+09:00",
    },
    {
      id: "00000000-0000-4000-8800-000000000102",
      branch_id: hero.branch_ids[0]!,
      requester_user_id: hero.id,
      subject_employee_id: hero.employee_id!,
      leave_type: "annual",
      days: 1,
      charge_units: "1.000000",
      charge_state: "resolved",
      charge_review_reasons: [],
      request_version: 1,
      charge_version: 1,
      start_date: "2026-10-23",
      end_date: "2026-10-23",
      status: "approved",
      decided_by: "00000000-0000-4000-8000-000000000010",
      decided_at: "2026-10-20T10:15:00+09:00",
      created_at: "2026-10-19T13:40:00+09:00",
    },
    {
      id: "00000000-0000-4000-8800-000000000103",
      branch_id: hero.branch_ids[0]!,
      requester_user_id: hero.id,
      subject_employee_id: hero.employee_id!,
      leave_type: "annual",
      days: 1,
      charge_units: "1.000000",
      charge_state: "resolved",
      charge_review_reasons: [],
      request_version: 1,
      charge_version: 1,
      start_date: "2026-10-08",
      end_date: "2026-10-08",
      status: "approved",
      decided_by: "00000000-0000-4000-8000-000000000010",
      decided_at: "2026-10-05T11:30:00+09:00",
      created_at: "2026-10-02T16:10:00+09:00",
    },
  ];
}

/** OpenAPI-typed `MyLeaveV2Overview` matching the Saeon self-service employee's leave balance. */
export function saeonMyLeaveOverview(overrides?: {
  filingState?: S["SelfLeaveBalance"]["filing_state"];
  homeBranchId?: string | null;
  accruedDays?: number | null;
  usedDays?: number | null;
  remainingDays?: number | null;
  items?: S["LeaveRequestV2View"][];
}): S["MyLeaveV2Overview"] {
  const hero = saeonHeroUser();
  const { leave } = saeonUniverse.hero;
  const filingState = overrides?.filingState ?? "ready";
  const accrued = overrides && "accruedDays" in overrides ? overrides.accruedDays : leave.grantedDays;
  const used = overrides && "usedDays" in overrides ? overrides.usedDays : leave.usedDays;
  const remaining = overrides && "remainingDays" in overrides ? overrides.remainingDays : leave.remainingDays;
  const toUnits = (v: number | null | undefined) => (v == null ? null : v.toFixed(6));
  return {
    balance: {
      employee_id: hero.employee_id!,
      name: hero.employee_name!,
      org_unit: hero.employee_org_unit ?? null,
      accrued_units: toUnits(accrued),
      used_units: toUnits(used),
      remaining_units: toUnits(remaining),
      filing_state: filingState,
      home_branch_id:
        filingState === "home_branch_required"
          ? null
          : overrides && "homeBranchId" in overrides
            ? overrides.homeBranchId ?? null
            : hero.branch_ids[0]!,
    },
    requests: {
      items: overrides?.items ?? defaultHeroLeaveRequests(hero),
      next_cursor: null,
    },
  };
}

/** OpenAPI-typed `SelfLeaveTeamOverlap` fixture for the Saeon hero's team. */
export function saeonMyLeaveTeamOverlap(overrides?: Partial<S["SelfLeaveTeamOverlap"]>): S["SelfLeaveTeamOverlap"] {
  const hero = saeonHeroUser();
  const teammate = saeonUniverse.attendanceMonth.members[7]!;
  return {
    org_unit: hero.employee_org_unit ?? null,
    active_count: saeonUniverse.attendanceMonth.members.length,
    out_count: 1,
    members_out: [
      {
        employee_id: `00000000-0000-4000-8500-${padDigits(Number(teammate.employeeNumber), 12)}`,
        name: teammate.name,
      },
    ],
    ...overrides,
  };
}

/** OpenAPI-typed `SelfLeaveApprovalPreview` fixture for the Saeon hero employee. */
export function saeonMyLeaveApprovalPreview(
  overrides?: Partial<S["SelfLeaveApprovalPreview"]>,
): S["SelfLeaveApprovalPreview"] {
  const hero = saeonHeroUser();
  const lead = saeonUniverse.attendanceMonth.members[0]!;
  return {
    filing_state: "ready",
    home_branch_id: hero.branch_ids[0]!,
    branch_name: saeonUniverse.hero.workplace,
    org_unit: hero.employee_org_unit ?? null,
    steps: [
      {
        order: 1,
        step_kind: "unit_lead",
        role_label: "TEAM_LEAD",
        approver_name: lead.name,
        approver_position: saeonUniverse.roles.TEAM_LEAD,
      },
      {
        order: 2,
        step_kind: "branch_hr",
        role_label: `${saeonUniverse.hero.workplace} Approver`,
        approver_name: null,
        approver_position: null,
      },
    ],
    ...overrides,
  };
}

/** OpenAPI-typed `LeaveRequestV2View` returned when filing a synthetic leave request. */
export function saeonLeaveRequestView(body: S["LeaveCreateRequest"], seq = 1): S["LeaveRequestV2View"] {
  const hero = saeonHeroUser();
  const days =
    body.leave_type === "half_day"
      ? 0.5
      : Math.max(1, Math.round((Date.parse(`${body.end_date}T00:00:00Z`) - Date.parse(`${body.start_date}T00:00:00Z`)) / 86_400_000) + 1);
  return {
    id: `00000000-0000-4000-8800-${padDigits(seq, 12)}`,
    branch_id: hero.branch_ids[0]!,
    requester_user_id: hero.id,
    subject_employee_id: hero.employee_id!,
    leave_type: body.leave_type,
    days,
    charge_units: null,
    charge_state: "review_required",
    charge_review_reasons: [],
    request_version: 1,
    charge_version: 1,
    ...(body.partial_day_period ? { partial_day_period: body.partial_day_period } : {}),
    start_date: body.start_date,
    end_date: body.end_date,
    status: "pending",
    decided_by: null,
    decided_at: null,
    created_at: `${saeonUniverse.hero.leave.draftDate}T09:00:00Z`,
  };
}

/** OpenAPI-typed `AttendanceScheduleCalendar` for the hero's production crew in a `YYYY-MM` month. */
export function saeonHeroScheduleMonth(month = "2026-11"): S["AttendanceScheduleCalendar"] {
  const hero = saeonHeroUser();
  const year = Number(month.slice(0, 4));
  const mon = Number(month.slice(5, 7));
  const dayCount = new Date(Date.UTC(year, mon, 0)).getUTCDate();
  const days: S["AttendanceScheduleDay"][] = Array.from({ length: dayCount }, (_, i) => {
    const dayNum = i + 1;
    const iso = `${month}-${String(dayNum).padStart(2, "0")}`;
    const dow = new Date(Date.UTC(year, mon - 1, dayNum)).getUTCDay();
    return {
      date: iso,
      kind: dow === 0 || dow === 6 ? "WEEKLY_HOLIDAY" : "WORK",
    };
  });
  return {
    scope_kind: "WORKPLACE",
    scope_id: hero.branch_ids[0]!,
    scope_name: saeonUniverse.hero.shortPlace,
    month,
    stack: [],
    upcoming: [],
    days,
    holidays_loaded: true,
  };
}

/** OpenAPI-typed `OrgStructure` across all 5 legal entities and 40 workplaces. */
export function saeonOrgStructure(): S["OrgStructure"] {
  let deptSeq = 1;
  return {
    tenant_name: saeonUniverse.tenantName,
    phase: "OPERATING",
    unplaced: [],
    entities: saeonUniverse.entities.map(entity => ({
      id: entity.id,
      kind: "LEGAL_ENTITY" as const,
      name: entity.name,
      version: 1,
      headcount: entity.headcount,
      direct_headcount: 0,
      dispatched_headcount: 0,
      chips: [],
      children: entity.workplaces.map((site, siteIdx) => {
        const siteHeadcount = siteIdx === 0
          ? entity.headcount - Math.floor(entity.headcount * 0.6)
          : Math.max(1, Math.floor((entity.headcount * 0.6) / Math.max(1, entity.workplaces.length - 1)));
        return {
          id: site.id,
          kind: "WORKPLACE" as const,
          name: site.name,
          version: 1,
          headcount: siteHeadcount,
          direct_headcount: site.departments.length === 0 ? siteHeadcount : 0,
          dispatched_headcount: 0,
          chips: [],
          children: site.departments.map(deptName => ({
            id: `00000000-0000-4000-8400-${padDigits(deptSeq++, 12)}`,
            kind: "DEPARTMENT" as const,
            name: deptName,
            version: 1,
            headcount: Math.max(1, Math.floor(siteHeadcount / site.departments.length)),
            direct_headcount: Math.max(1, Math.floor(siteHeadcount / site.departments.length)),
            dispatched_headcount: 0,
            chips: [],
            children: [],
          })),
        };
      }),
    })),
  };
}

const SAEON_CHOSUNG_BOUNDS: ReadonlyMap<number, readonly [number, number]> = new Map([
  [0x3131, [0xac00, 0xb097]],
  [0x3134, [0xb098, 0xb2e3]],
  [0x3137, [0xb2e4, 0xb77b]],
  [0x3139, [0xb77c, 0xb9c7]],
  [0x3141, [0xb9c8, 0xbc13]],
  [0x3142, [0xbc14, 0xc0ab]],
  [0x3145, [0xc0ac, 0xc543]],
  [0x3147, [0xc544, 0xc78f]],
  [0x3148, [0xc790, 0xcc27]],
  [0x314a, [0xcc28, 0xce73]],
  [0x314b, [0xce74, 0xd0bf]],
  [0x314c, [0xd0c0, 0xd30b]],
  [0x314d, [0xd30c, 0xd557]],
  [0x314e, [0xd558, 0xd7a3]],
  [0x3132, [0xae4c, 0xb097]],
  [0x3138, [0xb530, 0xb77b]],
  [0x3143, [0xbe60, 0xc0ab]],
  [0x3146, [0xc2f8, 0xc543]],
  [0x3149, [0xc9dc, 0xcc27]],
]);

function parseSaeonEmploymentTypes(params?: URLSearchParams): string[] {
  if (!params) return [];
  return params
    .getAll("employment_type")
    .flatMap(v => v.split(","))
    .map(v => v.trim().toUpperCase())
    .filter(Boolean);
}

function matchesSaeonChosung(name: string, chosung: string): boolean {
  if (!chosung) return true;
  if (chosung.length !== 1) return false;
  const bounds = SAEON_CHOSUNG_BOUNDS.get(chosung.charCodeAt(0));
  if (!bounds) return false;
  const cp = name.trim().charCodeAt(0);
  return cp >= bounds[0] && cp <= bounds[1];
}

/** OpenAPI-typed `EmployeeFacets` matching the boarded roster tiles and facets. */
export function saeonEmployeeFacets(params = new URLSearchParams()): S["EmployeeFacets"] {
  const { counts } = saeonUniverse;
  const board: S["EmployeeFacets"] = {
    total: counts.active,
    status: [
      { value: "ACTIVE", count: counts.active },
      { value: "ON_LEAVE", count: counts.leave },
      { value: "PRE_HIRE", count: counts.joining },
      { value: "EXITED", count: counts.exited },
    ],
    employment_type: [
      { value: "REGULAR", count: 1812 },
      { value: "CONTRACT", count: 196 },
      { value: "PART_TIME", count: 46 },
    ],
    legal_entity: saeonUniverse.entities.map(entity => ({
      value: entity.id,
      count: entity.headcount,
    })),
    workplace: saeonUniverse.entities.flatMap(entity =>
      entity.workplaces.map(site => ({
        value: site.id,
        count: Math.max(1, Math.floor(entity.headcount / entity.workplaces.length)),
      })),
    ),
    review: {
      identity_review_required: 0,
      register_review_required: counts.missingInfo,
      address_missing: counts.missingAddress,
      home_branch_review_required: 0,
      lifecycle_apply_failed: 0,
      contract_ended: 0,
      contract_ending_before: counts.contractEndingSoon,
    },
  };
  // As the server: each group counts every filter but its own (the total and employment types: all of them), over
  // the rows the list returns; a group nothing narrows keeps the board's counts.
  // shortcut: the three status samples count only in the status group and the total; count them in the other groups
  // when a spec reads those chips under a leave, pre-hire or exited filter.
  const all = generateSaeonRoster();
  const narrowed = (...own: string[]) => {
    const rest = new URLSearchParams(params);
    for (const key of own) rest.delete(key);
    const filters = saeonRowFilters(rest);
    return filters.narrowed ? all.filter(filters.row) : null;
  };
  const countBy = (rows: readonly SaeonRosterRow[], keyOf: (row: SaeonRosterRow) => string | null) => {
    const map = new Map<string | null, number>();
    for (const row of rows) map.set(keyOf(row), (map.get(keyOf(row)) ?? 0) + 1);
    return [...map.entries()].map(([value, count]) => ({ value, count }));
  };
  const { sample } = saeonRowFilters(params);
  const { onLeave, preHire, exited } = saeonStatusSampleEmployees();
  const samples: Record<string, S["Employee"]> = { ON_LEAVE: onLeave, PRE_HIRE: preHire, EXITED: exited };
  const statuses = params.getAll("status");
  const single = statuses.length === 1 ? samples[statuses[0]!] : undefined;
  const rows = narrowed(), entityRows = narrowed("legal_entity_id"), placeRows = narrowed("workplace_id");
  const flagged = narrowed("register_review_required", "contract_ending_before");
  return {
    total: single ? Number(sample(single)) : rows?.length ?? board.total,
    status: rows
      ? [{ value: "ACTIVE", count: rows.length }, ...Object.entries(samples).map(([value, e]) => ({ value, count: Number(sample(e)) }))]
      : board.status,
    employment_type: rows ? countBy(rows, row => row.employmentTypeCode) : board.employment_type,
    legal_entity: entityRows ? countBy(entityRows, row => row.entityId) : board.legal_entity,
    workplace: placeRows ? countBy(placeRows, row => (row.place === "" ? null : row.workplaceId)) : board.workplace,
    review: flagged
      ? {
          identity_review_required: 0,
          register_review_required: flagged.filter(row => Boolean(row.missingCode)).length,
          home_branch_review_required: 0,
          lifecycle_apply_failed: 0,
          contract_ended: 0,
          contract_ending_before: params.get("contract_ending_before") ? flagged.filter(row => row.employmentTypeCode === "CONTRACT").length : null,
        }
      : board.review,
  };
}

/** The list's row filters: the roster rows (all employed), the status samples, and whether any filter narrows. */
function saeonRowFilters(params: URLSearchParams) {
  const types = new Set(parseSaeonEmploymentTypes(params));
  const chosung = (params.get("chosung") ?? "").trim();
  const search = (params.get("search") ?? "").trim().toLowerCase();
  const legalEntityId = params.get("legal_entity_id");
  const workplaceId = params.get("workplace_id");
  const registerReview = params.get("register_review_required") === "true";
  const contractEnding = Boolean(params.get("contract_ending_before"));
  return {
    narrowed: Boolean(search || types.size || chosung || legalEntityId || workplaceId || registerReview || contractEnding),
    row: (row: SaeonRosterRow) => {
      if (legalEntityId && row.entityId !== legalEntityId) return false;
      if (workplaceId && (row.place === "" || row.workplaceId !== workplaceId)) return false;
      if (registerReview && !row.missingCode) return false;
      if (contractEnding && row.employmentTypeCode !== "CONTRACT") return false;
      if (types.size > 0 && !types.has(row.employmentTypeCode)) return false;
      if (chosung && !matchesSaeonChosung(row.name, chosung)) return false;
      if (search) {
        const hay = `${row.name} ${row.employeeNumber} ${row.place} ${row.entityName}`.toLowerCase();
        if (!hay.includes(search)) return false;
      }
      return true;
    },
    sample: (e: S["Employee"]) => {
      if (search && !e.name.toLowerCase().includes(search)) return false;
      if (types.size > 0 && (!e.employment_type || !types.has(e.employment_type))) return false;
      if (chosung && !matchesSaeonChosung(e.name, chosung)) return false;
      return true;
    },
  };
}

function rowToEmployee(
  row: SaeonRosterRow,
  overrides: Partial<S["Employee"]> = {},
): S["Employee"] {
  const unplaced = row.place === "";
  return {
    id: row.id,
    person_id: row.id,
    company: row.entityName,
    name: row.name,
    employee_number: row.employeeNumber,
    org_unit_id: null,
    legal_entity_id: row.entityId,
    workplace_id: unplaced ? null : row.workplaceId,
    org_unit: unplaced ? null : row.place,
    position: row.roleLabel ? `${row.gradeLabel} · ${row.roleLabel}` : row.gradeLabel,
    job_title_label: row.gradeLabel,
    position_kind_label: row.roleLabel || null,
    status: "ACTIVE",
    hire_date: row.hireDate,
    employment_type: row.employmentTypeCode,
    register_review_required: Boolean(row.missingCode),
    home_branch_review_required: unplaced,
    identity_resolution_strategy: "employee_number",
    identity_resolution_confidence: "high",
    identity_review_required: false,
    identity_name_only_merge: false,
    next_event: null,
    failed_event: null,
    created_at: SAEON_AT,
    updated_at: SAEON_AT,
    ...overrides,
  };
}

/** OpenAPI-typed slice of `Employee` records from the deterministic 2,054-row roster. */
export function saeonRosterEmployees(offset = 1277, limit = 22): S["Employee"][] {
  return generateSaeonRoster()
    .slice(offset, offset + limit)
    .map(row => rowToEmployee(row));
}

const SAEON_ORG_CHANGE_ID = "00000000-0000-4000-8600-000000000418";

function kstDaysBetween(fromIso: string, toIso: string): number {
  const fromMs = Date.parse(`${fromIso}T00:00:00+09:00`);
  const toMs = Date.parse(`${toIso}T00:00:00+09:00`);
  return Math.round((toMs - fromMs) / 86_400_000);
}

/** OpenAPI-typed `ActionInboxResponse` matching the boarded 10-row Saeon Console worklist. */
export function saeonWorklistInbox(): S["ActionInboxResponse"] & {
  attention_filters: { key: "all" | "approvals" | "today" | "overdue"; total: number; total_is_exact: boolean }[];
} {
  const { worklist, referenceDate, approval } = saeonUniverse;
  const orgUnits = saeonOrgStructure().entities[0]?.children?.[0]?.children ?? [];
  const items: S["ActionInboxItem"][] = worklist.items.map((row, index) => {
    const daysRemaining = row.dueDate ? kstDaysBetween(referenceDate, row.dueDate) : null;
    const dueTone: S["ActionInboxItem"]["dueTone"] =
      daysRemaining != null && daysRemaining < 0
        ? "danger"
        : daysRemaining === 0 || row.kind === "approval"
          ? "warn"
          : "neutral";
    const isPrimaryApproval = row.id === approval.documentNumber;
    const isSecondaryApproval = row.kind === "approval" && !isPrimaryApproval;
    const isAttendanceClose = row.id === "att-close-1";
    const kind =
      isPrimaryApproval
        ? "org_change_approve"
        : isSecondaryApproval
          ? "approval"
          : isAttendanceClose
            ? "period_unlock"
            : row.statutory && row.id.startsWith("ins-")
              ? "insurance_filing"
              : row.statutory && row.id.startsWith("exit-")
                ? "hr_exit_settle"
                : row.id.startsWith("exit-")
                  ? "hr_exit_confirm"
                  : row.id.startsWith("probation-")
                    ? "contract_renewal"
                    : row.id.startsWith("missing-")
                      ? "register_review"
                      : "hr_request";
    const linkKind =
      isPrimaryApproval
        ? "org_change"
        : isSecondaryApproval
          ? "approval_run"
          : isAttendanceClose
            ? "period_lock"
            : kind === "insurance_filing"
              ? "statutory"
              : kind.startsWith("hr_exit")
                ? "exit_case"
                : kind === "contract_renewal" || kind === "register_review"
                  ? "employee"
                  : "change_request";
    const linkId = isPrimaryApproval
      ? SAEON_ORG_CHANGE_ID
      : `00000000-0000-4000-8600-${padDigits(index + 1, 12)}`;

    return {
      id: row.id,
      kind,
      urg: daysRemaining != null && daysRemaining < 0 ? "now" : daysRemaining === 0 ? "today" : "wait",
      ref: isPrimaryApproval ? approval.documentNumber : "",
      title: row.title,
      site: row.subject,
      who: isPrimaryApproval ? approval.steps[0]?.actor : undefined,
      due: row.dueDate ? `${row.dueDate}T09:00:00+09:00` : undefined,
      due_basis: row.statutory ? "statutory" : undefined,
      dueTone,
      links: [{ kind: linkKind, id: linkId }],
      done: false,
      lane: "turn",
      days_remaining: daysRemaining,
      can_decide: isPrimaryApproval || isSecondaryApproval ? true : undefined,
      snooze: row.kind === "approval" ? { allowed: false, reason: "blocks_others" } : { allowed: true },
      context: {
        ...(isPrimaryApproval
          ? {
              command: "approve" as const,
              drafter: approval.steps[0]?.actor,
              reason: row.reason,
            }
          : { reason: row.reason }),
        ...(isAttendanceClose ? { worksite_name: saeonUniverse.entities[0]!.workplaces[1]!.name } : {}),
        ...(kind === "register_review"
          ? {
              register: { missing_fields: ["address"] },
              review_count: saeonUniverse.counts.missingAddress,
            }
          : {}),
        ...(row.id.startsWith("probation-") ? { review_count: saeonUniverse.counts.probationEnding } : {}),
        ...(orgUnits[0] && isPrimaryApproval ? { worksite_name: undefined } : {}),
      },
    };
  });

  items.push({
    id: "payroll-oct-1",
    kind: "payroll",
    urg: "wait",
    ref: "",
    title: `${saeonUniverse.payrollRun.yearMonth} ${t("accessCodes.domain.pay")}`,
    site: `${saeonUniverse.payrollRun.entityName} · ${t("home.worklist.personCount", { count: saeonUniverse.payrollRun.headcount })}`,
    due: undefined,
    dueTone: "neutral",
    links: [{ kind: "pay_run", id: "00000000-0000-4000-8600-000000000011" }],
    done: false,
    lane: "turn",
    days_remaining: null,
    snooze: { allowed: true },
    context: {
      reason: `${t("payroll.create.payDate")} ${saeonUniverse.payrollRun.payDate.slice(5)} · ${t("accessCodes.domain.bank")} ${t("person.field.notSet")} ${t("home.worklist.personCount", { count: saeonUniverse.payrollRun.missingBankAccountCount })}`,
    },
  });

  return {
    items,
    total: worklist.totalCount,
    total_is_exact: true,
    next_cursor: null,
    unavailable: [],
    counts: {
      turn: { total: worklist.totalCount, total_is_exact: true },
      waiting: { total: 4, total_is_exact: true },
      scheduled: { total: 2, total_is_exact: true },
      failures: { total: 0, total_is_exact: true },
    },
    attention_filters: [
      { key: "all", total: worklist.totalCount, total_is_exact: true },
      { key: "approvals", total: worklist.approvalCount, total_is_exact: true },
      { key: "today", total: worklist.todayCount, total_is_exact: true },
      { key: "overdue", total: worklist.overdueCount, total_is_exact: true },
    ],
    upcoming: [],
    snooze_presets: [
      { key: "short", date: "2026-11-11" },
      { key: "next_week", date: "2026-11-16" },
      { key: "long", date: "2026-11-24" },
    ],
    has_work: true,
    quick_starts: [],
    as_of: `${referenceDate}T00:00:00Z`,
    available_filters: ["turn", "waiting", "scheduled", "deadlines", "failures"],
  };
}

/** OpenAPI-typed `OrgChangeDetail` for boarded approval document `OC-2026-0418`. */
export function saeonApprovalOrgChange(): S["OrgChangeDetail"] {
  const { approval } = saeonUniverse;
  const roleKeys: S["OrgChangeApprovalRoleKey"][] = ["executive", "hr", "executive"];
  return {
    id: SAEON_ORG_CHANGE_ID,
    code: approval.documentNumber,
    kind: "REORG",
    status: "IN_APPROVAL",
    target: {
      kind: "ORG_UNIT",
      ref: "00000000-0000-4000-8400-000000000002",
      label: approval.title,
    },
    effectiveDate: approval.effectiveDate,
    reason: approval.reason,
    headcount: approval.transferredCount,
    siteCount: 1,
    teamCount: 2,
    draftedBy: "00000000-0000-4000-8000-000000000002",
    draftedByName: approval.steps[0] ? `${approval.steps[0].actor} · ${approval.steps[0].unit}` : null,
    createdAt: `${approval.draftedDate}T09:00:00+09:00`,
    updatedAt: SAEON_AT,
    proposal: [
      {
        op: "REASSIGN_ORG_UNIT",
        fromOrgUnit: "00000000-0000-4000-8400-000000000003",
        toOrgUnit: "00000000-0000-4000-8400-000000000002",
        scope: { company: "00000000-0000-4000-8200-000000000001" },
      },
      {
        op: "DISSOLVE_ORG_UNIT",
        orgUnitId: "00000000-0000-4000-8400-000000000003",
        mergedInto: "00000000-0000-4000-8400-000000000002",
      },
    ],
    preflight: {
      computedAt: SAEON_AT,
      stale: false,
      blockers: [],
      warnings: [],
      headcount: approval.afterHeadcount,
      dependentsTotal: 1,
    },
    approvalSteps: approval.steps.map((step, index) => ({
      id: `00000000-0000-4000-8700-${padDigits(index + 1, 12)}`,
      stepOrder: step.step,
      roleKey: roleKeys[index] ?? "hr",
      decision: step.status === "DONE" ? "APPROVED" : "PENDING",
      decidedByName: `${step.actor} · ${step.unit}`,
      decidedAt: step.completedDate ? `${step.completedDate}T09:00:00+09:00` : undefined,
    })),
    settlementItems: [],
    events: [],
  };
}

const SAEON_PAYROLL_RUN_ID = "00000000-0000-4000-8600-000000000011";

/** OpenAPI-typed `PayGroups` across all five Saeon legal entities. */
export function saeonPayGroups(): PayGroups {
  return {
    legal_entities: saeonUniverse.entities.map(entity => ({ id: entity.id, name: entity.name })),
    items: saeonUniverse.entities.map((entity, index) => ({
      id: `00000000-0000-4000-8500-${padDigits(index + 1, 12)}`,
      legal_entity_id: entity.id,
      name: `${entity.name.replace(/^\([^)]+\)|\([^)]+\)$/g, "").trim()} ${t("payroll.group")}`,
      pay_date_rule: { day: 25 as const, month_offset: 1 as const, non_business_day: "PREVIOUS" as const },
      base_period: { start_day: "FIRST" as const, month_offset: 0 as const },
      variable_period: { start_day: 16 as const, month_offset: -1 as const },
      proration: "CALENDAR_DAYS" as const,
      channel: "FILE_GENERIC" as const,
      sensitive: false,
      pay_basis_allowed: ["MONTHLY" as const],
    })),
  };
}

function toLineSummary(
  lineId: string,
  employeeId: string,
  displayName: string,
  company: string,
  meta: {
    employeeNumber: string;
    orgUnit: string;
    position: string;
    paidHolidayDays: number;
  },
  calc: ReturnType<typeof saeonPayrollRow>,
): S["PayrollLineSummary"] {
  return {
    id: lineId,
    employee_id: employeeId,
    employee_number: meta.employeeNumber,
    employee_display_name: displayName,
    employee_company: company,
    org_unit: meta.orgUnit,
    position: meta.position,
    work_days: saeonUniverse.attendanceMonth.scheduledWorkDays + meta.paidHolidayDays,
    paid_holiday_days: meta.paidHolidayDays,
    overtime_hours: calc.overtimeHours,
    leave_used: 0,
    gross_pay_source_present: true,
    net_pay_source_present: calc.bankAccountRegistered,
    bank_account_registered: calc.bankAccountRegistered,
    nts_tax_row_status: "VERIFIED_SOURCE_ROW",
    calculation_status: calc.bankAccountRegistered ? "READY_FOR_REVIEW" : "BLOCKED_LEGAL_GATE",
    blockers: calc.bankAccountRegistered ? [] : ["ACCOUNT_VERIFICATION"],
    base_pay_won: calc.basePay,
    overtime_pay_won: calc.overtimePay,
    meal_allowance_won: calc.mealAllowance,
    taxable_won: calc.taxablePay,
    gross_won: calc.grossPay,
    deductions: [
      { code: "NATIONAL_PENSION", label_ko: t("enum.insurer.NPS"), amount_won: calc.nationalPension, source_url: "https://www.nps.or.kr" },
      { code: "HEALTH_INSURANCE", label_ko: t("enum.insurer.NHIS"), amount_won: calc.healthInsurance, source_url: "https://www.nhis.or.kr" },
      { code: "LONG_TERM_CARE", label_ko: t("payroll.run.col.longTermCare"), amount_won: calc.longTermCare, source_url: "https://www.nhis.or.kr" },
      { code: "EMPLOYMENT_INSURANCE", label_ko: t("enum.insurer.EI"), amount_won: calc.employmentInsurance, source_url: "https://www.ei.go.kr" },
      { code: "INCOME_TAX", label_ko: t("payroll.run.col.incomeTax"), amount_won: calc.incomeTax, source_url: "https://www.nts.go.kr" },
      { code: "LOCAL_INCOME_TAX", label_ko: t("payroll.run.col.localIncomeTax"), amount_won: calc.localIncomeTax, source_url: "https://www.nts.go.kr" },
    ],
    total_deductions_won: calc.totalDeductions,
    net_won: calc.netPay,
    tax_table_version: saeonUniverse.payrollRun.yearMonth,
  };
}

/** OpenAPI-typed `PayrollRunDetail` matching the boarded 2026-10 Saeon payroll run and window rows. */
export function saeonPayrollRunDetail(
  options: { offset?: number; limit?: number; missing_bank_only?: boolean; attention_only?: boolean; q?: string } = {},
): S["PayrollRunDetail"] {
  const { payrollRun, attendanceMonth } = saeonUniverse;
  const entity = saeonUniverse.entities[payrollRun.entityIndex]!;
  const offset = Math.max(0, options.offset ?? 0);
  const limit = Math.max(1, options.limit ?? 50);
  const missingBankOnly = Boolean(options.missing_bank_only);
  const attentionOnly = Boolean(options.attention_only);
  const needle = options.q?.trim().toLowerCase() ?? "";
  const paidHolidayDays = attendanceMonth.weekdayHolidays;
  const roster = generateSaeonRoster();
  const rosterByNumber = new Map(roster.map(row => [row.employeeNumber, row]));
  const windowNumbers = new Set(payrollRun.windowRows.map(row => row.employeeNumber));

  const headLines: S["PayrollLineSummary"][] = payrollRun.windowRows.map((row, index) => {
    const match = rosterByNumber.get(row.employeeNumber);
    const calc = saeonPayrollRow(row.employeeNumber, row.gradeCode, row.overtimeHours, row.bankAccountRegistered);
    const employeeId = match?.id ?? `00000000-0000-4000-8300-${padDigits(index + 1, 12)}`;
    const position = match?.roleLabel ? `${row.gradeLabel} \u00B7 ${match.roleLabel}` : row.gradeLabel;
    return toLineSummary(
      `00000000-0000-4000-8800-${padDigits(index + 1, 12)}`,
      employeeId,
      row.name,
      entity.name,
      {
        employeeNumber: row.employeeNumber,
        orgUnit: row.place,
        position,
        paidHolidayDays,
      },
      calc,
    );
  });

  const tailLines: S["PayrollLineSummary"][] = roster
    .filter(row => !windowNumbers.has(row.employeeNumber))
    .slice(0, Math.max(0, payrollRun.headcount - headLines.length))
    .map((row, index) => {
      const bankRegistered = index !== 0;
      const calc = saeonPayrollRow(row.employeeNumber, row.gradeCode, index % 4 === 0 ? 4 : 0, bankRegistered);
      const position = row.roleLabel ? `${row.gradeLabel} \u00B7 ${row.roleLabel}` : row.gradeLabel;
      return toLineSummary(
        `00000000-0000-4000-8800-${padDigits(headLines.length + index + 1, 12)}`,
        row.id,
        row.name,
        entity.name,
        {
          employeeNumber: row.employeeNumber,
          orgUnit: row.place,
          position,
          paidHolidayDays,
        },
        calc,
      );
    });

  const allLines = [...headLines, ...tailLines];
  const filtered = allLines.filter(line => {
    if (missingBankOnly && line.bank_account_registered) return false;
    if (
      attentionOnly &&
      line.bank_account_registered &&
      line.blockers.length === 0 &&
      line.calculation_status !== "BLOCKED_LEGAL_GATE"
    ) {
      return false;
    }
    if (!needle) return true;
    return (
      line.employee_display_name.toLowerCase().includes(needle) ||
      (line.employee_number?.toLowerCase().includes(needle) ?? false) ||
      (line.org_unit?.toLowerCase().includes(needle) ?? false) ||
      (line.position?.toLowerCase().includes(needle) ?? false)
    );
  });

  const isInitialBoardWindow = !missingBankOnly && !attentionOnly && !needle && offset === 0;
  const lines = isInitialBoardWindow
    ? filtered.slice(0, Math.min(headLines.length, limit))
    : filtered.slice(offset, offset + limit);

  return {
    run: {
      id: SAEON_PAYROLL_RUN_ID,
      legal_entity_id: entity.id,
      pay_group_id: "00000000-0000-4000-8500-000000000001",
      kind: "REGULAR",
      attribution_month: payrollRun.yearMonth,
      pay_date: payrollRun.payDate,
      period_start: "2026-10-01",
      period_end: "2026-10-31",
      variable_period_start: "2026-09-16",
      variable_period_end: "2026-10-15",
      source_label: `${payrollRun.yearMonth} ${t("payroll.title")}`,
      status: "CALCULATED",
      calculation_enabled: true,
      created_at: SAEON_AT,
      updated_at: SAEON_AT,
    },
    legal_basis: {},
    source_summary: {},
    lines,
    lines_total: filtered.length,
    lines_limit: limit,
    lines_offset: offset,
    exceptions_open: payrollRun.missingBankAccountCount,
    exceptions_total: payrollRun.missingBankAccountCount,
    missing_bank_account_count: payrollRun.missingBankAccountCount,
    calculation: {
      version: 1,
      calculated_at: SAEON_AT,
      calculated_lines: payrollRun.headcount - payrollRun.missingBankAccountCount,
      blocked_lines: payrollRun.missingBankAccountCount,
      payable: false,
      kernel_rate_table: "2026-KR",
      total_gross_won: payrollRun.grossTotal,
      total_deductions_won: payrollRun.deductionTotal,
      total_net_won: payrollRun.netTotal,
    },
    disbursement: null,
    payslip_delivery: null,
  };
}

/** OpenAPI-typed `Employee[]` matching every row in `saeonUniverse.payrollRun.windowRows`. */
export function saeonPayrollEmployees(): S["Employee"][] {
  const { payrollRun } = saeonUniverse;
  const entity = saeonUniverse.entities[payrollRun.entityIndex]!;
  const rosterByNumber = new Map(generateSaeonRoster().map(row => [row.employeeNumber, row]));

  return payrollRun.windowRows.map((row, index) => {
    const match = rosterByNumber.get(row.employeeNumber);
    const siteName = row.place.split(" \u203A ")[0]!;
    const site = entity.workplaces.find(w => w.name === siteName) ?? entity.workplaces[0]!;
    return {
      id: match?.id ?? `00000000-0000-4000-8300-${padDigits(index + 1, 12)}`,
      company: entity.name,
      name: row.name,
      employee_number: row.employeeNumber,
      org_unit_id: null,
      legal_entity_id: entity.id,
      workplace_id: site.id,
      org_unit: row.place,
      position: match?.roleLabel ? `${row.gradeLabel} \u00B7 ${match.roleLabel}` : row.gradeLabel,
      job_title_label: row.gradeLabel,
      position_kind_label: match?.roleLabel || null,
      status: "ACTIVE",
      hire_date: match?.hireDate ?? "2020-01-01",
      employment_type: match?.employmentTypeCode ?? "REGULAR",
      home_branch_review_required: false,
      identity_resolution_strategy: "employee_number",
      identity_resolution_confidence: "high",
      identity_review_required: false,
      identity_name_only_merge: false,
      next_event: null,
      failed_event: null,
      created_at: SAEON_AT,
      updated_at: SAEON_AT,
    };
  });
}

/** OpenAPI-typed `PayrollRates` matching the statutory rates used by `saeonPayrollRow()`. */
export function saeonPayrollRates(): S["PayrollRates"] {
  const baseCitation = {
    effective_from: "2026-01-01",
    effective_to_exclusive: "2027-01-01",
    floor_won: null,
    cap_won: null,
    instrument_ko: t("payroll.reference.title"),
    article_ko: raw.statutory.articles.baseArticle,
    promulgation_ko: raw.statutory.articles.basePromulgation,
    enforced_on: "2026-01-01",
    retrieved_on: "2026-10-29",
    provenance_ko: t("payroll.reference.ACTIVE"),
    status: "ACTIVE" as const,
  };
  return {
    country_code: "KR",
    adopted: true,
    items: [
      {
        ...baseCitation,
        code: "NATIONAL_PENSION_EMPLOYEE",
        name: t("enum.insurer.NPS"),
        value: "45/1000",
        rate_num: 45,
        rate_den: 1000,
        basis: "PENSION_STANDARD_INCOME",
        bearer: "EMPLOYEE_WHOLE",
        source_url: "https://www.nps.or.kr",
      },
      {
        ...baseCitation,
        code: "HEALTH_INSURANCE_TOTAL",
        name: t("enum.insurer.NHIS"),
        value: "7090/100000",
        rate_num: 7090,
        rate_den: 100_000,
        basis: "MONTHLY_REMUNERATION",
        bearer: "HALF_EACH",
        source_url: "https://www.nhis.or.kr",
      },
      {
        ...baseCitation,
        code: "LONG_TERM_CARE_TOTAL",
        name: t("payroll.run.col.longTermCare"),
        value: "1295/10000",
        rate_num: 1295,
        rate_den: 10_000,
        basis: "HEALTH_INSURANCE_PREMIUM",
        bearer: "HALF_EACH",
        source_url: "https://www.nhis.or.kr",
      },
      {
        ...baseCitation,
        code: "EMPLOYMENT_INSURANCE_EMPLOYEE",
        name: t("enum.insurer.EI"),
        value: "9/1000",
        rate_num: 9,
        rate_den: 1000,
        basis: "MONTHLY_REMUNERATION",
        bearer: "EMPLOYEE_WHOLE",
        source_url: "https://www.ei.go.kr",
      },
      {
        ...baseCitation,
        code: "SIMPLIFIED_WITHHOLDING_TABLE",
        name: t("payroll.run.rateNote.simplifiedTax"),
        value: null,
        rate_num: null,
        rate_den: null,
        basis: "NOT_APPLICABLE",
        bearer: "NOT_APPLICABLE",
        source_url: "https://www.nts.go.kr",
      },
    ],
  };
}

export const SAEON_HERO_ID = "00000000-0000-4000-8300-000000001287";
export const SAEON_EXITED_ID = "00000000-0000-4000-8300-000000009003";
const SAEON_ON_LEAVE_ID = "00000000-0000-4000-8300-000000009001";
const SAEON_PRE_HIRE_ID = "00000000-0000-4000-8300-000000009002";

function saeonStatusSampleEmployees(): Record<"onLeave" | "preHire" | "exited", S["Employee"]> {
  const make = (
    sample: {
      seq: number;
      name: string;
      employeeNumber: string;
      entityIndex: number;
      place: string;
      gradeCode: string;
      roleCode: string | null;
      employmentTypeCode: string;
      hireDate: string;
      statusSince?: string;
      expectedReturnDate?: string;
      exitDate?: string;
    },
    status: "ON_LEAVE" | "PRE_HIRE" | "EXITED",
  ): S["Employee"] => {
    const entity = entities[sample.entityIndex]!;
    const siteName = sample.place.split(" › ")[0]!;
    const site = entity.workplaces.find(w => w.name === siteName) ?? entity.workplaces[0]!;
    const gradeLabel = raw.grades[sample.gradeCode as SaeonGradeCode];
    const roleLabel = sample.roleCode ? raw.roles[sample.roleCode as SaeonRoleCode] : "";
    return {
      id: `00000000-0000-4000-8300-${padDigits(sample.seq, 12)}`,
      person_id: `00000000-0000-4000-8300-${padDigits(sample.seq, 12)}`,
      company: entity.name,
      name: sample.name,
      employee_number: sample.employeeNumber,
      org_unit_id: null,
      legal_entity_id: entity.id,
      workplace_id: site.id,
      org_unit: sample.place,
      position: roleLabel ? `${gradeLabel} · ${roleLabel}` : gradeLabel,
      job_title_label: gradeLabel,
      position_kind_label: roleLabel || null,
      status,
      hire_date: sample.hireDate,
      exit_date: sample.exitDate ?? null,
      status_since: sample.statusSince,
      expected_return_date: sample.expectedReturnDate,
      employment_type: sample.employmentTypeCode,
      register_review_required: false,
      home_branch_review_required: false,
      identity_resolution_strategy: "employee_number",
      identity_resolution_confidence: "high",
      identity_review_required: false,
      identity_name_only_merge: false,
      next_event: null,
      failed_event: null,
      created_at: SAEON_AT,
      updated_at: SAEON_AT,
    };
  };
  const { statusSamples } = saeonUniverse;
  return {
    onLeave: make(statusSamples.onLeave, "ON_LEAVE"),
    preHire: make(statusSamples.preHire, "PRE_HIRE"),
    exited: make(statusSamples.exited, "EXITED"),
  };
}

export function saeonLegalEntities(): { items: S["LegalEntity"][] } {
  const items: S["LegalEntity"][] = entities.map((entity, idx) => ({
    id: entity.id,
    biz_kind: "CORPORATION",
    crn: { value: entity.crn, display: entity.crnFormatted },
    needs_confirmation: false,
    identity_locked: true,
    founding: false,
    can_manage: true,
    closed_on: null,
    primary_workplace_id: entity.workplaces[0]?.id ?? null,
    head_office_workplace_id: entity.workplaces[0]?.id ?? null,
    head_office_has_no_workplace: false,
    current: {
      version: 1,
      effective_from: "2018-01-01",
      before_first_record: false,
      name: entity.name,
      display_name: entity.name,
      representation_mode: "SINGLE",
      representatives: [saeonUniverse.adminActor.name],
      additional_representatives: 0,
      change_mode: "GOVERNED",
    },
    scheduled: [],
    registrations: [],
    workplaces: entity.workplaces.map((site, siteIdx) => ({
      id: site.id,
      legal_entity_id: entity.id,
      registration_todo: false,
      is_primary: siteIdx === 0,
      is_head_office: site.headOffice,
      needs_confirmation: false,
      can_manage: true,
      current: {
        version: 1,
        effective_from: "2018-01-01",
        before_first_record: false,
        name: site.name,
        is_construction_site: false,
        status: "CONTINUING",
        change_mode: "GOVERNED",
      },
      insurance: [],
      withholding: { kind: site.headOffice ? "ENTITY_HEAD_OFFICE" : "WORKPLACE", workplace_id: site.id },
      headcount: Math.max(1, Math.floor(entity.headcount / entity.workplaces.length)),
      regular_workers: {
        status: "HOLD",
        value: null,
        basis: "LSA_DECREE_7_2",
        missing: [],
        live_headcount: Math.max(1, Math.floor(entity.headcount / entity.workplaces.length)),
      },
    })),
    regular_workers: {
      status: "HOLD",
      value: null,
      basis: "LSA_DECREE_7_2",
      missing: [],
      live_headcount: entity.headcount,
    },
    as_of: saeonUniverse.referenceDate,
    known_at: SAEON_AT,
    read_only: idx > 4,
  }));
  return { items };
}

export function saeonOrgUnits() {
  const structure = saeonOrgStructure();
  return structure.entities.flatMap(entity =>
    (entity.children ?? []).flatMap(site => [
      {
        id: site.id,
        name: site.name,
        kind: "SITE" as const,
        parentId: null,
        status: "ACTIVE" as const,
        effectiveFrom: "2020-01-01",
        headcount: site.headcount,
        updatedAt: SAEON_AT,
      },
      ...(site.children ?? []).map(dept => ({
        id: dept.id,
        name: dept.name,
        kind: "DEPARTMENT" as const,
        parentId: site.id,
        status: "ACTIVE" as const,
        effectiveFrom: "2020-01-01",
        headcount: dept.headcount,
        updatedAt: SAEON_AT,
      })),
    ]),
  );
}

export function saeonFilterEmployees(params: URLSearchParams): S["EmployeePage"] {
  const ids = params.getAll("ids").flatMap(v => v.split(",")).filter(Boolean);
  const numbers = params.getAll("employee_number").flatMap(v => v.split(",")).filter(Boolean);
  const statuses = params.getAll("status").filter(Boolean);
  const filters = saeonRowFilters(params);
  const matchesSampleFilters = filters.sample;
  const sort = params.get("sort") ?? "";
  const cursor = params.get("cursor") ?? "";
  const limit = Math.min(1000, Math.max(1, Number(params.get("limit") ?? 100) || 100));

  const samples = saeonStatusSampleEmployees();
  if (ids.length > 0) {
    const idSet = new Set(ids);
    const sampleList = [samples.onLeave, samples.preHire, samples.exited];
    const fromRoster = generateSaeonRoster().filter(r => idSet.has(r.id)).map(r => rowToEmployee(r));
    const fromSamples = sampleList.filter(e => idSet.has(e.id));
    const items = [...fromRoster, ...fromSamples].sort((a, b) => a.id.localeCompare(b.id));
    return { items, total: items.length, limit: Math.max(limit, items.length), offset: 0, next_cursor: null };
  }
  if (numbers.length > 0) {
    const numSet = new Set(numbers);
    const sampleList = [samples.onLeave, samples.preHire, samples.exited];
    const fromRoster = generateSaeonRoster().filter(r => numSet.has(r.employeeNumber)).map(r => rowToEmployee(r));
    const fromSamples = sampleList.filter(e => e.employee_number && numSet.has(e.employee_number));
    const items = [...fromRoster, ...fromSamples];
    return { items, total: items.length, limit: Math.max(limit, items.length), offset: 0, next_cursor: null };
  }
  if (statuses.length === 1 && statuses[0] === "ON_LEAVE") {
    const items = [samples.onLeave].filter(matchesSampleFilters);
    return { items, total: items.length, limit, offset: 0, next_cursor: null };
  }
  if (statuses.length === 1 && statuses[0] === "PRE_HIRE") {
    const items = [samples.preHire].filter(matchesSampleFilters);
    return { items, total: items.length, limit, offset: 0, next_cursor: null };
  }
  if (statuses.length === 1 && statuses[0] === "EXITED") {
    const items = [samples.exited].filter(matchesSampleFilters);
    return { items, total: items.length, limit, offset: 0, next_cursor: null };
  }

  const all = generateSaeonRoster();
  const isUnfilteredBoard = limit <= 100 && !filters.narrowed && !cursor && (!sort || sort === "name");

  if (isUnfilteredBoard) {
    return {
      items: saeonRosterEmployees(1277, 22),
      total: all.length,
      limit: 22,
      offset: 1277,
      next_cursor: "offset:1299",
    };
  }

  let matched = all.filter(filters.row);

  if (sort) {
    const desc = sort.startsWith("-");
    const field = desc ? sort.slice(1) : sort;
    matched = [...matched].sort((a, b) => {
      const cmp =
        field === "employee_number"
          ? a.employeeNumber.localeCompare(b.employeeNumber)
          : field === "hire_date"
            ? a.hireDate.localeCompare(b.hireDate)
            : a.name.localeCompare(b.name, "ko");
      return desc ? -cmp : cmp;
    });
  }

  const offset = cursor.startsWith("offset:") ? Math.max(0, Number(cursor.slice(7)) || 0) : 0;
  const pageRows = matched.slice(offset, offset + limit).map(row => rowToEmployee(row));
  const nextOffset = offset + pageRows.length;
  return {
    items: pageRows,
    total: matched.length,
    limit,
    offset,
    next_cursor: nextOffset < matched.length ? `offset:${nextOffset}` : null,
  };
}

function findRosterOrSampleEmployee(id: string): { employee: S["Employee"]; rrn: string; rrnMasked: string; birthDate: string; basePay: number; missingCode: SaeonMissingCode | null } {
  const samples = saeonStatusSampleEmployees();
  if (id === SAEON_EXITED_ID) {
    return {
      employee: samples.exited,
      rrn: syntheticInvalidRrn("1986-04-12", 1, 9003),
      rrnMasked: maskRrn(syntheticInvalidRrn("1986-04-12", 1, 9003)),
      birthDate: "1986-04-12",
      basePay: BASE_PAY_BY_GRADE.MANAGER,
      missingCode: null,
    };
  }
  if (id === SAEON_ON_LEAVE_ID) {
    return {
      employee: samples.onLeave,
      rrn: syntheticInvalidRrn("1992-07-05", 2, 9001),
      rrnMasked: maskRrn(syntheticInvalidRrn("1992-07-05", 2, 9001)),
      birthDate: "1992-07-05",
      basePay: BASE_PAY_BY_GRADE.SENIOR_STAFF,
      missingCode: null,
    };
  }
  if (id === SAEON_PRE_HIRE_ID) {
    return {
      employee: samples.preHire,
      rrn: syntheticInvalidRrn("1999-11-18", 1, 9002),
      rrnMasked: maskRrn(syntheticInvalidRrn("1999-11-18", 1, 9002)),
      birthDate: "1999-11-18",
      basePay: BASE_PAY_BY_GRADE.STAFF,
      missingCode: null,
    };
  }
  const roster = generateSaeonRoster();
  const row = roster.find(r => r.id === id) ?? roster[1286]!;
  return {
    employee: rowToEmployee(row),
    rrn: row.rrn,
    rrnMasked: row.rrnMasked,
    birthDate: row.birthDate,
    basePay: BASE_PAY_BY_GRADE[row.gradeCode],
    missingCode: row.missingCode,
  };
}

export function saeonEmployeeDetail(id: string): S["EmployeeDetail"] {
  const found = findRosterOrSampleEmployee(id);
  const { employee, basePay } = found;
  const isHero = employee.id === SAEON_HERO_ID;
  const isExited = employee.status === "EXITED";
  const empType = (employee.employment_type ?? "REGULAR") as S["EmployeeEmploymentDetail"]["employment_type"];
  return {
    employee: isHero
      ? {
          ...employee,
          next_event: {
            id: `00000000-0000-4000-8900-${padDigits(saeonUniverse.heroDetails.scheduledEvent.seq, 12)}`,
            event_type: "TRANSFER",
            effective_date: saeonUniverse.heroDetails.scheduledEvent.effectiveDate,
          },
        }
      : employee,
    employment: {
      employment_type: empType,
      phone_e164: isHero ? saeonUniverse.hero.mobilePhoneMasked : maskMobilePhone(`010-0000-${employee.employee_number?.slice(-4) ?? "0000"}`),
      base_pay: String(basePay),
      currency: "KRW",
      contract_start_date: empType === "CONTRACT" ? employee.hire_date ?? null : null,
      contract_end_date: empType === "CONTRACT" ? "2026-12-31" : null,
    },
    allowed_events: isExited
      ? []
      : (["TRANSFER", "PROMOTE", "LEAVE_OF_ABSENCE", "APPOINT"] as const).map(event_type => ({
          event_type,
          required_signoffs: [],
        })),
    allowed_scheduled_events: isExited
      ? []
      : (["TRANSFER", "PROMOTE"] as const).map(event_type => ({
          event_type,
          required_signoffs: [],
        })),
    schedule_after: isHero ? saeonUniverse.heroDetails.scheduledEvent.effectiveDate : null,
    classification: {
      grade_id: null,
      job_title_id: null,
      position_kind_id: null,
      job_id: null,
      job_family_id: null,
    },
    ...(isExited
      ? {
          retention: {
            kept_until: saeonUniverse.statusSamples.exited.keptUntil,
            rule: {
              code: "LSA_42",
              value: 3,
              unit: "YEARS",
              instrument: saeonUniverse.statusSamples.exited.retentionInstrument,
              article: saeonUniverse.statusSamples.exited.retentionArticle,
              source_url: null,
              retrieved_on: null,
              provenance: null,
              release_disposition: saeonUniverse.statusSamples.exited.retentionDisposition,
              exception_grounds: [],
            },
          },
        }
      : {}),
  };
}

export function saeonPersonalFacts(id: string): S["EmployeePersonalFacts"] {
  const { employee } = findRosterOrSampleEmployee(id);
  const isHero = employee.id === SAEON_HERO_ID;
  return {
    employee_id: employee.id,
    updated_at: SAEON_AT,
    name_hanja: isHero ? saeonUniverse.heroDetails.nameHanja : null,
    name_en: isHero ? saeonUniverse.heroDetails.nameEn : null,
    nationality: saeonUniverse.hero.nationality,
    personal_email: isHero ? saeonUniverse.heroDetails.maskedEmail : null,
    emergency_contacts: isHero
      ? [
          {
            name: saeonUniverse.heroDetails.emergencyContactName,
            relation: "SPOUSE",
            phone: saeonUniverse.hero.mobilePhoneMasked,
            contact_notified: true,
          },
        ]
      : [],
    photo: null,
    group_service_start_date: employee.hire_date ?? null,
    countries: [],
  };
}

export function saeonRegisterFacts(id: string): S["EmployeeRegisterFacts"] {
  const { employee, missingCode } = findRosterOrSampleEmployee(id);
  const isHero = employee.id === SAEON_HERO_ID;
  const isExited = employee.status === "EXITED";
  return {
    employee_id: employee.id,
    updated_at: SAEON_AT,
    sex: missingCode === "GENDER" ? null : "MALE",
    address: missingCode === "ADDRESS" ? null : isHero ? saeonUniverse.heroDetails.maskedAddress : saeonUniverse.hero.address,
    careers: isHero
      ? [
          {
            employer_name: saeonUniverse.heroDetails.careerCompany,
            from: "2017-01-02",
            to: "2019-02-28",
            position: saeonUniverse.heroDetails.careerRole,
          },
        ]
      : [],
    exit_reason_code: isExited ? "RESIGNATION" : null,
    exit_reason_label: isExited ? saeonUniverse.hero.gradeLabel : null,
    register_note: null,
  };
}

export function saeonEmploymentFacts(id: string) {
  const { employee, basePay } = findRosterOrSampleEmployee(id);
  const empType = (employee.employment_type ?? "REGULAR") as "REGULAR" | "CONTRACT" | "PART_TIME" | "INTERN";
  return {
    employee_id: employee.id,
    hire_date: employee.hire_date ?? null,
    birth_date: "••••-••-••",
    work_email: null,
    id_type: (employee.status === "PRE_HIRE" ? "NOT_ISSUED" : "RRN") as "RRN" | "ARC" | "DOMESTIC_RESIDENCE" | "NOT_ISSUED",
    employment: {
      employment_type: empType,
      worker_classification: "EMPLOYEE" as const,
      base_pay_won: basePay,
      pay_unit: "MONTHLY" as const,
      probation_end_date: null,
      probation_confirmed_at: null,
      probation_state: "NONE" as const,
      probation_days_left: null,
    },
    updated_at: SAEON_AT,
  };
}

export function saeonPersonRecords(id: string): S["PersonRecordList"] {
  const { employee } = findRosterOrSampleEmployee(id);
  const isHero = employee.id === SAEON_HERO_ID;
  const sections: S["PersonRecordList"]["sections"] = (
    ["EDUCATION", "QUALIFICATION", "MILITARY", "TRAINING", "LANGUAGE", "AWARD", "FAMILY"] as const
  ).map(section => ({ section, enabled: true }));
  const items: S["PersonRecordEntry"][] = isHero
    ? saeonUniverse.heroDetails.qualifications.map(q => ({
        id: `00000000-0000-4000-8800-${padDigits(q.seq, 12)}`,
        employee_id: employee.id,
        section: "QUALIFICATION",
        version: 1,
        voided: false,
        source: "MANUAL",
        created_at: SAEON_AT,
        revised_at: SAEON_AT,
        fields: {
          name: q.name,
          kind: "NATIONAL_TECHNICAL",
          issuer: q.issuer,
          acquired_on: q.acquiredOn,
        },
      }))
    : [];
  return { sections, items };
}

export function saeonLifecycleEvents(id: string): {
  items: S["EmployeeLifecycleEvent"][];
  head_version: number;
  next_cursor: string | null;
} {
  const { employee } = findRosterOrSampleEmployee(id);
  const events = saeonUniverse.heroDetails.lifecycleEvents;
  const signoffs: S["EmployeeLifecycleSignoffs"] = {
    privacy_notice_ack: true,
    korean_labor_law_ack: true,
    payroll_cutoff_ack: true,
    retirement_settlement_ack: true,
  };
  const actorId = saeonAdminUser().id;
  const actorName = saeonUniverse.adminActor.name;
  const items: S["EmployeeLifecycleEvent"][] = events.map(ev => ({
    id: `00000000-0000-4000-8900-${padDigits(ev.seq, 12)}`,
    employee_id: employee.id,
    event_type: ev.eventType as S["EmployeeLifecycleEvent"]["event_type"],
    from_status: ev.eventType === "ONBOARD" ? null : "ACTIVE",
    to_status: "ACTIVE",
    to_company: ev.toCompany ?? employee.company,
    to_org_unit: ev.toOrgUnit ?? employee.org_unit ?? null,
    from_position: ev.fromPosition ?? null,
    to_position: ev.toPosition,
    state: "APPLIED",
    applied_at: `${ev.effectiveDate}T00:00:00+09:00`,
    effective_date: ev.effectiveDate,
    comment: ev.reason,
    signoffs,
    created_by: actorId,
    created_by_name: actorName,
    created_at: `${ev.effectiveDate}T00:00:00+09:00`,
  }));
  if (employee.id === SAEON_HERO_ID) {
    const sched = saeonUniverse.heroDetails.scheduledEvent;
    items.unshift({
      id: `00000000-0000-4000-8900-${padDigits(sched.seq, 12)}`,
      employee_id: employee.id,
      event_type: "TRANSFER",
      from_status: "ACTIVE",
      to_status: "ACTIVE",
      from_org_unit: sched.fromOrgUnit,
      to_org_unit: sched.toOrgUnit,
      state: "SCHEDULED",
      effective_date: sched.effectiveDate,
      comment: sched.reason,
      signoffs,
      created_by: actorId,
      created_by_name: actorName,
      created_at: SAEON_AT,
    });
  }
  return { items, head_version: items.length, next_cursor: null };
}

export function saeonEndOptions(id: string): S["EmployeeEndOptions"] {
  const { employee } = findRosterOrSampleEmployee(id);
  const exited = employee.status === "EXITED";
  return {
    employee_id: employee.id,
    phase: "OPERATING",
    cancel: { allowed: false, refusal: "operating_period" },
    cancel_route: "VOID",
    attestation_required: false,
    register_confirmation_required: false,
    exit: exited ? { allowed: false, refusal: "already_exited" } : { allowed: true },
    updated_at: SAEON_AT,
    can_cancel: false,
    can_report_exit: !exited,
  };
}

export function saeonRrnStatus(id: string) {
  const { employee, rrnMasked } = findRosterOrSampleEmployee(id);
  if (employee.status === "PRE_HIRE") {
    return { employee_id: employee.id, recorded: false, can_record: true, masked: null };
  }
  return { employee_id: employee.id, recorded: true, can_record: false, masked: rrnMasked };
}

export function saeonRrnReveal(id: string) {
  const { rrn } = findRosterOrSampleEmployee(id);
  return { rrn, display_seconds: 30 };
}

export function saeonFieldReveal(id: string, field: string) {
  const { employee } = findRosterOrSampleEmployee(id);
  if (field === "PHONE") {
    return {
      value: employee.id === SAEON_HERO_ID ? saeonUniverse.hero.mobilePhone : `010-0000-${employee.employee_number?.slice(-4) ?? "4821"}`,
      display_seconds: 30,
    };
  }
  if (field === "EMAIL") {
    return { value: "hajun.yoon@saeon.test", display_seconds: 30 };
  }
  return {
    value: {
      postal_code: "17794",
      road_addr_part1: saeonUniverse.heroDetails.fullAddress,
      as_printed: saeonUniverse.heroDetails.fullAddress,
    },
    display_seconds: 30,
  };
}

export function saeonCertificates(employeeId: string): S["CertificatePage"] {
  const isHero = employeeId === SAEON_HERO_ID;
  const { employee } = findRosterOrSampleEmployee(employeeId);
  if (!isHero) return { items: [], next_cursor: null };
  return {
    items: saeonUniverse.heroDetails.certificates.map(cert => ({
      id: `00000000-0000-4000-8950-${padDigits(cert.seq, 12)}`,
      employee_id: employee.id,
      certificate_no: cert.certificateNo,
      name: employee.name,
      kind: cert.kind as "EMPLOYMENT" | "CAREER" | "EXIT",
      purpose: cert.purpose,
      issued_at: cert.issuedAt,
      voided_at: null,
      replaces_id: null,
    })),
    next_cursor: null,
  };
}

export function saeonPersonMonthAttendance(employeeId: string, month: string): S["AttendancePersonMonth"] {
  const { employee } = findRosterOrSampleEmployee(employeeId);
  return {
    employee_id: employee.id,
    employee_number: employee.employee_number ?? null,
    name: employee.name,
    month,
    days: [],
    history: [],
    totals: {
      recognised: 144 * 60,
      approved: 12 * 60,
      unrecognised: 0,
      not_worked: 0,
      blocking: 0,
      decision: 0,
      outside_scheduled: 0,
    },
    provisional: false,
    month_state: { state: "OPEN", lock_id: null, relock_at: null },
  };
}

export function saeonPayslipDraft(employeeId: string): S["PayrollPayslipDraft"] {
  const { employee, basePay } = findRosterOrSampleEmployee(employeeId);
  const yearMonth = saeonUniverse.payrollRun.yearMonth;
  return {
    employee_id: employee.id,
    employee_name: employee.name,
    period: { start: `${yearMonth}-01`, end: `${yearMonth}-31` },
    pay_date: saeonUniverse.payrollRun.payDate,
    contract: {
      id: `00000000-0000-4000-8960-000000000001`,
      effective_from: employee.hire_date ?? "2019-03-14",
      wage_kind: "MONTHLY",
      amount_won: basePay,
      monthly_standard_hours: 209,
      source_note: employee.company,
    },
    attendance: {
      period_start: `${yearMonth}-01`,
      period_end: `${yearMonth}-31`,
      worked_days: 18,
      clock_in_events: 18,
      clock_out_events: 18,
    },
    issuable: true,
    blockers: [],
    statutory_citations: [],
    gross_won: basePay + 200_000,
  };
}

export function saeonReasonCodes(domain: string): S["TenantReasonCode"][] {
  const items: readonly { code: string; labelKo: string; labelEn?: string; requiresNote: boolean }[] =
    domain === "rrn_reveal"
      ? saeonUniverse.reasonCodes.rrn_reveal
      : domain === "import_exclude"
        ? saeonUniverse.reasonCodes.import_exclude
        : [];
  return items.map((item, idx) => ({
    domain,
    code: item.code,
    label_ko: item.labelKo,
    label_en: item.labelEn ?? item.code,
    requires_note: item.requiresNote,
    involuntary: false,
    notice_required: false,
    active: true,
    sort: idx + 1,
  }));
}

/** OpenAPI-typed `ApprovalDocumentDetail` for Saeon `OC-2026-0418` or secondary queue documents. */
export function saeonApprovalDocument(docId: string = SAEON_ORG_CHANGE_ID): S["ApprovalDocumentDetail"] {
  const { approval } = saeonUniverse;
  const team2 = saeonUniverse.entities[0]!.workplaces[1]!.departments[2]!.split(" › ").at(-1)!;
  const team3 = saeonUniverse.entities[0]!.workplaces[1]!.departments[3]!.split(" › ").at(-1)!;
  const roleKeys: S["OrgChangeApprovalRoleKey"][] = ["executive", "hr", "executive"];
  const queueEntry = approval.queue.find(entry => entry.id === docId || entry.documentNumber === docId);
  const isPrimary = !queueEntry || docId === SAEON_ORG_CHANGE_ID || docId === approval.documentNumber;
  const route: S["ApprovalDocument"]["route"] = approval.steps.map((step, index) => ({
    id: `00000000-0000-4000-8700-${padDigits(index + 1, 12)}`,
    role_key: roleKeys[index] ?? "hr",
    assignee: `${step.actor} · ${step.unit}`,
    state: step.status === "DONE" ? "done" : step.status === "CURRENT" ? "current" : "waiting",
  }));

  if (!isPrimary && queueEntry) {
    const entryRoute: S["ApprovalDocument"]["route"] = queueEntry.steps.map((step, index) => ({
      id: `00000000-0000-4000-8710-${padDigits(index + 1, 12)}`,
      role_key: (step.roleKey as S["OrgChangeApprovalRoleKey"]) ?? "hr",
      assignee: `${step.actor} · ${step.unit}`,
      state: step.status === "DONE" ? "done" : step.status === "CURRENT" ? "current" : "waiting",
    }));
    return {
      id: queueEntry.id,
      box: "pending",
      title: queueEntry.title,
      summary: queueEntry.summary,
      document_no: queueEntry.documentNumber,
      decision_refusal: null,
      source: { key: queueEntry.sourceKey, label: queueEntry.sourceLabel },
      status: { key: "IN_APPROVAL" },
      requester: { id: "00000000-0000-4000-8000-000000000002", name: queueEntry.requester },
      effective_date: queueEntry.effectiveDate,
      requested_at: `${queueEntry.requestedDate}T09:00:00+09:00`,
      facts: [{ key: "effective", label: t("approvals.field.effectiveDate"), value: fmtDate(queueEntry.effectiveDate) }],
      route: entryRoute,
      viewer: { kind: "org_change", id: SAEON_ORG_CHANGE_ID },
      body: [{ key: "summary", label: t("home.inbox.record.reason"), value: queueEntry.summary }],
      revision: 1,
      fingerprint: `sha256:saeon-${queueEntry.documentNumber.toLowerCase()}-r1`,
      consequence: "next_step",
      opinion_max: 1498,
      my_actions: {
        kind: "approve",
        reject: { consequence: "request_ends", reason_domain: "org_change_reject" },
      },
    };
  }

  return {
    id: docId,
    box: "pending",
    title: approval.title,
    summary: approval.reason,
    document_no: approval.documentNumber,
    decision_refusal: null,
    source: { key: "org_change", label: approval.category },
    status: { key: "IN_APPROVAL" },
    requester: {
      id: "00000000-0000-4000-8000-000000000002",
      name: approval.steps[0]?.actor ?? "",
    },
    effective_date: approval.effectiveDate,
    requested_at: `${approval.draftedDate}T09:00:00+09:00`,
    facts: [
      {
        key: "due",
        label: t("approvals.field.dueAt"),
        value: fmtDate(approval.dueDate),
      },
      {
        key: "transfer",
        label: t("home.worklist.impact.transfer"),
        value: t("home.worklist.personCount", { count: approval.transferredCount }),
      },
      {
        key: "cc",
        label: t("approvals.box.reference"),
        value: approval.ccActor,
      },
    ],
    route,
    viewer: { kind: "org_change", id: SAEON_ORG_CHANGE_ID },
    body: [
      {
        key: "headcount",
        label: team2,
        value: `${t("home.worklist.personCount", { count: approval.beforeHeadcount })} → ${t("home.worklist.personCount", { count: approval.afterHeadcount })}`,
      },
      {
        key: "dissolved",
        label: team3,
        value: `${t("home.worklist.personCount", { count: approval.transferredCount })} → ${t("orgPropose.diff.chip.dissolved")}`,
      },
      {
        key: "assignment",
        label: approval.ccActor,
        value: `${team3} → ${team2}`,
      },
      {
        key: "impact",
        label: t("home.worklist.impact.title"),
        value: approval.inFlightApprovalNote,
      },
    ],
    proposal: [
      {
        op: "REASSIGN_ORG_UNIT",
        fromOrgUnit: "00000000-0000-4000-8400-000000000003",
        toOrgUnit: "00000000-0000-4000-8400-000000000002",
        scope: { company: "00000000-0000-4000-8200-000000000001" },
      },
      {
        op: "DISSOLVE_ORG_UNIT",
        orgUnitId: "00000000-0000-4000-8400-000000000003",
        mergedInto: "00000000-0000-4000-8400-000000000002",
      },
    ],
    proposal_names: {
      "00000000-0000-4000-8400-000000000002": team2,
      "00000000-0000-4000-8400-000000000003": team3,
    },
    revision: 1,
    fingerprint: "sha256:saeon-oc-2026-0418-r1",
    consequence: "next_step",
    opinion_max: 1498,
    my_actions: {
      kind: "approve",
      reject: { consequence: "request_ends", reason_domain: "org_change_reject" },
    },
  };
}

/** OpenAPI-typed `ApprovalDocumentPage` for Saeon `/approvals` inbox queues. */
export function saeonApprovalsPage(
  box: S["ApprovalDocument"]["box"] = "pending",
  options: { q?: string; source?: string } = {},
): S["ApprovalDocumentPage"] {
  const { approval } = saeonUniverse;
  const primary = saeonApprovalDocument(approval.documentNumber);
  const allPending: S["ApprovalDocument"][] = [
    primary,
    ...approval.queue.map(entry => saeonApprovalDocument(entry.id)),
  ].map(({ body: _b, proposal: _p, proposal_names: _pn, revision: _r, fingerprint: _f, consequence: _c, opinion_max: _om, my_actions: _ma, ...summary }) => summary);

  const rawItems = box === "pending" ? allPending : [];
  const query = options.q?.trim().toLowerCase() ?? "";
  const items = rawItems.filter(item => {
    if (options.source && item.source.key !== options.source) return false;
    if (!query) return true;
    return [item.title, item.summary, item.document_no, item.requester.name]
      .filter(Boolean)
      .join(" ")
      .toLowerCase()
      .includes(query);
  });

  const sourceMap = new Map<string, { key: string; label: string; count: number }>();
  for (const item of rawItems) {
    const existing = sourceMap.get(item.source.key);
    if (existing) existing.count++;
    else sourceMap.set(item.source.key, { key: item.source.key, label: item.source.label, count: 1 });
  }

  return {
    items,
    focused: null,
    counts: {
      pending: allPending.length,
      upcoming: 2,
      requested: 3,
      reference: 2,
      completed: 8,
    },
    sources: [...sourceMap.values()],
    next_cursor: null,
  };
}

export const SAEON_NOTICE_ID = "00000000-0000-4000-8970-000000000001";
export const SAEON_EXIT_CASE_ID = "00000000-0000-4000-8980-000000000001";
export const SAEON_CERT_ID = "00000000-0000-4000-8950-000000000001";

export function saeonRegisterFactsBatch(body?: S["RegisterFactsQueryRequest"] | null): S["RegisterFactsQueryResponse"] {
  const roster = generateSaeonRoster();
  const limit = Math.min(500, Math.max(1, body?.limit ?? 500));
  const ids = body?.ids?.length
    ? [...body.ids].sort()
    : (body?.register_review_required ? roster.filter(r => Boolean(r.missingCode)) : roster).slice(0, limit).map(r => r.id).sort();
  const items: S["RegisterFactsQueryItem"][] = ids.map(empId => {
    const facts = saeonRegisterFacts(empId);
    const { birthDate } = findRosterOrSampleEmployee(empId);
    return {
      employee_id: empId,
      updated_at: facts.updated_at,
      sex: facts.sex ?? null,
      address: facts.address ?? null,
      careers: facts.careers ?? [],
      exit_reason_code: facts.exit_reason_code ?? null,
      exit_reason_label: facts.exit_reason_label ?? null,
      register_note: facts.register_note ?? null,
      birth_date: birthDate,
    };
  });
  return { items, next_cursor: null };
}

export function saeonNotices(): S["AppointmentNoticePage"] {
  const admin = saeonAdminUser();
  return {
    items: [
      {
        id: SAEON_NOTICE_ID,
        notice_no: "2026-0041",
        title: `${saeonUniverse.hero.gradeLabel} · 2026-11`,
        notice_date: "2026-11-15",
        issued_by: admin.id,
        issued_by_name: admin.display_name,
        issued_at: SAEON_AT,
        line_count: 1,
      },
      {
        id: "00000000-0000-4000-8970-000000000002",
        notice_no: "2026-0040",
        title: `${saeonUniverse.entities[0]!.name} · 2026-10`,
        notice_date: "2026-10-20",
        issued_by: admin.id,
        issued_by_name: admin.display_name,
        issued_at: "2026-10-20T09:00:00+09:00",
        line_count: 1,
      },
    ],
    next_cursor: null,
  };
}

export function saeonNoticeDetail(id: string): S["AppointmentNotice"] {
  const list = saeonNotices().items;
  const summary = list.find(n => n.id === id) ?? list[0]!;
  const { employee } = findRosterOrSampleEmployee(SAEON_HERO_ID);
  const events = saeonLifecycleEvents(SAEON_HERO_ID).items;
  return {
    ...summary,
    note: saeonUniverse.heroDetails.scheduledEvent.reason,
    lines: [
      {
        line_no: 1,
        employee_id: employee.id,
        employee_number: employee.employee_number ?? null,
        name: employee.name,
        event: events[0]!,
      },
    ],
  };
}

export function saeonNoticeCandidates(): S["AppointmentNoticeCandidatePage"] {
  const { employee } = findRosterOrSampleEmployee(SAEON_HERO_ID);
  const events = saeonLifecycleEvents(SAEON_HERO_ID).items;
  return {
    items: events[0]
      ? [
          {
            employee_id: employee.id,
            employee_number: employee.employee_number ?? null,
            name: employee.name,
            event: events[0],
          },
        ]
      : [],
    next_cursor: null,
  };
}

function buildSaeonExitCases(): S["EmployeeExitCase"][] {
  const admin = saeonAdminUser();
  const exited = saeonStatusSampleEmployees().exited;
  const onLeave = saeonStatusSampleEmployees().onLeave;
  const site0 = entities[0]!.workplaces[0]!.name;
  const site1 = entities[0]!.workplaces[1]?.name ?? site0;
  return [
    {
      id: SAEON_EXIT_CASE_ID,
      employee_id: exited.id,
      employee_name: exited.name,
      employee_number: exited.employee_number ?? undefined,
      company: exited.company,
      org_unit: exited.org_unit ?? undefined,
      worksite_name: site0,
      status: "REPORTED",
      effective_exit_date: "2026-11-30",
      site_manager_note: saeonUniverse.exitNotes.resignation,
      exit_reason_code: "RESIGNATION",
      involuntary: false,
      notice_required: false,
      dismissal_notice: null,
      protected_periods: [],
      reported_by: admin.id,
      reported_by_name: admin.display_name,
      reported_at: SAEON_AT,
      hr_confirmed_by_name: null,
      hq_confirmed_by_name: null,
      approval_submitted_by_name: null,
      closed_by_name: null,
      exit_lifecycle_event_id: null,
      exit_event_state: null,
      next_actions: [{ key: "confirm_exit" }, { key: "cancel_exit" }, { key: "reject_exit" }],
      settlement_deadlines: [],
    },
    {
      id: "00000000-0000-4000-8980-000000000002",
      employee_id: onLeave.id,
      employee_name: onLeave.name,
      employee_number: onLeave.employee_number ?? undefined,
      company: onLeave.company,
      org_unit: onLeave.org_unit ?? undefined,
      worksite_name: site1,
      status: "HR_CONFIRMED",
      effective_exit_date: "2026-11-28",
      site_manager_note: saeonUniverse.exitNotes.contractEnd,
      exit_reason_code: "CONTRACT_END",
      involuntary: false,
      notice_required: false,
      dismissal_notice: null,
      protected_periods: [],
      reported_by: admin.id,
      reported_by_name: admin.display_name,
      reported_at: "2026-11-01T09:00:00+09:00",
      hr_confirmed_by: admin.id,
      hr_confirmed_by_name: admin.display_name,
      hr_confirmed_at: "2026-11-02T10:00:00+09:00",
      hq_confirmed_by_name: null,
      approval_submitted_by_name: null,
      closed_by_name: null,
      exit_lifecycle_event_id: null,
      exit_event_state: "SCHEDULED",
      next_actions: [{ key: "confirm_exit_hq" }, { key: "reject_exit" }],
      settlement_deadlines: [],
    },
  ];
}

export function saeonExitCases(filter?: { status?: string; search?: string }): S["EmployeeExitCasePage"] {
  const all = buildSaeonExitCases();
  const search = (filter?.search ?? "").trim().toLowerCase();
  const status = filter?.status;
  const openSet = new Set(["REPORTED", "HR_CONFIRMED", "HQ_CONFIRMED", "SETTLEMENT_READY", "APPROVAL_DRAFTED"]);
  const closedSet = new Set(["SUBMITTED", "REJECTED", "CANCELLED"]);
  const items = all.filter(c => {
    if (status === "open" && !openSet.has(c.status)) return false;
    if (status === "closed" && !closedSet.has(c.status)) return false;
    if (status && status !== "open" && status !== "closed" && !status.split(",").includes(c.status)) return false;
    if (search) {
      const hay = `${c.employee_name} ${c.employee_number ?? ""} ${c.company}`.toLowerCase();
      if (!hay.includes(search)) return false;
    }
    return true;
  });
  return { items, total: items.length, limit: 100, offset: 0 };
}

export function saeonExitCaseCounts(search?: string): S["ExitCaseCountsResponse"] {
  const items = saeonExitCases({ search }).items;
  const count = (st: S["EmployeeExitCaseStatus"]) => items.filter(c => c.status === st).length;
  const reported = count("REPORTED");
  const hrConfirmed = count("HR_CONFIRMED");
  const hqConfirmed = count("HQ_CONFIRMED");
  const settlementReady = count("SETTLEMENT_READY");
  const approvalDrafted = count("APPROVAL_DRAFTED");
  const submitted = count("SUBMITTED");
  const rejected = count("REJECTED");
  const cancelled = count("CANCELLED");
  return {
    all: items.length,
    open: reported + hrConfirmed + hqConfirmed + settlementReady + approvalDrafted,
    closed: submitted + rejected + cancelled,
    reported,
    hr_confirmed: hrConfirmed,
    hq_confirmed: hqConfirmed,
    settlement_ready: settlementReady,
    approval_drafted: approvalDrafted,
    submitted,
    rejected,
    cancelled,
  };
}

export function saeonExitCaseDetail(id: string): S["EmployeeExitCase"] {
  const all = buildSaeonExitCases();
  return all.find(c => c.id === id) ?? all[0]!;
}

export function saeonCertificateDetail(id: string): S["Certificate"] {
  const admin = saeonAdminUser();
  const { employee } = findRosterOrSampleEmployee(SAEON_HERO_ID);
  const certs = saeonCertificates(SAEON_HERO_ID).items;
  const hit = certs.find(c => c.id === id) ?? certs[0]!;
  return {
    id: hit.id,
    employee_id: employee.id,
    certificate_no: hit.certificate_no,
    kind: hit.kind,
    items: ["period", "duty", "position"],
    purpose: hit.purpose,
    snapshot: {
      name: employee.name,
      issuer: employee.company,
      seal_text: employee.company,
      period: { from: employee.hire_date ?? "2019-03-14", to: "2026-11-15" },
      duty: employee.org_unit ?? entities[0]!.name,
      position: employee.position ?? saeonUniverse.hero.gradeLabel,
    },
    replaces_id: null,
    issued_by: admin.id,
    issued_at: hit.issued_at,
    voided_at: null,
    void_reason: null,
  };
}

export function saeonCertificateSettings(): S["CertificateSettingsView"] {
  return {
    settings: entities.map(e => ({
      legal_entity_id: e.id,
      prefix: "SAEON",
      width: 4,
      seal_text: e.name,
      version: 1,
      seal_png: null,
    })),
    seal_max_bytes: 524288,
    can_manage: true,
  };
}

const HERO_PAYSLIP_SPECS = [
  {
    id: "00000000-0000-4000-8950-000000002010",
    runId: "00000000-0000-4000-8940-000000002010",
    lineId: "00000000-0000-4000-8941-000000002010",
    month: "2026-10",
    periodStart: "2026-10-01",
    periodEnd: "2026-10-31",
    payDate: "2026-11-25",
    createdAt: "2026-11-25T00:00:00Z",
    workDays: 18,
    paidHolidayDays: 4,
    overtimeHours: 12,
    leaveUsed: 0,
    leaveRemaining: 9.5,
  },
  {
    id: "00000000-0000-4000-8950-000000002009",
    runId: "00000000-0000-4000-8940-000000002009",
    lineId: "00000000-0000-4000-8941-000000002009",
    month: "2026-09",
    periodStart: "2026-09-01",
    periodEnd: "2026-09-30",
    payDate: "2026-10-23",
    createdAt: "2026-10-23T00:00:00Z",
    workDays: 20,
    paidHolidayDays: 2,
    overtimeHours: 6,
    leaveUsed: 0.5,
    leaveRemaining: 9.5,
  },
  {
    id: "00000000-0000-4000-8950-000000002008",
    runId: "00000000-0000-4000-8940-000000002008",
    lineId: "00000000-0000-4000-8941-000000002008",
    month: "2026-08",
    periodStart: "2026-08-01",
    periodEnd: "2026-08-31",
    payDate: "2026-09-25",
    createdAt: "2026-09-25T00:00:00Z",
    workDays: 21,
    paidHolidayDays: 1,
    overtimeHours: 0,
    leaveUsed: 1,
    leaveRemaining: 10,
  },
] as const;

function buildHeroPayslipEntry(spec: (typeof HERO_PAYSLIP_SPECS)[number]) {
  const hero = saeonHeroUser();
  const row = saeonPayrollRow(saeonUniverse.hero.employeeNumber, saeonUniverse.hero.gradeCode, spec.overtimeHours, true);
  const summary: S["InboxDocSummary"] = {
    id: spec.id,
    recipient_user_id: hero.id,
    kind: "payslip",
    title: `${t("payslip.title")} ${spec.periodStart} ~ ${spec.periodEnd} · ${hero.employee_name}`,
    source_kind: "payroll_run",
    source_id: spec.runId,
    locked: false,
    confirmed_by: null,
    confirmed_at: null,
    created_at: spec.createdAt,
    payslip_meta: {
      attribution_month: spec.month,
      period_start: spec.periodStart,
      period_end: spec.periodEnd,
      pay_date: spec.payDate,
      gross_won: row.grossPay,
      total_deductions_won: row.totalDeductions,
      net_won: row.netPay,
      work_days: spec.workDays,
      paid_holiday_days: spec.paidHolidayDays,
      overtime_minutes: spec.overtimeHours * 60,
    },
  };
  const detail: S["InboxDocDetail"] = {
    ...summary,
    payload: {
      run_id: spec.runId,
      line_id: spec.lineId,
      attribution_month: spec.month,
      period_start: spec.periodStart,
      period_end: spec.periodEnd,
      pay_date: spec.payDate,
      employee_number: saeonUniverse.hero.employeeNumber,
      employee_display_name: saeonUniverse.hero.name,
      employee_company: saeonUniverse.hero.entityName,
      org_unit: saeonUniverse.hero.shortPlace,
      position: `${saeonUniverse.hero.gradeLabel} · ${saeonUniverse.hero.roleLabel}`,
      work_days: spec.workDays,
      paid_holiday_days: spec.paidHolidayDays,
      regular_hours: spec.workDays * 8,
      overtime_hours: spec.overtimeHours,
      night_hours: 0,
      holiday_hours: 0,
      leave_used: spec.leaveUsed,
      leave_remaining: spec.leaveRemaining,
      bank_account_registered: row.bankAccountRegistered,
      base_pay_won: row.basePay,
      overtime_pay_won: row.overtimePay,
      meal_allowance_won: row.mealAllowance,
      taxable_won: row.taxablePay,
      gross_won: row.grossPay,
      deductions: [
        { code: "NATIONAL_PENSION", label_ko: t("payslip.deduction.NATIONAL_PENSION"), amount_won: row.nationalPension, source_url: "https://www.nps.go.kr/" },
        { code: "HEALTH_INSURANCE", label_ko: t("payslip.deduction.HEALTH_INSURANCE"), amount_won: row.healthInsurance, source_url: "https://www.nhis.or.kr/" },
        { code: "LONG_TERM_CARE", label_ko: t("payslip.deduction.LONG_TERM_CARE"), amount_won: row.longTermCare, source_url: "https://www.nhis.or.kr/" },
        { code: "EMPLOYMENT_INSURANCE", label_ko: t("payslip.deduction.EMPLOYMENT_INSURANCE"), amount_won: row.employmentInsurance, source_url: "https://www.ei.go.kr/" },
        { code: "INCOME_TAX", label_ko: t("payslip.deduction.INCOME_TAX"), amount_won: row.incomeTax, source_url: "https://www.nts.go.kr/" },
        { code: "LOCAL_INCOME_TAX", label_ko: t("payslip.deduction.LOCAL_INCOME_TAX"), amount_won: row.localIncomeTax, source_url: "https://www.wetax.go.kr/" },
      ],
      total_deductions_won: row.totalDeductions,
      net_won: row.netPay,
      tax_table_version: "2026",
      calculation_version: 1,
    },
  };
  return { summary, detail };
}

/** OpenAPI-typed `InboxDocPage` of issued Saeon hero payslips (`2026-10`, `2026-09`, `2026-08`). */
export function saeonHeroPayslipDocs(): S["InboxDocPage"] {
  return {
    items: HERO_PAYSLIP_SPECS.map(spec => buildHeroPayslipEntry(spec).summary),
    next_cursor: null,
  };
}

/** OpenAPI-typed `InboxDocDetail` for a Saeon hero issued payslip (`2026-10` by default). */
export function saeonHeroPayslipDetail(docId?: string): S["InboxDocDetail"] | null {
  const spec = docId ? HERO_PAYSLIP_SPECS.find(item => item.id === docId) : HERO_PAYSLIP_SPECS[0];
  return spec ? buildHeroPayslipEntry(spec).detail : null;
}

const SAEON_IMPORT_RUN_ID = "00000000-0000-4000-8990-000000000001";

/** OpenAPI-typed `EmployeeImportRunPage` for Saeon `/people/import` & `/people/data-health`. */
export function saeonImportRuns(): S["EmployeeImportRunPage"] {
  const admin = saeonAdminUser();
  return {
    items: [
      {
        id: SAEON_IMPORT_RUN_ID,
        source_filename: "saeon-2026-q4-roster.xlsx",
        status: "APPLIED",
        apply_job_state: "done",
        created_at: SAEON_AT,
        applied_at: SAEON_AT,
        applied_by: { id: admin.id, name: admin.display_name },
        apply_summary: { input_rows: 18, inserted: 3, updated: 15, skipped: 0, companies: [] },
        rolled_back_at: null,
        rolled_back_by: null,
        rollback_reason_code: null,
        rollback_note: null,
        rollback: { job: null, refusal_code: null, mode: "GOVERNED", window_until: null, window_days: 14, pending_request: null },
        allowed: [],
      },
    ],
    next_cursor: null,
  };
}

/** OpenAPI-typed unplaced queue for Saeon `/people/unplaced` (includes canonical 10433 + dept-unplaced rows). */
export function saeonUnplacedQueue(): S["EmployeeImportUnplacedPage"] {
  const roster = generateSaeonRoster();
  const yoonHarin = roster.find(r => r.employeeNumber === "10433") ?? roster[0]!;
  const leeGaram = roster.find(r => r.employeeNumber === "20241") ?? roster[1]!;
  const leeNaYeon = roster.find(r => r.employeeNumber === "10506") ?? roster[2]!;
  const entity0 = saeonUniverse.entities[0]!;
  const entity1 = saeonUniverse.entities[1]!;
  const unitName0 = entity0.workplaces[1]?.departments[0] ?? entity0.workplaces[0]!.departments[0]!;
  const unitName1 = entity1.workplaces[0]!.departments[0]!;

  const toItem = (row: SaeonRosterRow, reason: "unit_unknown" | "workplace_unknown", sourceUnit: string): S["EmployeeImportUnplacedPage"]["items"][number] => {
    const emp = rowToEmployee(row);
    return {
      employee_id: emp.id,
      name: emp.name,
      employee_number: emp.employee_number ?? null,
      company: emp.company,
      legal_entity_id: emp.legal_entity_id,
      workplace_id: reason === "workplace_unknown" ? null : emp.workplace_id,
      org_unit_id: null,
      position: emp.position ?? null,
      employment_type: emp.employment_type ?? null,
      hire_date: emp.hire_date ?? null,
      worksite_name: null,
      source_workplace: null,
      source_org_unit: sourceUnit,
      reason,
    };
  };

  return {
    count: 3,
    next_cursor: null,
    items: [
      toItem(yoonHarin, "workplace_unknown", unitName0),
      toItem(leeNaYeon, "unit_unknown", unitName0),
      toItem(leeGaram, "unit_unknown", unitName1),
    ],
  };
}

export function saeonUnmappedCompanies(): S["UnmappedCompanyList"] {
  const entity0 = saeonUniverse.entities[0]!;
  return {
    items: [{ company_text: `${entity0.name} (2025)`, employees: 2 }],
  };
}

/** OpenAPI-typed `EmployeeImportPreviewResponse` for Saeon `/people/import`. */
export function saeonImportPreview(): S["EmployeeImportPreviewResponse"] {
  const entity0 = saeonUniverse.entities[0]!;
  const preHire = saeonUniverse.statusSamples.preHire;
  const hero = saeonUniverse.hero;
  const unitLabel = entity0.workplaces[0]!.departments[0]!;
  const sheetName = entity0.name;
  const targets = ["employee_number", "name", "rrn", "id_type", "birth_date", "sex", "hire_date", "employment_status", "employment_type", "org_unit", "company_brn", "position", "job", "phone"];

  return {
    run_id: SAEON_IMPORT_RUN_ID,
    entity_type: "employee_hr",
    source_filename: "saeon-2026-hire-batch.xlsx",
    source_sha256: "b".repeat(64),
    input_rows: 5,
    candidate_rows: 5,
    preserved_rows: 1,
    sealed_identities: 3,
    available_targets: targets,
    mapping_profile: {},
    sheets_needing_mapping: 0,
    columns: [
      { source_header: t("import.target.employee_number"), normalized_header: "employee_number", target: "employee_number", classification: "canonical", preview_allowed: true },
      { source_header: t("import.target.name"), normalized_header: "name", target: "name", classification: "canonical", preview_allowed: true },
      { source_header: t("import.target.rrn"), normalized_header: "rrn", target: "rrn", classification: "restricted", preview_allowed: false },
      { source_header: t("import.target.hire_date"), normalized_header: "hire_date", target: "hire_date", classification: "canonical", preview_allowed: true },
      { source_header: t("import.target.org_unit"), normalized_header: "org_unit", target: "org_unit", classification: "location", preview_allowed: true },
      { source_header: t("import.target.employment_status"), normalized_header: "employment_status", target: "employment_status", classification: "canonical", preview_allowed: true },
      { source_header: "BaseSalary", normalized_header: "basesalary", target: null, classification: "restricted", preview_allowed: false },
      { source_header: t("import.target.id_type"), normalized_header: "id_type", target: "id_type", classification: "canonical", preview_allowed: true },
    ],
    sample_rows: [
      {
        source_sheet: sheetName,
        source_row: 2,
        row_status: "CANDIDATE",
        values: {
          [t("import.target.employee_number")]: preHire.employeeNumber,
          [t("import.target.name")]: preHire.name,
          [t("import.target.hire_date")]: preHire.hireDate,
          [t("import.target.org_unit")]: unitLabel,
          [t("import.target.employment_status")]: saeonUniverse.employmentTypes.REGULAR,
          [t("import.target.id_type")]: "NOT_ISSUED",
        },
      },
      {
        source_sheet: sheetName,
        source_row: 3,
        row_status: "CANDIDATE",
        values: {
          [t("import.target.employee_number")]: hero.employeeNumber,
          [t("import.target.name")]: hero.name,
          [t("import.target.hire_date")]: hero.hireDate,
          [t("import.target.org_unit")]: hero.shortPlace,
          [t("import.target.employment_status")]: saeonUniverse.employmentTypes.REGULAR,
          [t("import.target.id_type")]: "RRN",
        },
      },
    ],
    sheets: [
      {
        name: sheetName,
        status: "mapped",
        needs_confirmation: false,
        rows: 5,
        header_row: 1,
        header_candidates: [
          {
            row: 1,
            cells: [
              { column: "A", label: t("import.target.employee_number") },
              { column: "B", label: t("import.target.name") },
              { column: "C", label: t("import.target.rrn") },
              { column: "D", label: t("import.target.hire_date") },
              { column: "E", label: t("import.target.org_unit") },
              { column: "F", label: t("import.target.employment_status") },
              { column: "G", label: "BaseSalary" },
              { column: "H", label: t("import.target.id_type") },
            ],
          },
        ],
        columns: [
          { column: "A", label: t("import.target.employee_number"), target: "employee_number", source: "catalog" },
          { column: "B", label: t("import.target.name"), target: "name", source: "catalog" },
          { column: "C", label: t("import.target.rrn"), target: "rrn", source: "catalog" },
          { column: "D", label: t("import.target.hire_date"), target: "hire_date", source: "catalog" },
          { column: "E", label: t("import.target.org_unit"), target: "org_unit", source: "catalog" },
          { column: "F", label: t("import.target.employment_status"), target: "employment_status", source: "catalog" },
          { column: "G", label: "BaseSalary", target: null, source: "catalog" },
          { column: "H", label: t("import.target.id_type"), target: "id_type", source: "catalog" },
        ],
      },
    ],
  };
}

export type MockImportDryRunState = {
  repairedCells?: Record<string, Record<string, string>>;
  recordedIdentifiers?: Record<string, { id_type: "RRN" | "ARC" | "DOMESTIC_RESIDENCE"; sex_derived?: "MALE" | "FEMALE" }>;
};

/** OpenAPI-typed `EmployeeImportDryRunSummary` covering valid, warn, and hard-blocker triage states. */
export function saeonImportDryRun(state: MockImportDryRunState = {}): S["EmployeeImportDryRunSummary"] {
  const entity0 = saeonUniverse.entities[0]!;
  const site0 = entity0.workplaces[0]!;
  const sheetName = entity0.name;
  const preHire = saeonUniverse.statusSamples.preHire;
  const hero = saeonUniverse.hero;
  const roster = generateSaeonRoster();
  const harin = roster.find(r => r.employeeNumber === "10433") ?? roster[0]!;
  const gunwoo = roster.find(r => r.employeeNumber === "50123") ?? roster[1]!;
  const domestic = roster[2] ?? roster[0]!;
  const unknownUnit = `${site0.departments[0]}-2`;

  const row2Key = `${sheetName}:2`;
  const row5Key = `${sheetName}:5`;
  const row2Recorded = state.recordedIdentifiers?.[row2Key];
  const row5RepairedHire = state.repairedCells?.[row5Key]?.hire_date;
  const row5Fixed = Boolean(row5RepairedHire && /^\d{4}-\d{2}-\d{2}$/.test(row5RepairedHire) && Number(row5RepairedHire.slice(0, 4)) >= 1900);

  const items: S["EmployeeImportReviewItem"][] = [];
  if (!row5Fixed) {
    items.push({
      id: "rev-two-digit-year",
      blocking: true,
      reason: "two_digit_year",
      sheet: sheetName,
      row: 5,
      field: "hire_date",
      source_column: t("import.target.hire_date"),
      value: "26-11-01",
      expected_format: "YYYY-MM-DD",
      rows: 1,
      resolution: { decision: "cells", key: row5Key, choices: [] },
    });
  }
  items.push({
    id: "rev-unit-map",
    blocking: false,
    reason: "unit_unmapped",
    sheet: sheetName,
    row: 4,
    field: "org_unit",
    source_column: t("import.target.org_unit"),
    value: unknownUnit,
    rows: 1,
    resolution: { decision: "unit_map", key: unknownUnit, choices: [] },
  });

  const rows: S["EmployeeImportPlannedRow"][] = [
    {
      source_key: row2Key,
      sheet: sheetName,
      row: 2,
      name: preHire.name,
      employee_number: preHire.employeeNumber,
      outcome: "insert",
      new_person: {
        employee_number: preHire.employeeNumber,
        employee_number_source: "file",
        status: "PRE_HIRE",
        id_type: row2Recorded?.id_type ?? "NOT_ISSUED",
        sex: row2Recorded?.sex_derived ?? "MALE",
        hire_date: preHire.hireDate,
        migrated_former: false,
        workplace_id: `00000000-0000-4000-8200-${padDigits(101, 12)}`,
        org_unit_id: null,
        employment_type: "REGULAR",
      },
    },
    {
      source_key: `${sheetName}:3`,
      sheet: sheetName,
      row: 3,
      name: hero.name,
      employee_number: hero.employeeNumber,
      outcome: "update",
      matched_by: "employee_number",
      diff: [{ field: "job", from: hero.roleLabel, to: saeonUniverse.settings.jobTitles.precisionLabel }],
    },
    {
      source_key: `${sheetName}:4`,
      sheet: sheetName,
      row: 4,
      name: harin.name,
      outcome: "insert",
      unit_name: unknownUnit,
      new_person: {
        employee_number: null,
        status: "ACTIVE",
        id_type: "RRN",
        sex: "FEMALE",
        hire_date: harin.hireDate,
        migrated_former: false,
        workplace_id: null,
        org_unit_id: null,
        employment_type: null,
      },
    },
    row5Fixed
      ? {
          source_key: row5Key,
          sheet: sheetName,
          row: 5,
          name: gunwoo.name,
          employee_number: gunwoo.employeeNumber,
          outcome: "update",
          matched_by: "employee_number",
          diff: [],
        }
      : {
          source_key: row5Key,
          sheet: sheetName,
          row: 5,
          name: gunwoo.name,
          employee_number: gunwoo.employeeNumber,
          outcome: "refused",
          refusal_code: "two_digit_year",
          refusal_field: "hire_date",
        },
    {
      source_key: `${sheetName}:6`,
      sheet: sheetName,
      row: 6,
      name: domestic.name,
      employee_number: domestic.employeeNumber,
      outcome: "insert",
      new_person: {
        employee_number: domestic.employeeNumber,
        employee_number_source: "file",
        status: "ACTIVE",
        id_type: "DOMESTIC_RESIDENCE",
        sex: "FEMALE",
        hire_date: domestic.hireDate,
        migrated_former: false,
        workplace_id: `00000000-0000-4000-8200-${padDigits(101, 12)}`,
        org_unit_id: null,
        employment_type: "REGULAR",
      },
    },
  ];

  const blocking = items.filter((i) => i.blocking).length;
  const repairedCells = state.repairedCells && Object.keys(state.repairedCells).length > 0 ? state.repairedCells : undefined;
  return {
    run_id: SAEON_IMPORT_RUN_ID,
    input_rows: 5,
    candidate_rows: 5,
    preserved_rows: 1,
    insert_candidates: rows.filter((r) => r.outcome === "insert").length,
    update_candidates: rows.filter((r) => r.outcome === "update").length,
    unchanged_rows: 0,
    excluded_rows: 0,
    unsettled_rows: blocking,
    companies: [{ company: entity0.name, input_rows: 5, inserted: 3, updated: row5Fixed ? 2 : 1, skipped: row5Fixed ? 0 : 1 }],
    org_unit_bound_rows: 3,
    org_unit_unbound_rows: 1,
    unresolved_org_units: [unknownUnit],
    dry_run_digest: "c".repeat(64),
    decisions: {
      unit_map: {},
      workplace_map: {},
      status_map: {},
      leave_type_map: {},
      employment_type_map: {},
      identity: {},
      employee_numbers: {},
      ...(repairedCells ? { cells: repairedCells } : {}),
    },
    remembered: [],
    auto_mapped: [],
    employment_type_empty_rows: 1,
    unplaced: { rows: 1, by_reason: { unit_unknown: 1, unit_ambiguous: 0, unit_left_unplaced: 0, workplace_unknown: 0, no_place: 0 } },
    phone_unstored_rows: 1,
    review: {
      count: items.length,
      blocking,
      groups: [],
      items,
    },
    rows,
  };
}

type SaeonHealthOptions = { category?: string | null; limit?: number; canManage?: boolean; steps?: string | null; employeeId?: string | null };

/**
 * The work of `/people/data-health`. A record manager sees an insurer's report, two paydays, an attendance cutoff and the
 * register; anyone else gets no visa, wage or date, as the server withholds them, and may record nothing.
 */
function saeonDataHealthWork(preHire: S["Employee"], { canManage, steps, employeeId }: SaeonHealthOptions): NonNullable<S["PeopleDataHealthResponse"]["work"]> {
  type Work = NonNullable<S["PeopleDataHealthResponse"]["work"]>;
  type Row = Work["rows"][number];
  const roster = generateSaeonRoster();
  const people = (from: number, count: number): Row["first"][] => roster.slice(from, from + count).map((e) => ({ employee_id: e.id, employee_number: e.employeeNumber, name: e.name }));
  const early: Row["first"] = { employee_id: preHire.id, employee_number: preHire.employee_number ?? undefined, name: preHire.name };
  const row = (step: string, field: string, who: Row["first"][], due: Partial<Row> = {}) => ({ step, field, who, due });
  const pay = { pay_group: saeonPayGroups().items[0]!.name };
  const dated = [
    // Health insurance is reported within 14 days of the hire, before the pension's 15th of the next month.
    row("ENROLMENT", "residence_missing", people(10, 1), { due_on: "2026-11-17", due_in_days: 7, window: "WEEK", insurer: "NHIS" }),
    row("PAYDAY", "bank_account_missing", people(20, 2), { due_on: "2026-11-25", due_in_days: 15, window: "LATER", pay_month: "2026-10", ...pay }),
    row("ATTENDANCE_CUTOFF", "contract_wage_missing", people(30, 1), { due_on: "2026-12-08", due_in_days: 28, window: "LATER", pay_month: "2026-11", ...pay }),
    row("ENROLMENT", "unplaced", [early], { due_on: "2026-12-15", due_in_days: 35, window: "LATER", insurer: "NHIS" }),
    row("PAYDAY", "bank_account_missing", people(40, 7), { due_on: "2026-12-24", due_in_days: 44, window: "LATER", pay_month: "2026-11", ...pay }),
  ];
  const register = [["address", 100, 353], ["career", 453, 168], ["job", 572, 74], ["contractEnd", 100, 19], ["birth", 100, 12], ["sex", 100, 12]] as const;
  const all = [
    ...(canManage ? dated : [row("RECORD", "bank_account_missing", [...people(20, 2), ...people(40, 7)]), row("RECORD", "unplaced", [early])]),
    ...register.map(([field, from, count]) => row("REGISTER", field, people(from, count))),
    row("RECORD", "rrn_missing", people(100, 12)),
  ].map((r) => ({ ...r, who: employeeId ? r.who.filter((x) => x.employee_id === employeeId) : r.who })).filter((r) => r.who.length > 0);
  // The server's order: dated work by its day, then the rest by step, the detail most people miss first.
  const undated = "9999";
  const day = (r: (typeof all)[number]) => r.due.due_on ?? undated;
  const order = (r: (typeof all)[number]) => STEPS.findIndex((step) => step === r.step);
  all.sort((a, b) => day(a).localeCompare(day(b)) || order(a) - order(b)
    || (day(a) === undated ? b.who.length - a.who.length : 0) || (a.field < b.field ? -1 : 1));
  const chosen = all.filter((r) => !steps || steps.split(",").includes(r.step));
  const count = (rows: typeof all) => new Set(rows.flatMap((r) => r.who.map((x) => x.employee_id))).size;
  const tally = (...windows: string[]) => {
    const rows = chosen.filter((r) => windows.includes(r.due.window ?? "UNDATED"));
    return { rows: rows.length, people: count(rows) };
  };
  const entity = saeonUniverse.entities[0]!;
  return {
    overdue: tally("OVERDUE"),
    week: tally("WEEK"),
    dated: tally("OVERDUE", "WEEK", "LATER"),
    undated: tally("UNDATED"),
    rows: chosen.map(({ step, field, who, due }): Row => {
      const ids = who.slice(0, 50).map((x) => x.employee_id);
      return { step, field, window: "UNDATED", statutory: step === "ENROLMENT" || step === "REGISTER", people_count: who.length, first: who[0]!, employee_ids: ids, recordable_ids: canManage ? ids : [], ...due };
    }),
    steps: STEPS.map((step) => ({ step, people: count(all.filter((r) => r.step === step)) })).filter(({ people }) => people > 0),
    places: [{ legal_entity_id: entity.id, workplace_id: entity.workplaces[0]!.id, people: count(chosen) }],
    complete: ["hire", "employment_type_missing", "department_missing", "identity_review", "failed_action"],
  };
}

/** OpenAPI-typed `PeopleDataHealthResponse` for Saeon `/people/data-health`: names as the roster lists them, no other personal value. */
export function saeonPeopleDataHealth(options: SaeonHealthOptions = {}): S["PeopleDataHealthResponse"] {
  const { category = null, limit = 20, canManage = true, steps, employeeId } = options;
  const roster = generateSaeonRoster();
  const samples = saeonStatusSampleEmployees();
  const cappedLimit = Math.min(50, Math.max(1, limit));

  const allDrilldown: S["PeopleDataHealthResponse"]["drilldown_items"] = [
    {
      employee_id: samples.preHire.id,
      employee_number: samples.preHire.employee_number ?? undefined,
      employment_status: "PRE_HIRE",
      missing_categories: ["address", "career"],
    },
    {
      employee_id: roster[0]!.id,
      employee_number: roster[0]!.employeeNumber,
      employment_status: "ACTIVE",
      missing_categories: ["address", "rrn_missing"],
    },
    {
      employee_id: roster[1]!.id,
      employee_number: roster[1]!.employeeNumber,
      employment_status: "ACTIVE",
      missing_categories: ["bank_account_missing", "department_missing"],
    },
    {
      employee_id: roster[2]!.id,
      employee_number: roster[2]!.employeeNumber,
      employment_status: "ACTIVE",
      missing_categories: ["unplaced", "job", "birth"],
    },
    {
      employee_id: roster[3]!.id,
      employee_number: roster[3]!.employeeNumber,
      employment_status: "ACTIVE",
      missing_categories: ["identity_review", "sex"],
    },
    {
      employee_id: roster[4]!.id,
      employee_number: roster[4]!.employeeNumber,
      employment_status: "ACTIVE",
      missing_categories: ["failed_action", "hire", "contractEnd"],
    },
  ];

  const filtered = category
    ? allDrilldown.filter((item) =>
        category === "register_incomplete"
          ? item.missing_categories.some((c) => ["birth", "job", "hire", "contractEnd", "sex", "address", "career"].includes(c))
          : item.missing_categories.includes(category),
      )
    : allDrilldown;

  return {
    cohort: {
      total: roster.length + 2,
      active: roster.length,
      on_leave: 1,
      pre_hire: 1,
    },
    statutory_register: {
      complete_count: roster.length - 4,
      incomplete_count: 6,
      missing_by_category: {
        birth: 1,
        job: 1,
        hire: 1,
        contract_end: 1,
        sex: 1,
        address: 2,
        career: 1,
      },
    },
    placement_summary: {
      placed: roster.length,
      unplaced: 1,
      department_missing: 1,
    },
    bank_account: {
      registered: roster.length + 1,
      missing: 1,
    },
    identity_review: {
      needs_review: 1,
    },
    failed_actions: {
      count: 1,
    },
    drilldown_items: filtered.slice(0, cappedLimit),
    work: saeonDataHealthWork(samples.preHire, { canManage, steps, employeeId }),
    ...(canManage
      ? {
          id_summary: {
            rrn_recorded: roster.length,
            not_issued: 1,
            missing: 1,
            by_type: {
              rrn: roster.length - 4,
              arc: 2,
              domestic_residence: 2,
              not_issued: 1,
              unset: 1,
            },
          },
          latest_import: {
            run_id: SAEON_IMPORT_RUN_ID,
            status: "APPLIED",
            candidate_rows: 18,
            created_at: SAEON_AT,
            applied_at: SAEON_AT,
          },
        }
      : {}),
  };
}
