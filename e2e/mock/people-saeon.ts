// SPDX-License-Identifier: LicenseRef-Proprietary
import { createHash } from "node:crypto";
import type { Page } from "@playwright/test";
import type { components } from "@console/api";
import { EXPERIENCE_KEY } from "../../apps/web/src/lib/prefs";
import { screens } from "../states/registry";
import { mockBankList } from "./bank";
import { contractWindowSettings } from "./directory";
import { authz, failure, queuedJob, screenAccess } from "./fixtures";
import { mockRoute } from "./route";
import { maskRrn, rrnChecksumValid } from "./saeon-ids";
import {
  SAEON_HERO_ID,
  saeonAdminToken,
  saeonAdminUser,
  saeonCertificateDetail,
  saeonCertificateSettings,
  saeonCertificates,
  saeonEmployeeDetail,
  saeonEmployeeFacets,
  saeonEmploymentFacts,
  saeonEndOptions,
  saeonExitCaseCounts,
  saeonExitCaseDetail,
  saeonExitCases,
  saeonFieldReveal,
  saeonFilterEmployees,
  saeonImportDryRun,
  saeonImportPreview,
  saeonImportRuns,
  saeonLegalEntities,
  saeonLifecycleEvents,
  saeonNoticeCandidates,
  saeonNoticeDetail,
  saeonNotices,
  saeonOrgStructure,
  saeonOrgUnits,
  saeonPayslipDraft,
  saeonPeopleDataHealth,
  saeonPersonMonthAttendance,
  saeonPersonRecords,
  saeonPersonalFacts,
  saeonReasonCodes,
  saeonRegisterFacts,
  saeonRegisterFactsBatch,
  saeonRrnReveal,
  saeonRrnStatus,
  saeonUnmappedCompanies,
  saeonUnplacedQueue,
  type MockImportDryRunState,
} from "./saeon";
import { mockScreen } from "./screen";

type S = components["schemas"];

interface SetupSaeonPeopleOptions {
  theme?: "light" | "dark";
  locale?: "ko" | "en";
  experience?: "console";
  canManage?: boolean;
  modulesState?: "ready" | "not-ready" | "refused";
  passkeyStepUpMode?: "ok" | "step_up_required" | "refused";
  unplacedPopulated?: boolean;
  /** An unconfirmed salary account another HR holder entered, for this viewer to confirm as the second person. */
  bankEnteredByOther?: boolean;
}

function employeeIdFromPath(urlString: string, suffixSegments = 0): string {
  const parts = new URL(urlString).pathname.split("/").filter(Boolean);
  return parts[parts.length - 1 - suffixSegments]!;
}

