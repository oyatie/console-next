// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import type { components } from "@console/api";
import { expectAxe, fits } from "../a11y";
import { openAppLink } from "../shell";
import { screens } from "../states/registry";
import { authz, id } from "./fixtures";
import { mockScreen } from "./screen";
import { mockRoute } from "./route";

type S = components["schemas"];
const path = "/api/v1/mail/account";
const account: S["MailAccountView"] = {
  id: id(291), display_name: "Head office", email_address: "office@example.test", from_name: "Office",
  imap_host: "in.example.test", imap_port: 993, imap_security: "SSL_TLS", imap_username: "office",
  smtp_host: "out.example.test", smtp_port: 465, smtp_security: "SSL_TLS", smtp_username: "office",
  has_imap_password: true, has_smtp_password: true, status: "ACTIVE",
};
for (const width of [390, 1440]) test(`an authorized operator rotates a mailbox connection at ${width}px`, async ({page}) => {
  await page.setViewportSize({width,height:920});
  await page.addInitScript(() => localStorage.setItem("console.locale","en"));
  const screen = await mockScreen(page,screens[0],"empty");
  const grant: S["MeAuthzCapability"] = { feature:"served_mail_settings", permission:"allow", org_wide:true, scoped:false, branch_scope:{kind:"all"} };
  await mockRoute(page,"get","/api/v1/me/authz",{status:200,json:{...authz,capabilities:[grant]}});
  let value = {...account}, probes = 0;
  await mockRoute(page,"get",path,() => ({status:200,json:value}));
  await mockRoute(page,"put",path,req => {
    const update = req.postDataJSON() as S["ConfigureMailAccountRequest"];
    expect(update.imap_password).toBeUndefined();
    expect(update.smtp_password).toBe("test-only-rotated");
    expect(update.smtp_host).toBe("new.example.test");
    value = {...value,smtp_host:update.smtp_host}; return {status:200,json:value};
  });
  await mockRoute(page,"post","/api/v1/mail/account/test",() => ({status:200,json:++probes===1 ? {ok:false,error_code:"MAIL_SMTP_UNAVAILABLE"} : {ok:true}}));
  try {
    await page.goto(width === 1440 ? "/" : "/settings/mail");
    if (width === 1440) await openAppLink(page, "Mail settings");
    const out = page.getByRole("group",{name:"Outgoing mail (SMTP)"});
    await expect(out.getByLabel("Password")).toHaveValue("");
    await out.getByLabel("Server hostname").fill("new.example.test");
    await page.getByRole("button",{name:"Save mail settings"}).click();
    const missing = page.getByRole("alert").getByRole("link",{name:/Password/});
    await missing.click();
    await expect(out.getByLabel("Password")).toBeFocused();
    await out.getByLabel("Password").fill("test-only-rotated");
    await page.getByRole("button",{name:"Save mail settings"}).click();
    await expect(page.getByText("Mail settings saved.")).toBeVisible();
    await expect(out.getByLabel("Password")).toHaveValue("");
    await page.reload();
    await expect(out.getByLabel("Server hostname")).toHaveValue("new.example.test");
    await page.getByRole("button",{name:"Test saved connections"}).click();
    await expect(page.getByText(/MAIL_SMTP_UNAVAILABLE/)).toBeVisible();
    await page.getByRole("button",{name:"Test saved connections"}).click();
    await expect(page.getByText("The saved mailbox connections passed.")).toBeVisible();
    await fits(page,"mail settings"); await expectAxe(page,"mail settings");
    expect(screen.unexpected).toEqual([]);
  } finally { screen.release(); }
});

test("first-time setup stores both credentials once and clears them", async ({page}) => {
  await page.addInitScript(() => localStorage.setItem("console.locale","en"));
  const screen = await mockScreen(page,screens[0],"empty");
  const grant: S["MeAuthzCapability"] = {feature:"served_mail_settings",permission:"allow",org_wide:true,scoped:false,branch_scope:{kind:"all"}};
  await mockRoute(page,"get","/api/v1/me/authz",{status:200,json:{...authz,capabilities:[grant]}});
  let saved = false;
  await mockRoute(page,"get",path,()=> saved ? {status:200,json:account} : {status:204});
  await mockRoute(page,"put",path,req=>{
    const body=req.postDataJSON() as S["ConfigureMailAccountRequest"];
    expect(body.imap_password).toBe("test-only-incoming");expect(body.smtp_password).toBe("test-only-outgoing");
    saved=true;return {status:200,json:account};
  });
  try {
    await page.goto("/settings/mail");
    await expect(page.getByRole("button",{name:"Test saved connections"})).toBeDisabled();
    await page.getByLabel("Account name").fill(account.display_name);
    await page.getByLabel("Email address").fill(account.email_address);
    await page.getByLabel("Sender name").fill("Office");
    for (const [key,label,secret] of [["imap","Incoming mail (IMAP)","test-only-incoming"],["smtp","Outgoing mail (SMTP)","test-only-outgoing"]] as const) {
      const group=page.getByRole("group",{name:label});
      await group.getByLabel("Server hostname").fill(account[`${key}_host`]);
      await group.getByLabel("Username").fill(account[`${key}_username`]);
      await group.getByLabel("Password").fill(secret);
    }
    await page.getByRole("button",{name:"Save mail settings"}).click();
    await expect(page.getByText("Mail settings saved.")).toBeVisible();
    await expect(page.getByRole("button",{name:"Test saved connections"})).toBeEnabled();
    await expect(page.getByLabel("Password").first()).toHaveValue("");
    await expect(page.getByLabel("Password").last()).toHaveValue("");
    expect(screen.unexpected).toEqual([]);
  } finally {screen.release();}
});
test("mail configuration remains private when the managing capability is absent", async ({page})=>{
  const screen=await mockScreen(page,screens[0],"empty");
  let reads=0;
  await mockRoute(page,"get","/api/v1/me/authz",{status:200,json:{...authz,capabilities:[]}});
  await mockRoute(page,"get",path,()=>{reads++;return {status:403,json:{error:{code:"forbidden",message:"Access denied"}}};});
  try {
    await page.goto("/settings/mail");
    await expect(page.getByRole("main")).toBeVisible();
    await expect(page.getByRole("group",{name:"Corporate mailbox"})).toHaveCount(0);
    expect(reads).toBe(0);
  } finally {screen.release();}
});
