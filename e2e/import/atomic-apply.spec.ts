// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import { go, unique, reloadAndWait } from "../flows";
import { openTenant } from "../helpers/tenant";
import { setupCompany } from "../setup-flows";
import { apiOf, bearerOf, headcount } from "../helpers/api";
import { confirmImportColumns, chooseWorkbook } from "../helpers/import";
import { workbook, withRrn } from "../helpers/import-layouts";
import { settled } from "../helpers/import-queue";
import { psql } from "../idle-fixture";
import { atPhoneWidth, expectAccessible, fits } from "../a11y";
import { shotSet } from "../shots";
import { forgetResize } from "../stability";

test.describe.configure({ mode: "serial" });

test("an interrupted import leaves no people and retry replays the complete report", { tag: ["@hr", "@negative"] }, async ({ browser }) => {
  test.setTimeout(300_000);
  const slug = "atomicimport";
  const admin = await openTenant(browser, slug, "이관검증");
  await setupCompany(admin, "이관검증", "본점");
  const api = apiOf(admin, bearerOf(admin));
  await go(admin, "/people/import");
  await chooseWorkbook(admin, "검증명부.xlsx", await workbook([{ name: "명부", lines: withRrn([
    ["사번", "성명", "입사일", "고용형태"],
    ["AT-001", "가검증", "2020-03-02", "정규직"],
    ["AT-002", "나검증", "2021-04-01", "정규직"],
  ]) }]));
  await admin.getByRole("button", { name: "명부 미리보기" }).click();
  const confirmed = await confirmImportColumns(admin);
  expect(confirmed).toBeDefined();
  const run = confirmed!.run_id;
  await admin.getByRole("button", { name: "모의 반영 실행" }).click();
  await settled(admin);
  // Fault injection only: the tenant, structure and workbook all use the product.
  // Trip the final ledger write for this run, after its people and placements were written in the same transaction.
  // The shared audit table also receives writes from other journeys while this fixture is installed.
  psql(unique(slug), `CREATE FUNCTION fail_import_settle() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN RAISE EXCEPTION 'injected settle failure'; END $$;
CREATE TRIGGER fail_import_settle AFTER UPDATE OF rollback_ledger_complete ON data_import_runs
 FOR EACH ROW WHEN (NEW.id='${run}'::uuid AND NEW.rollback_ledger_complete) EXECUTE FUNCTION fail_import_settle();`);
  const applyPath = `/employees/import/${run}/apply`;
  try {
    await admin.getByRole("button", { name: /^명부 반영: 신규 2명/ }).click();
    await expect.poll(async () => (await (await api(applyPath)).json()).state, { timeout: 60_000 }).toBe("failed");
    const failed = await (await api(applyPath)).json();
    expect(failed.error.code).toBe("internal");
    expect(failed.error.message).toBe("internal server error");
    expect(failed.error.support_ref).toMatch(/^[0-9a-f]{32}$/);
    // Old jobs can contain driver text even though GET succeeds with 200.
    psql(unique(slug), `UPDATE data_import_runs SET apply_job=jsonb_set(apply_job,'{error}',
      '{"code":"internal","message":"private database value","refusals":["private row value"]}'::jsonb)
      WHERE id='${run}';`);
    const legacy = await api(applyPath);
    expect(legacy.status()).toBe(200);
    expect((await legacy.json()).error).toEqual({ code: "internal", message: "internal server error" });
    await shotSet(admin, "import-interrupted");
    await forgetResize(admin);
    expect(await headcount(api), "the failed apply must leave the roster empty").toBe(0);
    await expect(admin.getByText("반영하지 못했습니다", { exact: true })).toBeVisible();
    await expect(admin.getByRole("alert")).not.toContainText("이미 들어간");
    await expect(admin.getByRole("heading", { name: "명부 반영 중", exact: true })).toHaveCount(0);
  } finally {
    psql(unique(slug), "DROP TRIGGER fail_import_settle ON data_import_runs; DROP FUNCTION fail_import_settle();");
  }
  await admin.getByRole("button", { name: "모의 반영으로 돌아가기" }).click();
  const applied = admin.waitForResponse(r => r.request().method() === "POST" && r.url().endsWith(applyPath));
  await admin.getByRole("button", { name: /^명부 반영: 신규 2명/ }).click();
  const response = await applied;
  expect([200, 202]).toContain(response.status());
  await expect(admin.getByRole("heading", { name: "명부를 반영했습니다" })).toBeVisible({ timeout: 60_000 });
  const job = await (await api(applyPath)).json();
  expect(job.state).toBe("done");
  expect(job.report.inserted).toBe(2);
  const replay = await api(applyPath, "POST", { dry_run_digest: job.dry_run_digest });
  expect(replay.status()).toBe(200);
  expect(await replay.json()).toEqual(job.report);
  expect(await headcount(api)).toBe(2);
  await expectAccessible(admin, "completed atomic import");
  await atPhoneWidth(admin, () => fits(admin, "completed atomic import"));
  await shotSet(admin, "import-retried");
  await reloadAndWait(admin);
  await expect(admin.getByRole("heading", { name: "명부를 반영했습니다" })).toBeVisible();
  expect(await headcount(api)).toBe(2);
});

