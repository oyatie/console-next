// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { meQuery } from "../../account/api";
import { todayKst } from "../../../lib/pure/today";
import { useCommand } from "../../../lib/react/command";
import { PasskeyError } from "../../../lib/react/passkey-error";
import { Button } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { Card } from "../../../ui/card/card";
import { Field, TextInput } from "../../../ui/field/field";
import { createEmployee } from "../api";
import { bindOwnAccount } from "../api/self-binding";

/**
 * A decision refused because the account is linked to no person offers the link where the decision is. Someone on the
 * roster finds their own record; an administrator who is not an employee records themselves, unplaced, so no payroll or
 * attendance roster takes them, and links to that record with a passkey. The decision is then taken as usual.
 */
export function LinkMyRecord({ onLinked, collapsed = false }: { onLinked?: () => void; collapsed?: boolean }) {
  // Collapsed, it reads nothing until asked: a document that cannot be decided offers the link with one press.
  const [open, setOpen] = useState(!collapsed);
  return open ? <LinkMyRecordCard onLinked={onLinked} /> : <Button onClick={() => setOpen(true)}>{t("people.linkMine.title")}</Button>;
}

function LinkMyRecordCard({ onLinked }: { onLinked?: () => void }) {
  const me = useQuery(meQuery);
  const [name, setName] = useState<string>();
  const shown = name ?? me.data?.display_name ?? "";
  const link = useCommand({
    run: async (_: void, key: string) => {
      const person = await createEmployee({ name: shown.trim(), hire_date: todayKst(), idempotency_key: key });
      return bindOwnAccount(person.employee.id, shown.trim());
    },
    invalidates: ["/api/v1/users/me", "/api/v1/employees", "/api/v1/directory", "/api/v1/approvals", "/api/v1/attendance"],
    onSuccess: () => onLinked?.(),
    announce: () => t("people.account.ownLinked"),
  });
  // Shown once the account is known to be linked to nobody.
  if (!me.data || me.data.employee_id) return null;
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
