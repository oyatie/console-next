// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, type Page } from "@playwright/test";
import type { components } from "@console/api";
import { t } from "@console/i18n";
import { test } from "../locale-fixture";
import { openAppLink } from "../shell";
import { installFaultClock } from "../states/fault-clock";
import { screens } from "../states/registry";
import { AT, authz, failure, id } from "./fixtures";
import { mockRoute } from "./route";
import { mockScreen } from "./screen";

type Notice = components["schemas"]["NoticeSummary"];
const list = "/api/v1/notices", item = "/api/v1/notices/{id}";
const branch = { id: id(901), name: "Gasan Depot" };
const original: Notice = { id: id(902), code: "NT-1", author_user_id: id(903), title: "Night service", body: "First departure at nine.", status: "published",
  category: "general", audience_scope: "branches", audience_branches: [branch], published_at: AT, created_at: AT, updated_at: AT, my_receipt: { acknowledged_at: null }, progress: null };
async function mount(page: Page, manage: boolean, enrolled = true) {
  const screen = await mockScreen(page,screens[0],"empty");
  const capabilities = enrolled ? ["served_notices", ...(manage ? ["served_notice_manage"] : [])] : [];
  await mockRoute(page,"get","/api/v1/me/authz",{ status: 200, json: { ...authz, capabilities: capabilities.map(feature => ({
    feature,permission:"allow" as const,org_wide:true,scoped:true,branch_scope:{ kind:"all" as const },
  })) } });
  return screen;
}
const open = (page: Page,kind: "create" | "edit" | "publish" | "correct" | "withdraw" | "discard" | "ack") =>
  page.getByRole("button",{ name:t(`bulletin.action.${kind}`),exact:true }).click();

