// SPDX-License-Identifier: LicenseRef-Proprietary
import { Suspense, useEffect, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { Link } from "@tanstack/react-router";
import { Printer } from "lucide-react";
import { t } from "@console/i18n";
import { fmtDate, fmtDateTime } from "@console/i18n/format";
import { buildInviteUrl } from "../../../lib/pure/invite-link";
import { fetched } from "../../../lib/react/fetched";
import { personName } from "../../../reference/person/present";
import { Button } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { Dialog } from "../../../ui/dialog";
import { KeyValue } from "../../../ui/key-value/key-value";
import { Muted } from "../../../ui/muted/muted";
import { Paper } from "../../../ui/paper/paper";
import { Table } from "../../../ui/table";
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
const REASONS = ["HAS_CODE", "HAS_ACCESS", "STOPPED", "NOT_STARTED", "LEFT", "NOT_FOUND"] as const satisfies readonly LeftOut["reason"][];
/** Nothing to do person by person, so their number is enough. */
const COUNTED = new Set<LeftOut["reason"]>(["HAS_CODE", "NOT_FOUND"]);

const QrCode = fetched(() => import("../../../ui/qr-code/qr-code").then((m) => m.default));
// Before there is a code to lose: the slips are drawn whole in the frame that opens the print window.
void QrCode.fetch();

/** The codes once, to print as slips; who got none and why; and who signed in when, to notice somebody else's sign-in. */
export function IssuedCodes({ made, refusal, renewing, onRenew, onDone }: {
  made: EmployeeLogins;
  refusal: ReactNode;
  renewing: boolean;
  /** New codes for these people, whose slips end. */
  onRenew: (employees: readonly string[]) => void;
  onDone: () => void;
}) {
  const [printing, setPrinting] = useState(false);
  const { issued, left_out: leftOut } = made;
  const short = issued.filter((p) => !p.asks_birth_date);
  const signedIn = leftOut.filter((p) => p.reason === "SIGNED_IN");
  // The slips are in the document before the print window reads it, and leave it afterwards.
  useEffect(() => {
    if (!printing) return;
    const done = () => setPrinting(false);
    window.addEventListener("afterprint", done);
    window.print();
    return () => window.removeEventListener("afterprint", done);
  }, [printing]);
  return (
    <Dialog open title={t("accounts.logins.made", { count: issued.length })} onClose={onDone} dismissable={false}>
      <Muted>{t(issued.length > 0 ? "accounts.logins.once" : "accounts.logins.none")}</Muted>
      {refusal}
      {(short.length > 0 || leftOut.length > signedIn.length) && (
        <KeyValue items={[
          // The day after the code, or after the first working day of somebody who has not started.
          ...[...new Set(short.map((p) => fmtDateTime(p.expires_at)))].map((at) => ({ key: at, label: t("accounts.logins.noBirth", { at }), value: namesOf(short.filter((p) => fmtDateTime(p.expires_at) === at)) })),
          ...REASONS.flatMap((reason) => {
            const people = leftOut.filter((p) => p.reason === reason);
            return people.length > 0 ? [{
              key: reason, label: t(`accounts.logins.left.${reason}`),
              value: COUNTED.has(reason) ? t("common.headcount", { count: people.length }) : namesOf(people),
              action: reason === "HAS_CODE" ? <Button size="sm" disabled={renewing} onClick={() => onRenew(people.map((p) => p.employee_id))}>{t("accounts.logins.renew", { count: people.length })}</Button> : undefined,
            }] : [];
          }),
        ]} />
      )}
      {signedIn.length > 0 && (
        <details>
          <summary>{t("accounts.logins.left.SIGNED_IN")} {t("common.headcount", { count: signedIn.length })}</summary>
          <Table label={t("accounts.logins.left.SIGNED_IN")} rows={signedIn} rowId={(p) => p.employee_id} columns={[
            { header: t("people.col.name"), cell: (p) => [personName(p.name), p.employee_number].filter(Boolean).join(" · ") },
            { header: t("accounts.logins.firstSignIn"), fit: true, cell: (p) => <time className="num" dateTime={p.signed_in_at ?? undefined}>{fmtDateTime(p.signed_in_at)}</time> },
            // In a tab of its own: the codes on this screen are not shown again.
            { header: "", fit: true, card: "action", cell: (p) => <Link to="/people" search={{ view: "accounts", sel: p.account_id ?? undefined }} target="_blank" rel="noopener noreferrer" className={buttonClass("ghost")}>{t("accounts.logins.account")}</Link> },
          ]} />
        </details>
      )}
      <div className="form__actions">
        {issued.length > 0 && <Button variant="primary" onClick={() => void QrCode.fetch().then(() => setPrinting(true))}><Printer size={16} aria-hidden /> {t("accounts.logins.print")}</Button>}
        <Button variant="ghost" onClick={onDone}>{t("uiSheet.close")}</Button>
      </div>
      {printing && createPortal(<Suspense fallback={null}><Slips issued={issued} /></Suspense>, document.body)}
    </Dialog>
  );
}

const urlOf = (p: Issued) => buildInviteUrl(window.location.origin, p.otp, p.asks_birth_date);

/** The slips of one team at one workplace, which go to one leader. */
const teamOf = (p: Issued) => [p.workplace, p.org_unit].filter(Boolean).join(" · ");

/** One slip a person, to cut and hand out, a pile for each team. It never carries the birth date: the slip alone must not open the pay slips. */
function Slips({ issued }: { issued: Issued[] }) {
  return (
    <div className={s.slips} data-print-only="">
      {[...new Set(issued.map(teamOf))].sort((a, b) => Number(!a) - Number(!b) || a.localeCompare(b)).map((team) => [team, issued.filter((p) => teamOf(p) === team)] as const).map(([team, people]) => (
        <section key={team}>
          <h2 className="panel__title">{[team, t("common.headcount", { count: people.length })].filter(Boolean).join(" · ")}</h2>
          {people.map((p) => (
            <Paper key={p.employee_id} label={personName(p.name)}>
              <div className={s.slip}>
                <div>
                  <strong>{[personName(p.name), p.org_unit].filter(Boolean).join(" · ")}</strong>
                  <KeyValue density="dense" items={[
                    { key: "id", label: t("accounts.issued.signInId"), value: p.sign_in_id },
                    { key: "code", label: t("common.oneTimeCode"), value: <strong className="code">{p.otp}</strong> },
                    ...(p.starts_at ? [{ key: "starts", label: t("accounts.logins.starts"), value: fmtDate(p.starts_at) }] : []),
                    { key: "expires", label: t("accounts.logins.expires"), value: t("accounts.logins.until", { at: fmtDateTime(p.expires_at) }) },
                  ]} />
                  <div>{t(p.asks_birth_date ? "accounts.logins.slip.howBirth" : "accounts.logins.slip.how", { host: window.location.host })}</div>
                </div>
                <QrCode value={urlOf(p)} label={t("common.inviteQrLabel")} />
              </div>
            </Paper>
          ))}
        </section>
      ))}
    </div>
  );
}
