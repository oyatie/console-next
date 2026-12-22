// SPDX-License-Identifier: LicenseRef-Proprietary
import { createHash } from "node:crypto";
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { openBrowserTestPage, startHarness } from "../../../lib/browser-test";
import { id } from "../../../../../../e2e/mock/fixtures";

const tenant = { id: id(5000), name: "Synthetic customer" };
let harness: Awaited<ReturnType<typeof startHarness>>;
beforeAll(async () => {
  await loadCatalog("ko");
  harness = await startHarness("clock-recovery", `
    import {createElement as h} from 'react';
    import {createRoot} from 'react-dom/client';
    import {QueryClient,QueryClientProvider} from '@tanstack/react-query';
    import {configure} from '@console/api';
    import {loadCatalog} from '@console/i18n';
    import {ClockRecovery} from '/apps/web/src/features/platform/ui/clock-recovery.tsx';
    import '/apps/web/src/app.css';
    await loadCatalog('ko');
    configure({baseUrl:location.origin,refresh:{kind:'cookie'},passkeys:{get:async()=>({id:'fixture'}),create:async()=>null}});
    createRoot(document.getElementById('root')).render(h(QueryClientProvider,{client:new QueryClient()},
      h(ClockRecovery,{org:${JSON.stringify(tenant)}})));
  `);
}, 60_000);
afterAll(() => harness?.close());

test("clock recovery binds each passkey to the tenant, request and reviewed operation", async () => {
  const { page, url } = harness;
  const hash = "ab".repeat(32);
  const start = "**/api/v1/auth/passkey/step-up/start";
  await page.route(start, route => route.fulfill({ json: { ceremony_id: id(5002), challenge: { publicKey: {} } } }));
  const root = `**/api/platform/orgs/${tenant.id}/clock-recovery/*`;
  let preview: string | null = null, approved = false;
  await page.route(root, route => route.request().method() === "POST" ? route.fulfill({ status: 204 }) : route.fulfill({ json: {
    missing_events: preview ? 2 : null, material_refs: preview ? 2 : null, preview_lines: preview ? 1 : null,
    review_hash: preview, invalidated_lines: null, approved, applied: false,
  } }));
  await page.route(root + "/approve", route => {
    approved = true;
    return route.fulfill({ status: 204 });
  });
  const trigger = page.getByRole("button", { name: t("opsRecovery.clock.title"), exact: true });
  await openBrowserTestPage(page, url, trigger);
  await trigger.click();
  const dialog = page.getByRole("dialog", { name: t("opsRecovery.clock.scope", { org: tenant.name }) });
  const employee = id(5003), day = "2025-02-01";
  await dialog.getByRole("textbox", { name: t("opsRecovery.clock.employee") }).fill(employee);
  await dialog.getByRole("textbox", { name: t("opsRecovery.clock.date") }).fill(day);
  const opening = page.waitForRequest(start);
  const submitted = page.waitForRequest(req => req.method() === "POST" && req.url().includes("/clock-recovery/"));
  await dialog.getByRole("button", { name: t("opsRecovery.clock.open") }).click();
  const { binding } = (await opening).postDataJSON();
  expect(binding).toMatchObject({ action_kind: "OPERATOR_RECOVERY", object_id: expect.any(String),
    payload_hash: createHash("sha256").update(`clock_recovery:${tenant.id}:${binding.object_id}:open:${employee}:${day}`).digest("hex") });

  const request = await submitted;
  const rid = binding.object_id;
  expect(request.url()).toBe(`${url}api/platform/orgs/${tenant.id}/clock-recovery/${rid}`);
  expect(request.postDataJSON()).toMatchObject({ employee_id: employee, work_date: day, step_up: { binding } });
  await element(dialog.getByText(t("opsRecovery.clock.waiting"))).toBeVisible();
  preview = hash;
  await dialog.getByRole("button", { name: t("opsRecovery.clock.refresh") }).click();
  await element(dialog.getByText(t("opsRecovery.otherOperator"))).toBeVisible();
  await element(dialog.getByRole("button", { name: t("opsRecovery.clock.approve") })).toHaveCount(0);

  // Start a separate review without carrying over the requester's state.
  preview = null;
  await page.reload();
  await trigger.click();
  const lookup = dialog.getByRole("button", { name: t("opsRecovery.clock.lookup") });
  await lookup.click();
  await dialog.getByRole("textbox", { name: t("opsRecovery.clock.request") }).fill(rid);
  await lookup.click();
  const approve = dialog.getByRole("button", { name: t("opsRecovery.clock.approve") });
  const refresh = dialog.getByRole("button", { name: t("opsRecovery.clock.refresh") });
  await element(dialog.getByText(t("opsRecovery.clock.waiting"))).toBeVisible();
  await element(approve).toHaveCount(0);
  preview = "incomplete";
  const invalid = page.waitForResponse(res => res.url().endsWith(rid));
  await refresh.click();
  await invalid;
  await element(refresh).toBeEnabled();
  await element(approve).toHaveCount(0);
  preview = hash;
  await refresh.click();
  await element(dialog.getByRole("textbox", { name: t("opsRecovery.clock.hash") })).toHaveValue(hash);
  const approval = page.waitForRequest(start);
  const decision = page.waitForRequest(root + "/approve");
  await approve.click();
  const proof = (await approval).postDataJSON().binding;
  expect(proof).toMatchObject({ action_kind: "OPERATOR_RECOVERY", object_id: rid,
    payload_hash: createHash("sha256").update(`clock_recovery:${tenant.id}:${rid}:approve:${hash}`).digest("hex") });
  const acceptance = await decision;
  expect(acceptance.url()).toBe(request.url() + "/approve");
  expect(acceptance.postDataJSON()).toMatchObject({ review_hash: hash, step_up: { binding: proof } });
  await element(dialog.getByText(t("opsRecovery.clock.approved"))).toBeVisible();
}, 60_000);