test("a manager drafts for a named branch, edits the draft, publishes, follows the correction chain and withdraws it", async ({ page }) => {
  const screen = await mount(page,true);
  const rows: Notice[] = [];
  let seq = 0;
  const next = () => "2026-11-29T06:" + String(++seq).padStart(2,"0") + ":00Z";
  const find = (url: string) => rows.find(r => r.id === new URL(url).pathname.split("/")[4])!;
  const keys: string[] = [];
  await mockRoute(page,"get",list, req => ({ status:200, json:rows.filter(r => new URL(req.url()).searchParams.get("include_history") === "true" || ["draft","published"].includes(r.lifecycle_status ?? r.status)) }));
  await mockRoute(page,"get",item,req => ({status:200,json:find(req.url())}));
  await mockRoute(page,"get","/api/v1/branches",{status:200,json:[{...branch,region_id:id(904),deactivated_at:null,created_at:AT}]});
  await mockRoute(page,"get","/api/v1/notices/{id}/progress",{status:200,json:{total:2,acknowledged:1}});
  await mockRoute(page,"get","/api/v1/notices/{id}/receipts",req => ({status:200,json:{items:[{
    recipient_user_id:id(905),display_name:"Jo Kim",acknowledged_at:new URL(req.url()).searchParams.get("acknowledged") === "false" ? null : AT,
  }],total:1}}));
  await mockRoute(page,"post",list,req => {
    keys.push(req.headers()["idempotency-key"] ?? "");const d=req.postDataJSON();
    expect(d.audience).toEqual({scope:"branches",branch_ids:[branch.id]});
    const row:Notice={...original,status:"draft",code:null,published_at:null,updated_at:next(),my_receipt:null,title:d.title,body:d.body};
    rows.push(row);return {status:201,json:row};
  });
  await mockRoute(page,"patch",item,req => {
    const row=find(req.url()),d=req.postDataJSON();keys.push(req.headers()["idempotency-key"] ?? "");
    expect(d.expected_updated_at).toBe(row.updated_at); row.title=d.title;row.updated_at=next();return {status:200,json:row};
  });
  await mockRoute(page,"post","/api/v1/notices/{id}/publish",req=>{
    const row=find(req.url()); keys.push(req.headers()["idempotency-key"] ?? "");
    expect(new URL(req.url()).searchParams.get("expected_updated_at")).toBe(row.updated_at);
    row.status="published";row.code="NT-1";row.published_at=next();row.updated_at=row.published_at;return {status:200,json:row};
  });
  await mockRoute(page,"post","/api/v1/notices/{id}/correct",req=>{
    const row=find(req.url()),d=req.postDataJSON();keys.push(req.headers()["idempotency-key"] ?? "");
    expect(d.expected_updated_at).toBe(row.updated_at);
    if (keys.length === 4) { row.updated_at=next();return {status:409,json:failure("conflict")}; }
    row.lifecycle_status="superseded";row.successor_id=id(906);row.change_reason=d.reason;
    const successor:Notice={...row,id:id(906),predecessor_id:row.id,successor_id:null,lifecycle_status:"published",status:"published",code:"NT-2",body:d.body,
      correction_reason:d.reason,updated_at:next()};rows.push(successor);return {status:200,json:successor};
  });
  await mockRoute(page,"post","/api/v1/notices/{id}/withdraw",req=>{
    const row=find(req.url()),d=req.postDataJSON();keys.push(req.headers()["idempotency-key"] ?? "");
    expect(d.expected_updated_at).toBe(row.updated_at);row.lifecycle_status="withdrawn";row.change_reason=d.reason;row.updated_at=next();return {status:200,json:row};
  });
  try {
    await page.goto("/");await openAppLink(page, t("bulletin.title"));
    await expect(page.getByText(t("bulletin.empty"),{exact:true})).toBeVisible();await open(page,"create");
    const form=page.getByRole("dialog"),subject=form.getByRole("textbox",{name:t("bulletin.subject")}), body=form.getByRole("textbox",{name:t("bulletin.body")}),submit=form.locator("button[type=submit]");
    await subject.fill("Transit");await body.fill("Leaves at nine");await form.getByRole("combobox",{name:t("bulletin.audience")}).selectOption("branches");await expect(submit).toBeDisabled();
    await form.getByRole("checkbox",{name:branch.name}).check();await submit.click();
    await expect(page.getByRole("heading",{name:"Transit",exact:true}).first()).toBeVisible();await open(page,"edit");
    await subject.fill("Night transit");await submit.click();await expect(form).toHaveCount(0);await open(page,"publish");await submit.click();await expect(form).toHaveCount(0);
    await page.getByRole("combobox",{name:t("bulletin.filter")}).selectOption("waiting");await expect(page.getByText("Jo Kim",{exact:true})).toBeVisible();await open(page,"correct");
    const reason=form.getByRole("textbox",{name:t("bulletin.reason")});await body.fill("Leaves at ten");await reason.fill("New schedule");await submit.click();
    await form.getByRole("button",{name:t("bulletin.reload")}).click();await expect(reason).toHaveValue("");await expect(body).toHaveValue("Leaves at nine");
    await body.fill("Leaves at ten");await reason.fill("Correct departure");await submit.click();await expect(page.getByRole("link",{name:t("bulletin.previous")})).toBeVisible();
    await page.reload();await page.getByRole("link",{name:t("bulletin.previous")}).click();await expect(page.getByText("Leaves at nine",{exact:true})).toBeVisible();
    await page.getByRole("link",{name:t("bulletin.next")}).click();await open(page,"withdraw");await reason.fill("Service ended");await submit.click();await page.reload();
    await expect(page.getByText("Service ended",{exact:true})).toBeVisible();await expect(page.getByText("Correct departure",{exact:true})).toBeVisible();
    await expect(page.getByRole("button",{name:t("bulletin.action.correct"),exact:true})).toHaveCount(0);await page.goto("/notices");
    await expect(page.getByText(t("bulletin.empty"),{exact:true})).toBeVisible();await page.getByRole("combobox",{name:t("bulletin.view")}).selectOption("all");
    await expect(page.getByRole("row").filter({hasText:"Night transit"})).toHaveCount(2);
    expect(keys.every(Boolean)).toBe(true);expect(new Set(keys).size).toBe(6);expect(screen.unexpected).toEqual([]);
  } finally {screen.release();}
});

