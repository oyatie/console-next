// SPDX-License-Identifier: LicenseRef-Proprietary
// Verify the required cases against the fresh nextest reports from this
// workflow. A passing test suite cannot attest to a customer's payroll.
import assert from "node:assert/strict";
import { globSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { collectDatabaseResults, verifyJUnit } from "./backend-tests.mjs";

const domain = {
  "console-payroll-domain": [
    "tests::refuses_to_estimate_income_tax_without_an_nts_table_row",
    "tests::minimum_wage_check_refuses_to_pass_without_hours",
    "tests::release_gate_requires_validated_golden_case_and_professional_artifact",
    "tests::release_gate_rejects_an_empty_official_source_url_list",
    "tests::release_gate_rejects_a_blank_reviewer_reference",
    "tests::release_gate_rejects_an_artifact_digest_that_is_not_64_hex",
    "tests::release_gate_recomputes_every_golden_case_and_not_only_the_first",
    "tests::release_gate_rejects_a_case_signed_against_a_different_rate_table_version",
    "tests::golden_case_gc_2026_07_kr_monthly_a_matches_the_hand_calculation_to_the_won",
    "earnings::tests::validate_issued_buckets_before_and_after_signed_retro",
  ],
};

const database = {
  "console-hr-adapter-postgres::import2": [
    "restricted_remap::restricted_column_remap_refused_and_dry_run_apply_block_poisoned_profile",
  ],
  "console-payroll-rest::api": [
    "self_read_access::payslips_me_is_self_scoped_never_a_coworkers",
    "self_read_access::annual_withholding::annual_withholding_uses_only_the_callers_delivered_revision_and_employer",
  ],
  "console-payroll-rest::run_lifecycle_api": [
    "executive_drives_full_lifecycle_with_audit_readback",
    "itemized_earnings_reconcile_through_approval_and_payslip_delivery",
    "pay_action_access::lifecycle_writes_deny_without_leakage_and_cross_tenant_is_invisible",
    "professional_validation::independently_reviewed_professional_record_qualifies_only_the_verified_payroll_run",
    "run_wage_sources::earnings::computes_earnings_and_refuses_mismatched_or_downgraded_sources",
  ],
  "console-payroll-rest::exports_api": [
    "toggled_payroll_endpoints_stay_dark_until_released",
    "the_wage_ledger_needs_pay_export_not_just_pay_view",
    "an_export_holder_scoped_to_one_entity_downloads_no_run_file",
    "paid_is_attested_when_transfers_and_listed_exclusions_make_the_approved_net",
  ],
  "console-payroll-rest::bank_transfer_accounts_api": [
    "the_bank_preview_needs_pay_export_and_the_file_with_numbers_bank_export_too",
  ],
  "console-app::payroll_approvals_convergence_api": [
    "payroll_inbox_honors_step_up_and_bulk_settings_and_shows_disbursement_scheduled",
    "payroll_delegation_sod_refuses_delegate_acting_for_submitter",
  ],
  "console-inbox-rest::api": [
    "receipt::inbox_receipt_flow_is_person_scoped_and_passkey_gated",
  ],
};

export function requiredPayrollCases(mode) {
  assert.ok(mode === "--domain" || mode === "--database", "choose --domain or --database");
  return Object.entries(mode === "--domain" ? domain : database)
    .flatMap(([binary, names]) => names.map(name => [binary, name]));
}

export function checkPayrollEvidence(mode, directory) {
  const required = requiredPayrollCases(mode);
  const read = file => readFileSync(join(directory, file), "utf8");
  const report = file => {
    const xml = read(file);
    assert.doesNotMatch(xml, /<(?:failure|error|skipped)\b/, "unsuccessful case in payroll test report");
    return xml;
  };
  let selected;
  if (mode === "--domain") {
    selected = JSON.parse(read("inventory.json")).selected;
    verifyJUnit(report("junit.xml"), selected);
  } else {
    const plans = globSync("db-test-results-*/plan.json", { cwd: directory });
    assert.ok(plans.length, "database test plan missing");
    const plan = JSON.parse(read(plans[0]));
    assert.equal(plans.length, plan.shards.length, "database shard missing");
    const ordered = tests => tests.map(id => JSON.stringify(id)).sort();
    selected = plan.shards.flatMap(shard => shard.tests);
    assert.deepEqual(ordered(selected), ordered(plan.tests), "database plan identities differ");
    for (const [index, shard] of plan.shards.entries()) {
      assert.equal(shard.id, index + 1, "unexpected database shard id");
      const folder = "db-test-results-" + shard.id;
      const other = JSON.parse(read(folder + "/plan.json"));
      assert.deepEqual(other, plan, "database inventories differ");
      const reports = globSync(folder + "/junit-*.xml", { cwd: directory }).map(report);
      const result = collectDatabaseResults({ version: plan.version, tests: shard.tests, shards: [shard] }, reports);
      assert.equal(result.counts.failed, 0, "database test failures");
    }
  }
  for (const [binary, name] of required) {
    const count = selected.filter(([target, test]) => binary === target && name === test).length;
    assert.equal(count, 1, "expected one passing payroll test in " + binary + " for " + name);
  }
  return required.length;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [mode, directory, ...rest] = process.argv.slice(2);
  assert.ok(directory && !rest.length, "usage: check-payroll-release-gate.mjs --domain|--database <reports>");
  const passed = checkPayrollEvidence(mode, directory);
  console.log("Verified " + passed + " required payroll tests for " + mode.slice(2) + ".");
}
