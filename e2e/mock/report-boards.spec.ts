// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, type Page } from "@playwright/test";
import type { components } from "@console/api";
import { fits, expectAxe } from "../a11y";
import { installFaultClock } from "../states/fault-clock";
import { screens } from "../states/registry";
import { AT, authz, failure, id } from "./fixtures";
import { mockScreen } from "./screen";
import { mockRoute } from "./route";

type S = components["schemas"];
const kpi = "/api/v1/kpi", diary = "/api/v1/reporting/work-diary";
async function mount(page: Page, features: string[]) {
  await page.addInitScript(() => localStorage.setItem("console.locale","en"));
  const screen = await mockScreen(page,screens[0],"populated");
  const capabilities: S["MeAuthzCapability"][] = features.map(feature => ({ feature, permission:"allow", org_wide:false, scoped:true, branch_scope:{kind:"all"} }));
  await mockRoute(page,"get","/api/v1/me/authz",{status:200,json:{...authz,capabilities}});
  return screen;
}
const company: S["KpiRollup"] = {
  scope:{kind:"company"},completed_count:3,approved_report_count:2,weighted_completed_points:8,average_response_seconds:null,
  average_completion_seconds:120,target_due_compliance_bps:7500,revisit_rate_bps:0,delay_rate_bps:2500,delay_reason_distribution:{weather:1},
  inspection_schedule_due_count:4,inspection_schedule_completed_count:3,inspection_plan_completion_bps:7500,p1_dispatch_count:0,p1_accepted_count:0,p1_acceptance_bps:null,
};
const report: S["KpiReport"] = {requested_scope:{kind:"company"},period:{start:AT,end:AT},
  rollups:[company,{...company,scope:{kind:"branch",id:id(2)},scope_display_name:"North branch",target_due_compliance_bps:6250}],
  unavailable_metrics:[{metric:"average_response_speed",source_domain:"dispatch",reason:"Response timestamps are unavailable"}]};
const record = (date: string): S["WorkDiaryDraft"] => ({id:id(1),date,updated_at:AT,status:"DRAFT",confirmed_at:null,confirmed_by:null,
  body:{previous_results:"Morning inspection",today_plans:"Handover",urgent_actions:[],source_notes:[{source_domain:"maintenance",reason:"Inspection log unavailable"}]}});

for (const width of [390,1440]) test(`read scoped KPI totals, missing sources and period boundaries at ${width}px`,async ({page}) => {
  const screen = await mount(page,["served_reporting_kpi"]);
  const periods:string[]=[];
  await mockRoute(page,"get",kpi,req => {
    const params = new URL(req.url()).searchParams;
    expect(params.get("scope")).toBe("company");
    const period=params.get("period")!; periods.push(period);
    const [start,end]=period.split(".."); return {status:200,json:{...report,period:{start:start+"T00:00:00Z",end:end+"T00:00:00Z"}}};
  });
  await page.setViewportSize({width,height:900});
  await page.goto(width === 1440 ? "/" : "/reports/kpi");
  if (width === 1440) await page.getByRole("link",{name:"KPI report",exact:true}).first().click();
  const branch=page.getByRole("rowheader",{name:"North branch"});
  await branch.focus(); await page.keyboard.press("Enter");
  await expect(page.getByText("62.5%",{exact:true})).toBeVisible();
  await expect(page.getByText("dispatch · Response timestamps are unavailable")).toBeVisible();
  const start=page.getByRole("textbox",{name:/Start date/});
  const end=page.getByRole("textbox",{name:/End date/});
  await start.fill("2026-05-06"); await start.press("Tab"); await end.fill("2026-05-05"); await end.press("Tab");
  await expect(page.getByRole("button",{name:"Apply period"})).toBeDisabled();
  await end.fill("2026-06-01"); await end.press("Tab");
  await page.getByRole("button",{name:"Apply period"}).click();
  await expect.poll(() => periods.at(-1)).toBe("2026-05-06..2026-06-01");
  await expect(page.getByText(/2026-05-06.+2026-06-01/)).toBeVisible();
  await fits(page,"scoped KPI report"); await expectAxe(page,"scoped KPI report");
  expect(screen.unexpected).toEqual([]); screen.release();
});

