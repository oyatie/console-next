// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect } from "@playwright/test";
import type { components } from "@console/api";
import { t } from "@console/i18n";
import { test } from "../locale-fixture";
import { screens } from "../states/registry";
import { AT, authz, id } from "./fixtures";
import { mockRoute } from "./route";
import { mockScreen } from "./screen";
import { routeReady } from "../flows";
import { openNav } from "../shell";

type S = components["schemas"];
const feed = "/api/v1/me/notifications", preferences = "/api/v1/me/notification-policies";
const grant: S["MeAuthzCapability"] = { feature: "served_notification_center", permission: "allow", org_wide: true, scoped: false, branch_scope: { kind: "all" } };
const notice: S["NotificationSummary"] = { id: id(812), recipient_user_id: authz.user_id, category: "Operations", kind: "info",
  text:"Dispatch has changed", link:{type:"screen", screen:"notices"}, unread:true,created_at:AT,read_at:null,resolved_at:null,muted:false };
for (const width of [390, 1440]) test(`notification read state and mute preferences persist at ${width}px`, async ({page})=>{
  await page.setViewportSize({width,height:900});
  const screen = await mockScreen(page,screens[0],"empty");
  // The center ships dark; this deployment has released it.
  await mockRoute(page,"get","/api/v1/release-toggles",{status:200,json:{enabled:["notification-center"]}});
  await mockRoute(page,"get","/api/v1/me/authz",{status:200,json:{...authz,capabilities:[grant]}});
  let item = {...notice};
  let policies:S["NotificationPolicySummary"][]=[];
  await mockRoute(page,"get","/api/v1/me/notifications/unread-count",()=>({status:200,json:{unread:item.unread && !item.muted ? 1:0}}));
  await mockRoute(page,"get","/api/v1/me/notifications/summary",()=>({status:200,json:{total_unread:1,muted_unread:0,by_category:[]}}));
  await mockRoute(page,"get","/api/v1/me/notifications/by-object",()=>({status:200,json:{items:[{link:item.link,total:1,unread:1,categories:[],latest:item,muted:false}],next_cursor:null}}));
  await mockRoute(page,"get",feed,req=>({status:200,json:{items:!item.unread&&new URL(req.url()).searchParams.get("unread")==="true"?[]:[item],next_cursor:null}}));
  await mockRoute(page,"get",preferences,()=>({status:200,json:{items:policies}}));
  await mockRoute(page,"put",preferences,req=>{
    expect(req.postDataJSON()).toEqual({scope:"category",category:item.category});expect(req.headers()["idempotency-key"]).toBeTruthy();
    const policy:S["NotificationPolicySummary"]={id:id(813),scope:"category", category:item.category,action:"mute",created_at:AT};
    policies=[policy];item={...item,muted:true};return {status:200,json:policy};
  });
  await mockRoute(page,"delete","/api/v1/me/notification-policies/{id}",()=>{policies=[];item={...item,muted:false};return {status:204};});
  await mockRoute(page,"post","/api/v1/me/notifications/{id}/read",()=>{item={...item,unread:false,read_at:AT};return {status:200,json:item};});
  await mockRoute(page,"post","/api/v1/me/notifications/{id}/unread",()=>{item={...item,unread:true,read_at:null};return {status:200,json:item};});
  await mockRoute(page,"post","/api/v1/me/notifications/read-all",()=>{item={...item,unread:false,read_at:AT};return {status:200,json:{marked:1}};});
  try {
    await page.goto(width === 1440 ? "/" : "/notifications");
    if (width === 1440) await page.getByRole("link", { name: t("notificationCenter.title"), exact: true }).first().click();
    await page.getByRole("button", {name:t("notificationCenter.sources")}).click();
    const sources=page.getByRole("dialog").last();
    await expect(sources.getByText(item.text,{exact:true})).toBeVisible();
    await sources.getByRole("button",{name:t("notificationCenter.close"),exact:true}).click();
    await page.getByText(item.text,{exact:true}).first().click();
    await page.getByRole("button",{name:t("notificationCenter.markRead"),exact:true}).click();
    await page.getByRole("button",{name:t("notificationCenter.markUnread"),exact:true}).click();
    await page.getByRole("button",{name:t("notificationCenter.policies"),exact:true}).last().click();
    let dialog=page.getByRole("dialog").last();
    await dialog.getByRole("button",{name:t("notificationCenter.muteCategory",{category:item.category})}).click();
    await expect(dialog.getByRole("button",{name:t("notificationCenter.unmute")})).toBeVisible();
    await page.reload();await page.getByRole("button",{name:t("notificationCenter.policies")}).first().click();
    dialog=page.getByRole("dialog").last();
    await dialog.getByRole("button",{name:t("notificationCenter.unmute")}).click();
    await expect(dialog.getByText(t("notificationCenter.noPolicies"))).toBeVisible();
    await dialog.getByRole("button", { name: t("notificationCenter.close"), exact: true }).click();
    await expect(dialog).toBeHidden();
    await page.getByRole("button",{name:t("notificationCenter.readAll"),exact:true}).first().click();
    await page.getByRole("dialog").last().getByRole("button",{name:t("notificationCenter.readAll"),exact:true}).click();
    await page.getByRole("checkbox",{name:t("notificationCenter.onlyUnread")}).check();
    await expect(page.getByText(t("notificationCenter.noUnread"))).toBeVisible();expect(screen.unexpected).toEqual([]);
  } finally {screen.release();}
});

for (const width of [390, 1440]) test(`an unreleased notification center has no menu entry and no page at ${width}px`, async ({ page }) => {
  await page.setViewportSize({ width, height: 900 });
  const screen = await mockScreen(page, screens[0], "empty");
  await mockRoute(page, "get", "/api/v1/me/authz", { status: 200, json: { ...authz, capabilities: [grant] } });
  try {
    await page.goto("/");
    await routeReady(page, "/");
    const nav = await openNav(page);
    await expect(nav.getByRole("link", { name: t("shell.link.approvals"), exact: true })).toHaveCount(1);
    await expect(page.getByRole("link", { name: t("notificationCenter.title"), exact: true })).toHaveCount(0);
    await page.goto("/notifications");
    await expect(page.getByRole("heading", { name: t("common.notFound.title"), exact: true })).toBeVisible();
    await expect(page.getByRole("heading", { name: t("notificationCenter.title"), exact: true })).toHaveCount(0);
    expect(screen.unexpected).toEqual([]);
  } finally { screen.release(); }
});
