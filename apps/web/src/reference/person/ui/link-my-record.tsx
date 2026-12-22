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
import { createOwnRecord, ownRecordOffer } from "../api";
import { useEmployeeLink } from "./use-employee-link";

/**
 * A decision refused because the account is linked to no person offers the link where the decision is. Someone on the
 * roster finds their own record; the sole operator who is not an employee creates their own record, unplaced, so no
 * payroll or attendance roster takes them, and links to it in one command on a passkey. The server decides who is
 * offered that: anyone else is told why. The decision is then taken as usual.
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
  const link = useCommand({
    run: (_: void, key: string) => createOwnRecord(shown.trim(), key),
    invalidates: ["/api/v1/users/me", "/api/v1/employees", "/api/v1/directory", "/api/v1/approvals", "/api/v1/attendance"],
    onSuccess: () => onLinked?.(),
    announce: () => t("people.account.ownLinked"),
  });
  // Once linked there is nothing to offer; before that, only the server's offer shows the form.
  if (me.data?.employee_id) return null;
  if (offer.error) return <PasskeyError error={offer.error} />;
  if (!offer.data || !me.data) return null;
  return <Card title={t("people.linkMine.title")}>
    <div className="form">
      <Field label={t("people.linkMine.name")} required>
        {control => <TextInput {...control} value={shown} onChange={event => setName(event.target.value)} disabled={link.isPending} autoComplete="name" />}
      </Field>
      <div className="row">
        <Button variant="primary" disabled={link.isPending || !shown.trim()} onClick={() => link.mutate(undefined)}>
          {t("uiOverrideSheet.stepUp", { action: t("people.linkMine.create") })}
        </Button>
        <Link to="/people" search={{}} className={buttonClass("secondary")}>{t("people.linkMine.find")}</Link>
      </div>
      <PasskeyError error={link.error} />
    </div>
  </Card>;
}