test("a manager discards a draft with a reason, and history remains read-only after reload",async({page})=>{
  const screen=await mount(page,true);const row:Notice={...original,status:"draft",code:null,published_at:null,my_receipt:null};
  await mockRoute(page,"get",item,()=>({status:200,json:row}));
  await mockRoute(page,"post","/api/v1/notices/{id}/discard",req=>{
    expect(req.postDataJSON()).toEqual({expected_updated_at:AT,reason:"Draft duplicated"});row.lifecycle_status="discarded";row.change_reason="Draft duplicated";return {status:200,json:row};
  });
  try {
    await page.goto("/notices/"+row.id);await open(page,"discard");const form=page.getByRole("dialog"),submit=form.locator("button[type=submit]");
    await expect(submit).toBeDisabled();await form.getByRole("textbox",{name:t("bulletin.reason")}).fill("Draft duplicated");await submit.click();
    await expect(form).toHaveCount(0);await page.reload();await expect(page.getByText("Draft duplicated",{exact:true})).toBeVisible();
    await expect(page.getByRole("button",{name:t("bulletin.action.publish"),exact:true})).toHaveCount(0);expect(screen.unexpected).toEqual([]);
  } finally {screen.release();}
});

test("only a snapshotted recipient can acknowledge and members cannot open management receipt reads",async({page})=>{
  const screen=await mount(page,false);const row={...original};let writes=0,privateReads=0;
  await mockRoute(page,"get",item,()=>({status:200,json:row}));
  await mockRoute(page,"get","/api/v1/notices/{id}/progress",()=>{privateReads++;return {status:403,json:failure("forbidden")};});
  await mockRoute(page,"get","/api/v1/notices/{id}/receipts",()=>{privateReads++;return {status:403,json:failure("forbidden")};});
  await mockRoute(page,"post","/api/v1/notices/{id}/ack",req=>{expect(req.headers()["idempotency-key"]).toBeTruthy();writes++;row.my_receipt={acknowledged_at:AT};return {status:204};});
  try {
    await page.setViewportSize({width:390,height:844});await page.goto("/notices/"+row.id);await open(page,"ack");await page.getByRole("dialog").locator("button[type=submit]").click();
    await expect(page.getByRole("dialog")).toHaveCount(0);await page.reload();const ack=page.getByRole("button",{name:t("bulletin.action.ack"),exact:true});
    await expect(ack).toHaveCount(0);await expect(page.getByRole("button",{name:t("bulletin.action.correct"),exact:true})).toHaveCount(0);
    row.my_receipt=null;await page.reload();await expect(page.getByText(row.body,{exact:true})).toBeVisible();await expect(ack).toHaveCount(0);
    expect(writes).toBe(1);expect(privateReads).toBe(0);expect(screen.unexpected).toEqual([]);
  } finally {screen.release();}
});

test("the board retries a failed list, pages, and honors an authoritative tenant refusal",async({page})=>{
  const screen=await mount(page,true);const held=Promise.withResolvers<void>();let stage="held";
  await installFaultClock(page,req=>new URL(req.url()).pathname===list);
  await mockRoute(page,"get",list,async req=>{
    if(stage==="held"){await held.promise;stage="failed";} if(stage==="failed")return {status:503,json:failure("unavailable")};
    if(stage==="denied")return {status:403,json:failure("forbidden")};
    const offset=Number(new URL(req.url()).searchParams.get("offset"));return {status:200,json:Array.from({length:offset?1:26},(_,i)=>({...original,id:id(950+offset+i),title:"Message "+(offset+i+1)}))};
  });
  try {
    await page.goto("/notices");await expect(page.getByRole("main").locator('[aria-busy="true"]').first()).toBeVisible();held.resolve();
    const retry=page.getByRole("button",{name:t("common.retry")}).first();await expect(retry).toBeVisible();stage="ready";await retry.click();
    await page.getByRole("button",{name:t("common.page.next"),exact:true}).click();await expect(page.getByText("Message 26",{exact:true})).toBeVisible();stage="denied";await page.reload();
    await expect(page.getByRole("heading",{name:t("common.denied.title.plain"),exact:true})).toBeVisible();await expect(page.getByRole("button",{name:t("bulletin.action.create"),exact:true})).toHaveCount(0);expect(screen.unexpected).toEqual([]);
  } finally {held.resolve();screen.release();}
});