export async function setupConsoleSaeonPeople(page: Page, options: SetupSaeonPeopleOptions = {}) {
  const {
    theme = "light",
    locale = "ko",
    experience = "console",
    canManage = true,
    modulesState = "ready",
    passkeyStepUpMode = "ok",
    unplacedPopulated = false,
    bankEnteredByOther = false,
  } = options;

  await page.addInitScript(
    ({ expKey, expValue, themeValue, localeValue }) => {
      localStorage.setItem(expKey, expValue);
      localStorage.setItem("console.theme", themeValue);
      localStorage.setItem("console.locale", localeValue);
      if (navigator.credentials) {
        Object.defineProperty(navigator.credentials, "get", {
          configurable: true,
          value: async () => {
            if (sessionStorage.getItem("cancel-passkey")) {
              throw new DOMException("Cancelled", "NotAllowedError");
            }
            return { toJSON: () => ({ id: "mock-passkey-credential" }) };
          },
        });
      }
    },
    { expKey: EXPERIENCE_KEY, expValue: experience, themeValue: theme, localeValue: locale },
  );

  const fixture = await mockScreen(page, screens[1], "populated", modulesState);

  const accessPaths = canManage
    ? [
        "/people",
        "/people/$id",
        "/people/new",
        "/people/run",
        "/people/bulk",
        "/people/renew",
        "/people/grid",
        "/people/notices",
        "/people/notices/new",
        "/people/notices/$noticeId",
        "/people/exits",
        "/people/exits/$id",
        "/people/import",
        "/people/unplaced",
        "/people/data-health",
        "/people/certificates",
        "/people/certificates/$certificateId",
        "/org",
        "/attendance",
        "/payroll",
      ]
    : ["/people", "/people/$id", "/people/data-health"];
  // The salary account row is asked for only by a Bank holder, and its number opens only with Bank export: a manager
  // holds all three across the tenant.
  const bank = (level: "view" | "edit" | "export"): S["AccessEffectiveEntry"] => ({ ...screenAccess("/people").entries[0]!, domain: "bank", level, scope: { kind: "TENANT", include_descendants: true } });
  const accessEntries: S["AccessEffectiveEntry"][] = [...accessPaths.flatMap(path => screenAccess(path).entries), ...(canManage ? [bank("view"), bank("edit"), bank("export")] : [])];
  const dedupedEntries = accessEntries.filter(
    (entry, idx) =>
      accessEntries.findIndex(
        other => other.domain === entry.domain && other.level === entry.level && other.scope.kind === entry.scope.kind,
      ) === idx,
  );

  const extraCapabilities = canManage
    ? [
        "employee_directory_manage",
        "employee_rrn_reveal",
        "employee_pii_reveal",
        "hr_certificate_read",
        "attendance_read",
        "payroll_read",
        "exit_case_report",
        "exit_case_hr_confirm",
        "exit_case_hq_confirm",
        "exit_settlement_manage",
      ]
    : [];

  await mockRoute(page, "post", "/api/v1/auth/token/refresh", { status: 200, json: saeonAdminToken() });
  await mockRoute(page, "get", "/api/v1/users/me", { status: 200, json: saeonAdminUser() });
  await mockRoute(page, "get", "/api/v1/me/authz", {
    status: 200,
    json: {
      ...authz,
      capabilities: [
        ...authz.capabilities,
        ...extraCapabilities.map(feature => ({
          feature,
          permission: "allow" as const,
          branch_scope: { kind: "all" as const },
          org_wide: true,
          scoped: false,
        })),
      ],
    },
  });
  const mergedDecisions = Object.assign({}, ...accessPaths.map(path => screenAccess(path).decisions));
  await mockRoute(page, "get", "/api/v1/access/me", {
    status: 200,
    json: {
      ...screenAccess("/people"),
      decisions: {
        ...mergedDecisions,
        ...(canManage ? { certificate_settings_manage: true } : {}),
      },
      entries: dedupedEntries,
    },
  });

  await mockRoute(page, "get", "/api/v1/settings", { status: 200, json: contractWindowSettings(60) });
  await mockRoute(page, "get", "/api/v1/legal-entities", { status: 200, json: saeonLegalEntities() });
  await mockRoute(page, "get", "/api/v1/org-structure", { status: 200, json: saeonOrgStructure() });
  await mockRoute(page, "get", "/api/v1/org-units", { status: 200, json: { items: saeonOrgUnits() } });
  await mockRoute(page, "get", "/api/v1/job-titles", { status: 200, json: { items: [], can_manage: canManage } });
  await mockRoute(page, "get", "/api/v1/reason-codes", req => {
    const domain = new URL(req.url()).searchParams.get("domain") ?? "";
    return { status: 200, json: { domain, items: saeonReasonCodes(domain).map(x => ({ ...x, system: false })) } };
  });
  await mockRoute(page, "get", "/api/v1/employees/{id}", req => ({
    status: 200,
    json: saeonEmployeeDetail(employeeIdFromPath(req.url())),
  }));
  await mockRoute(page, "get", "/api/v1/employees/{id}/unit-position", req => {
    const emp = saeonEmployeeDetail(employeeIdFromPath(req.url(), 1)).employee;
    return { status: 200, json: { org_unit_id: emp.org_unit_id ?? null, index: 0, total: 0, prev_id: null, next_id: null, pre_hire_count: 0 } };
  });
  await mockRoute(page, "get", "/api/v1/employees/facets", req => ({
    status: 200,
    json: saeonEmployeeFacets(new URL(req.url()).searchParams),
  }));
  await mockRoute(page, "get", "/api/v1/employees", req => ({
    status: 200,
    json: saeonFilterEmployees(new URL(req.url()).searchParams),
  }));
  await mockRoute(page, "get", "/api/v1/employees/import/unplaced", () =>
    canManage
      ? { status: 200, json: unplacedPopulated ? saeonUnplacedQueue() : { count: 0, next_cursor: null, items: [] } }
      : { status: 403, json: failure("forbidden") },
  );
  await mockRoute(page, "get", "/api/v1/employment-assignments/unmapped-companies", () =>
    canManage
      ? { status: 200, json: unplacedPopulated ? saeonUnmappedCompanies() : { items: [] } }
      : { status: 403, json: failure("forbidden") },
  );
  await mockRoute(page, "post", "/api/v1/employment-assignments/map-company", () =>
    canManage
      ? { status: 200, json: { company_text: "mapped", legal_entity_id: "00000000-0000-4000-8100-000000000001", workplace_id: "00000000-0000-4000-8200-000000000101", mapped: 2 } }
      : { status: 403, json: failure("forbidden") },
  );
  await mockRoute(page, "get", "/api/v1/employee-number-rules", { status: 200, json: [] });
  await mockRoute(page, "get", "/api/v1/hr/minimum-wage", request => ({ status: 200, json: { on: new URL(request.url()).searchParams.get("on")!, hourly_won: 10320, floor_won: 2156880, pay_unit: "MONTHLY" as const, instrument: { name_ko: "Synthetic notice", promulgation_ko: "", url: "https://example.invalid", enforced_on: "2026-01-01" } } }));
  await mockRoute(page, "get", "/api/v1/employee-import-runs/{run_id}", () =>
    canManage ? { status: 200, json: saeonImportRuns().items[0]! } : { status: 403, json: failure("forbidden") },
  );
  await mockRoute(page, "get", "/api/v1/employee-import-runs", () =>
    canManage ? { status: 200, json: saeonImportRuns() } : { status: 403, json: failure("forbidden") },
  );
  const dryRunState: MockImportDryRunState = {
    repairedCells: {},
    recordedIdentifiers: {},
  };

  await mockRoute(page, "post", "/api/v1/employees/import/preview", req => {
    if (!canManage) return { status: 403, json: failure("forbidden") };
    const rawBody = req.postData() ?? "";
    if (rawBody.includes("BaseSalary") && rawBody.includes('"target":"')) {
      return { status: 422, json: failure("mapping_restricted_column") };
    }
    return { status: 200, json: saeonImportPreview() };
  });
  await mockRoute(page, "put", "/api/v1/employees/import/{run_id}/cells", req => {
    if (!canManage) return { status: 403, json: failure("forbidden") };
    const runId = employeeIdFromPath(req.url(), 1);
    const body = req.postDataJSON() as S["ImportCellsRepairRequest"] | null;
    const cells = body?.cells ?? {};
    let repairedRows = 0;
    for (const [sourceKey, fields] of Object.entries(cells)) {
      for (const [field, rawVal] of Object.entries(fields)) {
        if (field === "rrn" || field === "phone" || field === "name") {
          return { status: 422, json: failure("mapping_restricted_column") };
        }
        const val = rawVal.trim();
        if (field.endsWith("_date") && val) {
          if (/^\d{2}[-/.]\d{1,2}[-/.]\d{1,2}$/.test(val) || (/^\d{4}-\d{2}-\d{2}$/.test(val) && Number(val.slice(0, 4)) < 1900)) {
            return { status: 422, json: failure("two_digit_year") };
          }
          if (!/^\d{4}-\d{2}-\d{2}$/.test(val)) {
            return { status: 422, json: failure("invalid_date") };
          }
        }
      }
      dryRunState.repairedCells![sourceKey] = { ...(dryRunState.repairedCells![sourceKey] ?? {}), ...fields };
      repairedRows += 1;
    }
    return { status: 200, json: { run_id: runId, repaired_rows: repairedRows, cells: dryRunState.repairedCells! } };
  });
  await mockRoute(page, "put", "/api/v1/employees/import/{run_id}/rows/{source_key}/identifier", req => {
    if (!canManage) return { status: 403, json: failure("forbidden") };
    if (passkeyStepUpMode === "step_up_required") return { status: 401, json: failure("step_up_required") };
    if (passkeyStepUpMode === "refused") return { status: 403, json: failure("forbidden") };
    const parts = new URL(req.url()).pathname.split("/").filter(Boolean);
    const runId = parts[parts.length - 4]!;
    const sourceKey = decodeURIComponent(parts[parts.length - 2]!);
    const body = req.postDataJSON() as S["ImportRowIdentifierRequest"] | null;
    const expectedHash = createHash("sha256").update(`${runId}:${sourceKey}`).digest("hex");
    if (
      body?.step_up?.binding?.action_kind !== "PII_RECORD" ||
      body?.step_up?.binding?.object_id !== runId ||
      body?.step_up?.binding?.payload_hash !== expectedHash
    ) {
      return { status: 401, json: failure("passkey_step_up_binding_mismatch") };
    }
    const clean = (body?.rrn ?? "").replace(/\D/g, "");
    if (!rrnChecksumValid(clean)) {
      return { status: 422, json: failure("rrn_invalid") };
    }
    if (clean.slice(7, 12) === "99999") {
      return { status: 409, json: failure("rrn_in_use") };
    }
    const seventh = Number(clean[6]);
    const idType = body?.id_type ?? (seventh >= 5 ? "ARC" : "RRN");
    if ((idType === "RRN" && seventh >= 5) || ((idType === "ARC" || idType === "DOMESTIC_RESIDENCE") && seventh < 5)) {
      return { status: 422, json: failure("id_type_rrn_mismatch") };
    }
    const sexDerived = (seventh % 2 === 1 ? "MALE" : "FEMALE") as "MALE" | "FEMALE";
    dryRunState.recordedIdentifiers![sourceKey] = { id_type: idType, sex_derived: sexDerived };
    return {
      status: 200,
      json: { run_id: runId, source_key: sourceKey, id_type: idType, recorded: true, sex_derived: sexDerived },
    };
  });
  await mockRoute(page, "post", "/api/v1/employees/import/{run_id}/dry-run", () =>
    canManage ? { status: 200, json: saeonImportDryRun(dryRunState) } : { status: 403, json: failure("forbidden") },
  );
  await mockRoute(page, "get", "/api/v1/hr/people/data-health", req => {
    const params = new URL(req.url()).searchParams;
    const category = params.get("category");
    const limit = Number(params.get("limit") ?? "20") || 20;
    return { status: 200, json: saeonPeopleDataHealth({ category, limit, canManage, steps: params.get("steps"), employeeId: params.get("employee_id") }) };
  });
  await mockRoute(page, "get", "/api/v1/employees/voided", { status: 200, json: [] });
  await mockRoute(page, "get", "/api/v1/employees/{id}/personal-facts", req => ({
    status: 200,
    json: saeonPersonalFacts(employeeIdFromPath(req.url(), 1)),
  }));
  await mockRoute(page, "get", "/api/v1/employees/{id}/register-facts", req => ({
    status: 200,
    json: saeonRegisterFacts(employeeIdFromPath(req.url(), 1)),
  }));
  await mockRoute(page, "get", "/api/v1/employees/{id}/employment-facts", req => ({
    status: 200,
    json: saeonEmploymentFacts(employeeIdFromPath(req.url(), 1)),
  }));
  await mockRoute(page, "get", "/api/v1/employees/{id}/records", req => ({
    status: 200,
    json: saeonPersonRecords(employeeIdFromPath(req.url(), 1)),
  }));
  await mockRoute(page, "get", "/api/v1/employees/{id}/lifecycle-events", req => ({
    status: 200,
    json: saeonLifecycleEvents(employeeIdFromPath(req.url(), 1)),
  }));
  await mockRoute(page, "get", "/api/v1/employees/{id}/lifecycle-cases", { status: 200, json: [] });
  await mockRoute(page, "get", "/api/v1/employees/{id}/contracts", { status: 200, json: { items: [] } });
  await mockRoute(page, "get", "/api/v1/employees/{id}/end-options", req =>
    canManage
      ? { status: 200, json: saeonEndOptions(employeeIdFromPath(req.url(), 1)) }
      : { status: 403, json: failure("forbidden") },
  );
  await mockRoute(page, "get", "/api/v1/employees/{id}/rrn", req =>
    canManage
      ? { status: 200, json: saeonRrnStatus(employeeIdFromPath(req.url(), 1)) }
      : { status: 403, json: failure("forbidden") },
  );
  // The salary account as the server keeps it for this viewer: the bank and last four digits only. Each write names the
  // version it saw and carries a passkey bound to the person's account; whoever entered an account cannot confirm it,
  // nor can anyone confirm it for a person who signs in (the admin and the hero), who confirms their own.
  const linked = new Set([saeonAdminUser().employee_id, SAEON_HERO_ID]);
  let bankAccount: S["MaskedBankAccount"] | null = bankEnteredByOther
    ? { bank_code: "088", bank_name: "Synthetic Bank", account_last4: "6789", holder_name: "Kim Synthetic", source: "HR", recorded_at: "2026-12-01T00:00:00.000Z", confirmed_at: null }
    : null;
  let enteredHere = false;
  // Each write as sent (`expected_recorded_at` as it came, absent included) and the version it left on file.
  const bankWrites: { kind: "enter" | "confirm"; expected_recorded_at: string | null | undefined; recorded_at: string }[] = [];
  const bankStatus = (employee_id: string): S["EmployeeBankAccountStatus"] => ({
    employee_id,
    account: bankAccount,
    can_edit: true,
    can_confirm: !!bankAccount && !bankAccount.confirmed_at && !enteredHere && !linked.has(employee_id),
  });
  // The server binds the passkey to the operation and the person; an entry adds its bank code and last four digits.
  const bankRefusal = (employeeId: string, operation: string, body: { step_up?: S["MobilePasskeyStepUpEnvelope"] | null; expected_recorded_at?: string | null } | null) => {
    if (!canManage) return { status: 403 as const, json: failure("out_of_scope") };
    const binding = body?.step_up?.binding;
    if (!binding) return { status: 401 as const, json: failure("step_up_required") };
    const hash = createHash("sha256").update(`BANK_ACCOUNT:${operation}:${employeeId}`).digest("hex");
    if (binding.action_kind !== "PII_RECORD" || binding.object_id !== employeeId || binding.payload_hash !== hash) {
      return { status: 401 as const, json: failure("passkey_step_up_failed") };
    }
    if ((body?.expected_recorded_at ?? null) !== (bankAccount?.recorded_at ?? null)) return { status: 409 as const, json: failure("bank_account_changed") };
    return null;
  };
  await mockBankList(page);
  await mockRoute(page, "get", "/api/v1/employees/{id}/bank-account", req =>
    canManage ? { status: 200, json: bankStatus(employeeIdFromPath(req.url(), 1)) } : { status: 403, json: failure("out_of_scope") },
  );
  await mockRoute(page, "put", "/api/v1/employees/{id}/bank-account", req => {
    const employeeId = employeeIdFromPath(req.url(), 1);
    const body = req.postDataJSON() as S["EmployeeBankAccountInput"] | null;
    const refused = bankRefusal(employeeId, `RECORD:${body?.bank_code.trim()}:${body?.account_number.normalize("NFKC").replace(/\D/g, "").slice(-4)}`, body);
    if (refused) return refused;
    const { bank_code, bank_name, account_number, holder_name } = body!;
    // The server's field rules: hyphens and spaces are the only separators a number may carry.
    const digits = account_number.normalize("NFKC").replace(/[\s-]/g, "");
    const chars = (text: string) => [...text.trim()].length;
    if (!/^\d{3}$/.test(bank_code.trim())) return { status: 422 as const, json: failure("bank_code_invalid") };
    if (!chars(bank_name) || chars(bank_name) > 40) return { status: 422 as const, json: failure("bank_name_invalid") };
    if (!/^\d{8,16}$/.test(digits)) return { status: 422 as const, json: failure("account_number_invalid") };
    if (!chars(holder_name) || chars(holder_name) > 100) return { status: 422 as const, json: failure("account_holder_invalid") };
    enteredHere = true;
    // A replacement made in the same millisecond is still a new version.
    const recorded_at = new Date(Math.max(Date.now(), Date.parse(bankAccount?.recorded_at ?? "1970-01-01") + 1)).toISOString();
    bankAccount = { bank_code, bank_name, account_last4: digits.slice(-4), holder_name, source: "HR", recorded_at, confirmed_at: null };
    bankWrites.push({ kind: "enter", expected_recorded_at: body!.expected_recorded_at, recorded_at });
    return { status: 200 as const, json: bankStatus(employeeId) };
  });
  await mockRoute(page, "post", "/api/v1/employees/{id}/bank-account/confirm", req => {
    const employeeId = employeeIdFromPath(req.url(), 2);
    const body = req.postDataJSON() as S["EmployeeBankAccountConfirm"] | null;
    // The version confirmed is required; with none on file, any version named is stale.
    if (typeof body?.expected_recorded_at !== "string") return { status: 422 as const, json: failure("validation") };
    const refused = bankRefusal(employeeId, "CONFIRM", body);
    if (refused) return refused;
    if (!bankAccount) return { status: 409 as const, json: failure("bank_account_changed") };
    if (linked.has(employeeId)) return { status: 409 as const, json: failure("bank_account_confirm_by_employee") };
    if (enteredHere) return { status: 403 as const, json: failure("bank_account_second_person_required") };
    bankWrites.push({ kind: "confirm", expected_recorded_at: body!.expected_recorded_at, recorded_at: bankAccount.recorded_at });
    bankAccount = { ...bankAccount, confirmed_at: new Date().toISOString() };
    return { status: 200 as const, json: bankStatus(employeeId) };
  });
  await mockRoute(page, "put", "/api/v1/employees/{id}/rrn", req => {
    if (!canManage || passkeyStepUpMode === "refused") return { status: 403, json: failure("forbidden") };
    if (passkeyStepUpMode === "step_up_required") return { status: 401, json: failure("step_up_required") };
    const empId = employeeIdFromPath(req.url(), 1);
    const body = req.postDataJSON() as S["EmployeeRrnRecordRequest"] | null;
    const clean = (body?.rrn ?? "").replace(/\D/g, "");
    if (!rrnChecksumValid(clean)) return { status: 422, json: failure("rrn_invalid") };
    const seventh = Number(clean[6]);
    const idType = body?.id_type ?? (seventh >= 5 ? "ARC" : "RRN");
    if ((idType === "RRN" && seventh >= 5) || ((idType === "ARC" || idType === "DOMESTIC_RESIDENCE") && seventh < 5)) {
      return { status: 422, json: failure("id_type_rrn_mismatch") };
    }
    return { status: 201, json: { employee_id: empId, recorded: true, masked: maskRrn(clean), source: "FORM" as const } };
  });

  await mockRoute(page, "post", "/api/v1/auth/passkey/step-up/start", req => {
    if (passkeyStepUpMode === "refused") {
      return { status: 403, json: failure("forbidden") };
    }
    const reqBody = req.postDataJSON() as { binding?: S["MobilePasskeyStepUpBinding"] } | null;
    const reqBinding = reqBody?.binding;
    return {
      status: 200,
      json: {
        ceremony_id: "saeon-rrn-ceremony",
        challenge: { publicKey: { challenge: "Y2hhbGxlbmdl" } },
        expires_at: "2026-11-10T01:00:00Z",
        binding: {
          action_kind: reqBinding?.action_kind ?? "RRN_REVEAL",
          object_id: reqBinding?.object_id ?? SAEON_HERO_ID,
          reason_key: reqBinding?.reason_key ?? "INSURANCE_FILING",
          replay_attempt: reqBinding?.replay_attempt ?? null,
          ...(reqBinding?.payload_hash ? { payload_hash: reqBinding.payload_hash } : {}),
        },
      },
    };
  });
  await mockRoute(page, "post", "/api/v1/employees/{id}/rrn/reveal", req => {
    if (passkeyStepUpMode === "step_up_required") {
      return { status: 401, json: failure("step_up_required") };
    }
    if (passkeyStepUpMode === "refused" || !canManage) {
      return { status: 403, json: failure("forbidden") };
    }
    const empId = employeeIdFromPath(req.url(), 2);
    return { status: 200, json: { employee_id: empId, ...saeonRrnReveal(empId) } };
  });
  await mockRoute(page, "post", "/api/v1/employees/{id}/reveal", req => {
    if (passkeyStepUpMode === "step_up_required") {
      return { status: 401, json: failure("step_up_required") };
    }
    if (passkeyStepUpMode === "refused" || !canManage) {
      return { status: 403, json: failure("forbidden") };
    }
    const empId = employeeIdFromPath(req.url(), 1);
    const body = req.postDataJSON() as { field?: string } | null;
    const field = body?.field ?? "PHONE";
    return { status: 200, json: { employee_id: empId, field, ...saeonFieldReveal(empId, field) } as never };
  });

  await mockRoute(page, "get", "/api/v1/hr/certificates/{id}", req =>
    canManage
      ? { status: 200, json: saeonCertificateDetail(employeeIdFromPath(req.url())) }
      : { status: 403, json: failure("forbidden") },
  );
  await mockRoute(page, "get", "/api/v1/hr/certificates", req => {
    if (!canManage) return { status: 403, json: failure("forbidden") };
    const empId = new URL(req.url()).searchParams.get("employee_id") || SAEON_HERO_ID;
    return { status: 200, json: saeonCertificates(empId) };
  });
  await mockRoute(page, "get", "/api/v1/hr/certificates/precondition", {
    status: 200,
    json: { settings_configured: true, reason_code: null },
  });
  await mockRoute(page, "get", "/api/v1/hr/certificate-settings", () =>
    canManage ? { status: 200, json: saeonCertificateSettings() } : { status: 403, json: failure("forbidden") },
  );
  await mockRoute(page, "put", "/api/v1/hr/certificate-settings", req =>
    canManage
      ? { status: 200, json: { ...(req.postDataJSON() as Record<string, unknown>), version: 2 } as S["CertificateSettings"] }
      : { status: 403, json: failure("forbidden") },
  );
  await mockRoute(page, "get", "/api/v1/attendance/people/{employee_id}/month", req => {
    const url = new URL(req.url());
    const empId = employeeIdFromPath(req.url(), 1);
    const month = url.searchParams.get("month") ?? "2026-11";
    return { status: 200, json: saeonPersonMonthAttendance(empId, month) };
  });
  await mockRoute(page, "get", "/api/v1/payroll/employees/{employeeId}/payslip-draft", req => {
    if (!canManage) return { status: 403, json: failure("forbidden") };
    return { status: 200, json: saeonPayslipDraft(employeeIdFromPath(req.url(), 1)) };
  });
  await mockRoute(page, "get", "/api/v1/directory/people", {
    status: 200,
    json: { items: [], limit: 100, offset: 0, total: 0 },
  });
  await mockRoute(page, "get", "/api/v1/person-binding-reviews", {
    status: 200,
    json: { items: [], limit: 100, offset: 0, total: 0 },
  });
  await mockRoute(page, "post", "/api/v1/employees/register-facts/query", req =>
    canManage
      ? { status: 200, json: saeonRegisterFactsBatch(req.postDataJSON() as S["RegisterFactsQueryRequest"] | null) }
      : { status: 403, json: failure("forbidden") },
  );
  await mockRoute(page, "get", "/api/v1/hr/exit-cases/{id}", req =>
    canManage
      ? { status: 200, json: saeonExitCaseDetail(employeeIdFromPath(req.url())) }
      : { status: 403, json: failure("forbidden") },
  );
  await mockRoute(page, "get", "/api/v1/hr/exit-cases/counts", req =>
    canManage
      ? { status: 200, json: saeonExitCaseCounts(new URL(req.url()).searchParams.get("search") ?? undefined) }
      : { status: 403, json: failure("forbidden") },
  );
  await mockRoute(page, "post", "/api/v1/hr/exit-cases/bulk", req => {
    if (!canManage) return { status: 403, json: failure("forbidden") };
    const body = req.postDataJSON() as { items?: unknown[]; selection?: { expected_count: number } } | null;
    return { status: 202, json: queuedJob("exit_report", body?.selection?.expected_count ?? body?.items?.length ?? 0) };
  });
  await mockRoute(page, "get", "/api/v1/hr/exit-cases", req => {
    if (!canManage) return { status: 200, json: { items: [], total: 0, limit: 100, offset: 0 } };
    const params = new URL(req.url()).searchParams;
    return {
      status: 200,
      json: saeonExitCases({
        status: params.get("status") ?? undefined,
        search: params.get("search") ?? undefined,
      }),
    };
  });
  await mockRoute(page, "get", "/api/v1/lifecycle-cases/{id}", req => ({
    status: 200,
    json: {
      id: employeeIdFromPath(req.url()),
      employee_id: SAEON_HERO_ID,
      kind: "EXIT",
      state: "OPEN",
      trigger_id: null,
      effective_date: "2026-11-30",
      linked_case_id: null,
      cancellation_reason: null,
      version: 1,
      items: [],
    },
  }));
  await mockRoute(page, "get", "/api/v1/lifecycle-case-templates/{key}", { status: 200, json: [] });
  await mockRoute(page, "get", "/api/v1/employees/{id}/exit-guards", {
    status: 200,
    json: { protected_periods: [], notice_required: false, refusal_code: null, notice_pay: null, protection_rules: [] },
  });
  await mockRoute(page, "get", "/api/v1/appointment-notices/{id}", req =>
    canManage
      ? { status: 200, json: saeonNoticeDetail(employeeIdFromPath(req.url())) }
      : { status: 403, json: failure("forbidden") },
  );
  await mockRoute(page, "get", "/api/v1/appointment-notices/candidates", () =>
    canManage ? { status: 200, json: saeonNoticeCandidates() } : { status: 403, json: failure("forbidden") },
  );
  await mockRoute(page, "get", "/api/v1/appointment-notices", () =>
    canManage ? { status: 200, json: saeonNotices() } : { status: 403, json: failure("forbidden") },
  );
  await mockRoute(page, "post", "/api/v1/appointment-notices", () =>
    canManage ? { status: 201, json: saeonNoticeDetail("00000000-0000-4000-8970-000000000001") } : { status: 403, json: failure("forbidden") },
  );
  await mockRoute(page, "get", "/api/v1/employment-assignments", {
    status: 200,
    json: { items: [] },
  });

  return Object.assign(fixture, { bankWrites });
}
