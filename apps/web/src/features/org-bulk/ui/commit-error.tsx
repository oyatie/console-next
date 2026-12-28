// SPDX-License-Identifier: LicenseRef-Proprietary
import { ApiError } from "@console/api";
import { isMessageId, t } from "@console/i18n";
import { CommandError } from "../../../lib/react/command-error";
import { failureText } from "../../../lib/refusal";
import { RowsRefused } from "../api";
import s from "./bulk.module.css";

const own = (code: string) => {
  const id = `orgBulk.refusal.${code}`;
  return isMessageId(id) ? t(id) : undefined;
};
/** Why one head or code was not taken. */
export const whyRefused = (error: unknown) => (error instanceof ApiError && error.errors[0] ? own(error.errors[0].code) : undefined) ?? failureText(error, own);

/** What the server refused of a commit, by the name of the unit: `site` finds a new workplace's by its ref, `depts` are the department writes in order. */
export function CommitError({ error, site, depts }: { error: unknown; site: (ref: string) => string | undefined; depts: string[] }) {
  if (error == null) return null;
  if (!(error instanceof RowsRefused)) return <CommandError error={error} own={own} fieldLabel={(field) => depts[Number(/^ops\[(\d+)\]/.exec(field)?.[1])]} />;
  return (
    <div role="alert">
      <p className={s.danger}>{t("orgBulk.refused", { count: error.items.length })}</p>
      <ul className={s.refused}>
        {error.items.map((i) => <li key={i.index}>{t("orgBulk.refusedRow", { name: site(i.ref ?? "") ?? i.ref ?? "", message: i.error?.message ?? "" })}</li>)}
      </ul>
    </div>
  );
}
