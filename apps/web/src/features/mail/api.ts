// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, unwrap, type components } from "@console/api";
import { read } from "../../lib/query";

export type Account = components["schemas"]["MailAccountView"];
export type Settings = components["schemas"]["ConfigureMailAccountRequest"];
export const accountPath = "/api/v1/mail/account";
export const accountQuery = read(accountPath, async () => ({ account: await unwrap(api.GET(accountPath)) ?? null }));
export const saveAccount = (body: Settings) => unwrap(api.PUT(accountPath, { body }));
export const probe = () => unwrap(api.POST("/api/v1/mail/account/test"));
