// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { authzQuery } from "../../../reference/authz/api";
import { Button } from "../../../ui/button/button";
import { FormPattern } from "../../../ui/patterns/form";
import { Receipt } from "../../../ui/receipt/receipt";
import { blank, send, type Intake } from "../api";
import { RequestFields } from "./fields";

export function CustomerRequest() {
  const authz = useQuery(authzQuery);
  const [draft, set] = useState(blank),
    [done, complete] = useState(false);
  const save = useCommand({
    run: (body: Intake, key) => send({ kind: "intake", body }, key),
    onSuccess: () => {
      set(blank);
      complete(true);
    },
  });
  const ready =
    !!draft.title.trim() &&
    !!draft.body.trim() &&
    !!draft.requester_name.trim() &&
    !!draft.requester_contact.trim();
  return (
    <FormPattern
      q={authz}
      head={{ title: t("desk.intake"), titleId: "support-request" }}
      sections={
        done ? (
          <Receipt
            state="applied"
            message={t("desk.received")}
            onDismiss={() => {
              save.reset();
              complete(false);
            }}
          />
        ) : (
          <RequestFields value={draft} set={set} contact busy={save.isPending} />
        )
      }
      notice={<CommandError error={save.error} />}
      actions={
        done ? (
          <Button
            onClick={() => {
              save.reset();
              complete(false);
            }}
          >
            {t("desk.another")}
          </Button>
        ) : (
          <Button type="submit" variant="primary" disabled={!ready || save.isPending}>
            {t("desk.send")}
          </Button>
        )
      }
      onSubmit={() => {
        if (ready && !save.isPending && !done) save.mutate(draft);
      }}
    />
  );
}
