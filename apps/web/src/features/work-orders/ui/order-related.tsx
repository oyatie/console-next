// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { fmtDateTime, fmtKrw } from "@console/i18n/format";
import { Button } from "../../../ui/button/button";
import { QueryState } from "../../../lib/react/query-state";
import { flowQuery, settlementQuery, type Order } from "../api/queries";
import { code } from "../present";
export function Flow({ id }: { id: string }) {
  const [cursor, page] = useState<string>();
  const query = useQuery(flowQuery(id, cursor));
  return (
    <QueryState q={query}>
      {(r) => (
        <>
          {!r.items.length && <p>{t("workOps.empty")}</p>}
          <ol>
            {r.items.map((x) => (
              <li key={x.run_id}>
                {code(x.trigger_type)} · {code(x.status)} · {fmtDateTime(x.started_at)} · {x.run_id}
              </li>
            ))}
          </ol>
          {cursor && <Button onClick={() => page(undefined)}>{t("workOps.earlier")}</Button>}
          {r.next_before && <Button onClick={() => page(r.next_before)}>{t("workOps.more")}</Button>}
        </>
      )}
    </QueryState>
  );
}
export function Costs({ row }: { row: Order }) {
  const q = useQuery({ ...settlementQuery(row.id), enabled: !!row.settlement });
  return (
    <>
      <h2>{t("workOps.settlement")}</h2>
      {row.settlement ? (
        <QueryState q={q}>
          {(s) => (
            <>
              <p>
                {code(s.status)} · {fmtKrw(String(s.total_amount_krw))} {s.voucher_ref} {s.note}
              </p>
              <ul>
                {s.lines.map((x) => (
                  <li key={x.id}>
                    {code(x.kind)} · {x.label} · {fmtKrw(String(x.amount_krw))} {x.source_ref}
                  </li>
                ))}
              </ul>
            </>
          )}
        </QueryState>
      ) : (
        <p>{t("workOps.empty")}</p>
      )}
    </>
  );
}
