// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { PasskeyError } from "../../../lib/react/passkey-error";
import { Button } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { Card } from "../../../ui/card/card";
import { Field, TextInput } from "../../../ui/field/field";
import { createOwnRecord, onStaffList, ownRecordOffer } from "../api";
import { personLabel } from "../present";
import { useEmployeeLink } from "./use-employee-link";
import s from "./link-my-record.module.css";

/**
 * A decision refused because the account is linked to no person offers the link where the decision is. Once the staff
 * list holds anybody, finding one's own record there comes first: a second record of the same person has to be merged
 * later. The sole operator who is not an employee creates their own record, unplaced, so no payroll or attendance
 * roster takes them, and links to it in one command on a passkey. The server decides who is offered that: anyone else
 * is told why. The decision is then taken as usual.
 */
export function LinkMyRecord({ onLinked, collapsed = false }: { onLinked?: () => void; collapsed?: boolean }) {
  // Collapsed, it reads nothing until asked: a document that cannot be decided offers the link with one press.
  const [open, setOpen] = useState(!collapsed);
  return open ? <LinkMyRecordCard onLinked={onLinked} /> : <Button onClick={() => setOpen(true)}>{t("people.linkMine.title")}</Button>;
}

function LinkMyRecordCard({ onLinked }: { onLinked?: () => void }) {
  const offer = useQuery({ ...ownRecordOffer, retry: false });
  const { me } = useEmployeeLink();
  const [name, setName] = useState<string>();
  const shown = name ?? me.data?.display_name ?? "";
  const wanted = shown.trim().normalize("NFC");
  const list = useQuery({ ...onStaffList(), enabled: !!offer.data });
  const found = useQuery({ ...onStaffList(wanted), enabled: !!offer.data && !!wanted });
  const same = found.data?.items.filter(person => person.name.trim().normalize("NFC") === wanted) ?? [];
  const link = useCommand({
    run: (_: void, key: string) => createOwnRecord(shown.trim(), key),
    invalidates: ["/api/v1/users/me", "/api/v1/employees", "/api/v1/directory", "/api/v1/approvals", "/api/v1/attendance"],
    onSuccess: () => onLinked?.(),
    announce: () => t("people.account.ownLinked"),
  });
  // Once linked there is nothing to offer; before that, only the server's offer shows the form.
  if (me.data?.employee_id) return null;
  if (offer.error) return <PasskeyError error={offer.error} />;
  if (!offer.data || !me.data || list.isLoading || (name === undefined && found.isLoading)) return null;
  // A list that could not be read may hold people: only a known empty one leaves the registration alone.
  const listed = list.data?.total !== 0;
  return <Card title={t("people.linkMine.title")}>
    <div className="form">
      <Field label={t("people.linkMine.name")} required warning={same.length ? t("people.linkMine.same", { people: same.map(person => personLabel(person).text).join(", ") }) : undefined}>
        {control => <TextInput {...control} value={shown} onChange={event => setName(event.target.value)} disabled={link.isPending} autoComplete="name" />}
      </Field>
      <div className="row">
        {listed && (same.length === 1
          ? <Link to="/people/$id" params={{ id: same[0]!.id }} search={{ tab: "access" }} className={buttonClass("primary")}>{t("people.linkMine.find")}</Link>
          : <Link to="/people" search={same.length ? { ids: same.map(person => person.id).join(","), status: "all" } : {}} className={buttonClass("primary")}>{t("people.linkMine.find")}</Link>)}
        <Button className={s.register} variant={listed ? "secondary" : "primary"} disabled={link.isPending || !wanted || found.isLoading} onClick={() => link.mutate(undefined)}>
          {t("uiOverrideSheet.stepUp", { action: t("people.linkMine.create") })}
        </Button>
      </div>
      <PasskeyError error={link.error} />
    </div>
  </Card>;
}
