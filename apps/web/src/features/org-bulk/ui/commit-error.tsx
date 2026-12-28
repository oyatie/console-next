// SPDX-License-Identifier: LicenseRef-Proprietary
import { ApiError } from "@console/api";
import { isMessageId, t } from "@console/i18n";
import { CommandError } from "../../../lib/react/command-error";
import { failureText } from "../../../lib/refusal";
import { Banner } from "../../../ui/banner/banner";
import { RowsRefused, SitesRefused, type Committed } from "../api";
import s from "./bulk.module.css";

const own = (code: string) => {
  const id = `orgBulk.refusal.${code}`;
  return isMessageId(id) ? t(id) : undefined;
};
const whyRefused = (error: unknown) => (error instanceof ApiError && error.errors[0] ? own(error.errors[0].code) : undefined) ?? failureText(error, own);

/** The workplaces' heads and codes the server did not take, each with its reason. */
export const Unwritten = ({ writes, live }: { writes: NonNullable<Committed["unwritten"]>; live?: "assertive" }) =>
  writes.map((w) => (
    <Banner key={`${w.id}:${w.field}`} tone="warn" live={live} title={t("orgBulk.import.unwritten", { name: w.name, field: w.field })}>{whyRefused(w.error)}</Banner>
  ));

/**
 * What the server refused of a commit, by the name of the unit as it was sent: `site` finds a new workplace's by its ref,
 * `depts` are the department writes in order.
 */
export function CommitError({ error, site, depts }: { error: unknown; site: (ref: string) => string | undefined; depts: string[] }) {
  if (error == null) return null;
  if (error instanceof SitesRefused) return <Unwritten writes={error.writes} live="assertive" />;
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