for (const width of [390,1440]) test(`edit dated diary content and confirm its reviewed revision at ${width}px`,async ({page}) => {
  const screen=await mount(page,["served_work_diary"]);
  let row: S["WorkDiaryDraft"] | undefined;
  let writes=0, savedKey="";
  const lost = width === 390;
  await mockRoute(page,"get","/api/v1/requests/{key}",req => {
    expect(new URL(req.url()).pathname.split("/").pop()).toBe(savedKey);
    return {status:200,json:{id:id(9),idempotency_key:savedKey,command:"work_diary.update",state:"APPLIED" as const,deadline:null,inputs_masked:{},result:null,touched:[],refusal_code:null,created_at:AT,settled_at:AT,masked:false}};
  });
  await mockRoute(page,"get",diary,req => { const date=new URL(req.url()).searchParams.get("date")!;
    if(row?.date!==date) row=record(date);
    return {status:200,json:row};
  });
  await mockRoute(page,"put",diary,req => {
    const params=new URL(req.url()).searchParams;
    expect(params.get("date")).toBe(row!.date); expect(params.get("expected_updated_at")).toBe(row!.updated_at);
    expect(req.headers()["idempotency-key"]).toBeTruthy();
    savedKey = req.headers()["idempotency-key"]!;
    const body=req.postDataJSON().body;
    expect(body).toMatchObject({previous_results:"Morning inspection",today_plans:"Check hoist",urgent_actions:[{site_name:"North",diagnosis:"Overheating"}],source_notes:row!.body.source_notes});
    row={...row!,body,updated_at:"2026-11-22T10:02:01Z"};writes++;
    return lost ? {status:409,json:failure("command_applied")} : {status:200,json:row};
  });
  await mockRoute(page,"post","/api/v1/reporting/work-diary/confirm",req => {
    expect(new URL(req.url()).searchParams.get("expected_updated_at")).toBe(row!.updated_at);expect(req.headers()["idempotency-key"]).toBeTruthy();
    row={...row!,status:"CONFIRMED",updated_at:"2026-11-22T10:03:01Z",confirmed_at:"2026-11-22T10:03:01Z",confirmed_by:id(5)};writes++;
    return {status:200,json:row};
  });
  await page.setViewportSize({width,height:900});await page.goto(width === 1440 ? "/" : "/reports/work-diary");
  if (width === 1440) await page.getByRole("link",{name:"Work diary",exact:true}).first().click();
  const date=page.getByRole("textbox",{name:"Work date"});
  await date.fill("2026-11-22"); await date.press("Tab");
  await expect.poll(()=>row?.date).toBe("2026-11-22");
  await expect(page.getByText("Inspection log unavailable")).toBeVisible();
  await page.getByRole("button",{name:"Edit work diary"}).click(); const dialog=page.getByRole("dialog");
  await dialog.getByRole("textbox",{name:"Today’s plans"}).fill("Check hoist");
  await dialog.getByRole("button",{name:"Add action"}).click();
  await dialog.getByRole("textbox",{name:/^Site/}).fill("North");
  await dialog.getByRole("textbox",{name:"Diagnosis"}).fill("Overheating");
  await dialog.getByRole("button",{name:/^save$/i}).click();
  if (lost) await dialog.getByRole("button",{name:"Check whether it was recorded"}).click();
  await expect(dialog).toHaveCount(0);
  await expect(page.getByText("Check hoist",{exact:true})).toBeVisible();
  await page.getByRole("button",{name:"Confirm work diary"}).click();
  await expect(dialog.getByText("Confirm this revision for 2026-11-22?")).toBeVisible();
  await dialog.getByRole("button",{name:"Confirm work diary"}).click(); await expect(dialog).toHaveCount(0);
  await expect(page.getByText("Confirmed",{exact:true})).toBeVisible();
  await expect(page.getByRole("button",{name:"Edit work diary"})).toHaveCount(0);
  expect(writes).toBe(2);await fits(page,"confirmed work diary");await expectAxe(page,"confirmed work diary");
  expect(screen.unexpected).toEqual([]);screen.release();
});
test("empty, failed and refused KPI reads never invent a total",async({page})=>{
  const screen=await mount(page,["served_reporting_kpi"]);
  await mockRoute(page,"get",kpi,{status:200,json:{...report,rollups:[],unavailable_metrics:[]}});
  await page.goto("/reports/kpi");await expect(page.getByText("No work was recorded for this period.")).toBeVisible();
  await mockRoute(page,"get",kpi,{status:403,json:failure("forbidden")});
  // The absences below hold before the reloaded page has read anything; the refusal must land before the fault clock starts.
  const refused=page.waitForResponse(res=>new URL(res.url()).pathname===kpi&&res.status()===403);
  await page.reload();await refused;
  await expect(page.getByRole("rowheader",{name:"North branch"})).toHaveCount(0);
  await expect(page.getByText("No work was recorded for this period.")).toHaveCount(0);
  await installFaultClock(page,req=>new URL(req.url()).pathname===kpi);
  await mockRoute(page,"get",kpi,{status:503,json:failure("service_unavailable")});await page.reload();
  await expect(page.getByRole("button",{name:/reload|retry|try again/i}).first()).toBeVisible();
  await expect(page.getByRole("textbox",{name:/Start date/})).toBeVisible();
  expect(screen.unexpected).toEqual([]);screen.release();
});
test("independent access gates suppress both unauthorized data reads",async({page})=>{
 const screen=await mount(page,[]);let reads=0;page.on("request",req=>{if([diary,kpi].includes(new URL(req.url()).pathname))reads++;});
 for(const [path,why] of [["/reports/kpi","KPI reporting access is required."],["/reports/work-diary","Daily plan review access is required."]] as const) {
   await page.goto(path);await expect(page.getByText(why,{exact:true}).first()).toBeVisible();
 }
 expect(reads).toBe(0);expect(screen.unexpected).toEqual([]);screen.release();
});
test("a stale diary edit preserves the operator’s input and reopens the latest revision",async({page})=>{
  const screen=await mount(page,["served_work_diary"]);let latest=false, reads=0;
  await mockRoute(page,"get",diary,req=>{
    reads++; const row=record(new URL(req.url()).searchParams.get("date")!);
    if(latest) {row.body.today_plans="Other operator’s plan";row.updated_at="2026-12-01T10:11:12Z";}
    return {status:200,json:row};
  });
  await mockRoute(page,"put",diary,req=>{
    expect(new URL(req.url()).searchParams.get("expected_updated_at")).toBe(AT);
    latest=true;return {status:409,json:failure("conflict")};
  });
  await page.goto("/reports/work-diary");
  const edit=page.getByRole("button",{name:"Edit work diary"});await edit.click();
  const dialog=page.getByRole("dialog"), plans=dialog.getByRole("textbox",{name:"Today’s plans"});
  await plans.fill("Local review");await dialog.getByRole("button",{name:/^save$/i}).click();
  await expect.poll(()=>reads).toBeGreaterThan(1);await expect(plans).toHaveValue("Local review");
  await dialog.getByRole("button",{name:"Close",exact:true}).click();await page.keyboard.press("Escape");await expect(dialog).toHaveCount(0);await edit.click();
  await expect(plans).toHaveValue("Other operator’s plan");expect(screen.unexpected).toEqual([]);screen.release();
});
