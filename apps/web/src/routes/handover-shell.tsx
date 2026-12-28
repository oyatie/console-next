// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { opsHoldersQuery } from "../features/account/api";
import { OpsDesignate } from "../features/account/ui/ops-designate";
import { QueryState } from "../lib/react/query-state";
import { LogoutButton } from "../shell/frame/controls";
import { Card } from "../ui/card/card";
import s from "./handover-shell.module.css";

/** The last holder of the ops account after the last working day: names the next one, and nothing else is open. */
export function HandoverShell() {
  const ops = useQuery(opsHoldersQuery);
  const [named, setNamed] = useState("");
  return (
    <div className={s.root}>
      <header className={s.bar}><LogoutButton /></header>
      <main className={s.main}>
        <Card title={t("account.opsSecurity.designateTitle")} titleId="ops-handover">
          <div className={s.pad}>
            <p role="status">{named ? t("accounts.ops.handover.done", { name: named }) : t("accounts.ops.handover")}</p>
            {!named && <QueryState q={ops} compact>{(data) => <OpsDesignate handover candidates={data.candidates ?? []} onDone={setNamed} />}</QueryState>}
          </div>
        </Card>
      </main>
    </div>
  );
}
