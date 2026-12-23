// SPDX-License-Identifier: LicenseRef-Proprietary
// Verify the required cases against the fresh nextest reports from this
// workflow. A passing test suite cannot attest to a customer's payroll.
import assert from "node:assert/strict";
import { existsSync, globSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { collectDatabaseResults, verifyJUnit } from "./backend-tests.mjs";
import { stripRustCommentsAndStringLiterals } from "./check-executed-tests-cfg.mjs";

const backend = fileURLToPath(new URL("../backend/", import.meta.url));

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
    "professional_validation::independently_reviewed_professional_record_marks_the_run_payable_and_gates_nothing",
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

const attributes = "((?:#\\s*\\[[^\\]]*\\]\\s*)*)(?:pub(?:\\([^)]*\\))?\\s+)?";
const refuseConditional = (text, where) =>
  assert.doesNotMatch(text, /\bcfg\((?!test\)|feature = "test-postgres"\))/, where + " is built only under a condition that CI may not meet");

// An included file resolves its #[path] modules from its own folder.
const readRust = file => readFileSync(file, "utf8").replace(/^include!\("([^"]+)"\);$/gm, (_, part) =>
  readRust(join(dirname(file), part)).replaceAll('#[path = "', `$&${dirname(part)}/`));

// The reports show a missing case only after the whole suite ran; the source shows a renamed one at once.
export function checkRequiredCaseSource(mode, binary, name) {
  const [crate, target] = binary.split("::"), path = name.split("::"), test = path.pop();
  const manifests = globSync("{app,crates/**}/Cargo.toml", { cwd: backend }).map(file => join(backend, file))
    .filter(file => readFileSync(file, "utf8").includes(`\nname = "${crate}"\n`));
  assert.equal(manifests.length, 1, "no single package " + crate);
  const manifest = readFileSync(manifests[0], "utf8");
  assert.doesNotMatch(manifest, /^(?:auto)?tests? = false/m, crate + " switches test targets off");
  const needs = manifest.split(/^\[/m).find(part => part.startsWith("[test]]") && part.includes(`\nname = "${target}"\n`))
    ?.match(/^required-features = (.+)$/m)?.[1].match(/"[^"]+"/g) ?? [];
  const full = manifest.match(/^full = \[[\s\S]*?^\]/m)?.[0] ?? "";
  for (const feature of needs) assert.ok(full.includes(feature), binary + " needs a feature CI does not enable: " + feature);

  const crateRoot = dirname(manifests[0]);
  let file = (target ? [`tests/${target}.rs`, `tests/${target}/main.rs`] : ["src/lib.rs"])
    .map(root => join(crateRoot, root)).find(existsSync);
  assert.ok(file, "no test target " + binary);
  let source = readRust(file), folder = dirname(file);
  for (const module of path) {
    refuseConditional(source.match(/^#!\[cfg\(.*$/gm)?.join("\n") ?? "", file);
    const found = source.match(new RegExp("^" + attributes + "mod " + module + "\\s*([;{])", "m"));
    assert.ok(found, `${file} declares no module ${module}`);
    refuseConditional(found[1], binary + "::" + module);
    if (found[2] === "{") {
      const body = stripRustCommentsAndStringLiterals(source.slice(found.index + found[0].length));
      let depth = 1, end = 0;
      for (; depth && end < body.length; end++) depth += { "{": 1, "}": -1 }[body[end]] ?? 0;
      source = body.slice(0, end - 1);
      continue;
    }
    const given = found[1].match(/#\[path = "([^"]+)"\]/)?.[1];
    const plain = join(folder, module + ".rs");
    file = given ? join(dirname(file), given) : existsSync(plain) ? plain : join(folder, module, "mod.rs");
    folder = file === plain ? join(folder, module) : dirname(file);
    source = readRust(file);
  }
  refuseConditional(source.match(/^#!\[cfg\(.*$/gm)?.join("\n") ?? "", file);
  const code = stripRustCommentsAndStringLiterals(source);
  const declared = code.match(new RegExp(attributes + "(?:async\\s+)?fn " + test + "\\b"));
  const before = code.slice(0, declared?.index);
  assert.ok(declared && before.split("{").length === before.split("}").length, `${file} declares no function ${test}`);
  refuseConditional(declared[1], name);
  // The database shards run only SQLx tests; the unit shard that is checked runs only library tests.
  assert.match(declared[1], mode === "--database" ? /#\[sqlx::test\b/ : /#\[test\]/, name + " is not a test this mode runs");
  assert.ok(mode === "--database" || !target, binary + " does not run with the library tests");
  assert.doesNotMatch(declared[1], /\bignore\b/, name + " is ignored");
}

export function checkPayrollSources() {
  for (const mode of ["--domain", "--database"])
    for (const [binary, name] of requiredPayrollCases(mode)) checkRequiredCaseSource(mode, binary, name);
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
  checkPayrollSources();
  const passed = checkPayrollEvidence(mode, directory);
  console.log("Verified " + passed + " required payroll tests for " + mode.slice(2) + ".");
}