test("import progress reaches the screen before any employee is committed", { tag: ["@hr"] }, async ({ browser }) => {
  test.setTimeout(300_000);
  const slug = "progressimport";
  const admin = await openTenant(browser, slug, "이관진행검증");
  await setupCompany(admin, "이관진행검증", "본점");
  const api = apiOf(admin, bearerOf(admin));
  await go(admin, "/people/import");
  await chooseWorkbook(admin, "진행명부.xlsx", await workbook([{ name: "명부", lines: withRrn([
    ["사번", "성명", "입사일", "고용형태"],
    ...Array.from({ length: 300 }, (_, n) => [`PR-${n}`, `검증직원${n}`, "2020-03-02", "정규직"]),
  ]) }]));
  await admin.getByRole("button", { name: "명부 미리보기" }).click();
  const confirmed = await confirmImportColumns(admin);
  expect(confirmed).toBeDefined();
  const run = confirmed!.run_id;
  await admin.getByRole("button", { name: "모의 반영 실행" }).click();
  await settled(admin);
  // Hold each chunk until the browser has observed the preceding committed counter.
  psql(unique(slug), `CREATE TABLE import_progress_gate (done int PRIMARY KEY, released boolean NOT NULL DEFAULT false);
INSERT INTO import_progress_gate(done) VALUES (100),(200);
GRANT SELECT ON import_progress_gate TO console_rt;
CREATE FUNCTION pause_import_progress() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
 WHILE EXISTS (SELECT 1 FROM public.import_progress_gate WHERE done=NEW.done AND NOT released) LOOP
  PERFORM pg_sleep(0.05);
 END LOOP;
 RETURN NEW;
END $$;
CREATE TRIGGER pause_import_progress BEFORE UPDATE OF done ON import_apply_progress
 FOR EACH ROW WHEN (NEW.run_id='${run}'::uuid) EXECUTE FUNCTION pause_import_progress();`);
  try {
    await admin.getByRole("button", { name: /^명부 반영: 신규 300명/ }).click();
    const progress = admin.getByRole("progressbar", { name: "명부 반영 중" });
    await expect(progress).toHaveText(/0행\s*\/\s*300행/, { timeout: 60_000 });
    psql(unique(slug), "UPDATE import_progress_gate SET released=true WHERE done=100;");
    await expect(progress).toHaveText(/100행\s*\/\s*300행/, { timeout: 60_000 });
    expect(await headcount(api), "progress must not expose the uncommitted roster").toBe(0);
    await atPhoneWidth(admin, () => fits(admin, "live import progress"));
    // Capture the job itself: the full 300-row preview exceeds Firefox's screenshot height limit.
    if (process.env.STRUCT_SHOTS) {
      const card = admin.locator('[aria-labelledby="import-job"]');
      for (const width of [1440, 390]) {
        await admin.setViewportSize({ width, height: 900 });
        for (const theme of ["light", "dark"]) {
          await admin.locator("html").evaluate((el, mode) => { el.dataset.theme = mode; }, theme);
          await fits(admin, "live import progress");
          await card.screenshot({ path: `${process.env.STRUCT_SHOTS}/import-live-progress--${width}-${theme}.png` });
        }
      }
    }
    psql(unique(slug), "UPDATE import_progress_gate SET released=true WHERE done=200;");
    await expect(admin.getByRole("heading", { name: "명부를 반영했습니다" })).toBeVisible({ timeout: 60_000 });
    expect(await headcount(api)).toBe(300);
  } finally {
    psql(unique(slug), "UPDATE import_progress_gate SET released=true;");
    await expect.poll(async () => (await (await api(`/employees/import/${run}/apply`)).json()).state, { timeout: 60_000 }).toMatch(/^(done|failed)$/);
    psql(unique(slug), "DROP TRIGGER pause_import_progress ON import_apply_progress; DROP FUNCTION pause_import_progress(); DROP TABLE import_progress_gate;");
  }
});
