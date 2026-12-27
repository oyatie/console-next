// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useState } from "react";
import { createPortal } from "react-dom";
import { FileSpreadsheet, Printer } from "lucide-react";
import { t, type MessageId } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { saveFile } from "../../../lib/download";
import { buildInviteUrl } from "../../../lib/pure/invite-link";
import { todayKst } from "../../../lib/pure/today";
import { xlsxBlob } from "../../../lib/sheet-write";
import { personName } from "../../../reference/person/present";
import { Button } from "../../../ui/button/button";
import { Dialog } from "../../../ui/dialog";
import { Muted } from "../../../ui/muted/muted";
import QrCode from "../../../ui/qr-code/qr-code";
import type { EmployeeLogins } from "../api";
import s from "./logins-issued.module.css";

type Issued = EmployeeLogins["issued"][number];
type LeftOut = EmployeeLogins["left_out"][number];

/** Names enough to find the people; the rest as a number. */
const NAMES = 10;
const namesOf = (people: { name?: string | null }[]) => {
  const names = people.slice(0, NAMES).map((p) => personName(p.name)).join(", ");
  return people.length > NAMES ? t("accounts.logins.names", { names, more: people.length - NAMES }) : names;
};
const REASONS = ["HAS_ACCESS", "STOPPED", "NOT_STARTED", "LEFT", "SIGNED_IN", "NOT_FOUND"] as const satisfies readonly LeftOut["reason"][];

/** The codes once, to print as slips or save as a sheet; and who got none, and why. */
export function IssuedCodes({ made, onDone }: { made: EmployeeLogins; onDone: () => void }) {
  const [printing, setPrinting] = useState(false);
  const { issued, left_out: leftOut } = made;
  const short = issued.filter((p) => !p.asks_birth_date);
  // The slips are in the document before the print window reads it, and leave it afterwards.
  useEffect(() => {
    if (!printing) return;
    const done = () => setPrinting(false);
    window.addEventListener("afterprint", done);
    window.print();
    return () => window.removeEventListener("afterprint", done);
  }, [printing]);
  const save = async () => {
    const head = [t("people.col.name"), t("people.col.number"), t("people.field.unit"), t("accounts.issued.signInId"), t("common.oneTimeCode"), t("accounts.logins.link"), t("accounts.logins.expires")];
    const rows = issued.map((p) => [personName(p.name), p.employee_number ?? "", p.org_unit ?? "", p.sign_in_id ?? "", p.otp, urlOf(p), fmtDateTime(p.expires_at)]);
    saveFile(await xlsxBlob(t("common.oneTimeCode"), [head, ...rows]), `${t("accounts.logins.file", { date: todayKst() })}.xlsx`);
  };
  return (
    <Dialog open title={t("accounts.logins.made", { count: issued.length })} onClose={onDone} dismissable={false}>
      <Muted>{t(issued.length > 0 ? "accounts.logins.once" : "accounts.logins.none")}</Muted>
      {short.length > 0 && <p className={s.line}>{t("accounts.logins.noBirth", { at: fmtDateTime(short[0]!.expires_at), names: namesOf(short) })}</p>}
      {REASONS.map((reason) => {
        const people = leftOut.filter((p) => p.reason === reason);
        return people.length > 0 && <p key={reason} className={s.line}>{t(`accounts.logins.left.${reason}` as MessageId, { count: people.length, names: namesOf(people) })}</p>;
      })}
      <div className="form__actions">
        {issued.length > 0 && (
          <>
            <Button variant="primary" onClick={() => setPrinting(true)}><Printer size={16} aria-hidden /> {t("accounts.logins.print")}</Button>
            <Button onClick={() => void save()}><FileSpreadsheet size={16} aria-hidden /> {t("accounts.logins.save")}</Button>
          </>
        )}
        <Button variant="ghost" onClick={onDone}>{t("uiSheet.close")}</Button>
      </div>
      {printing && createPortal(<Slips issued={issued} />, document.body)}
    </Dialog>
  );
}

const urlOf = (p: Issued) => buildInviteUrl(window.location.origin, p.otp, p.asks_birth_date);

/** One slip a person, to cut and hand out. It never carries the birth date: the slip alone must not open the pay slips. */
function Slips({ issued }: { issued: Issued[] }) {
  return (
    <div className={s.slips} data-print-only="">
      {issued.map((p) => (
        <section key={p.employee_id} className={s.slip}>
          <div>
            <strong>{personName(p.name)}</strong>
            {p.org_unit && <span>{p.org_unit}</span>}
            <span>{t("accounts.issued.signInId")} {p.sign_in_id}</span>
            <strong className={s.code}>{p.otp}</strong>
            <span>{t(p.asks_birth_date ? "accounts.logins.slip.howBirth" : "accounts.logins.slip.how", { host: window.location.host })}</span>
            <span>{t("common.expiresAt", { at: fmtDateTime(p.expires_at) })}</span>
          </div>
          <QrCode value={urlOf(p)} label={t("common.inviteQrLabel")} />
        </section>
      ))}
    </div>
  );
}
