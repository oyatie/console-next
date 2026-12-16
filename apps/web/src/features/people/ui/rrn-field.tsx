// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { ID_TYPE, label } from "../../../lib/labels";
import { QueryState } from "../../../lib/react/query-state";
import type { ReadState } from "../../../lib/react/query-view";
import { Chip } from "../../../ui/chip";
import { KeyValue } from "../../../ui/key-value/key-value";
import { RrnEntry } from "./rrn-entry";
import { RrnValue } from "./rrn-value";
import s from "./rrn-field.module.css";

/** Both identity surfaces use the same first-entry state and field action. */
export function RrnField({ employeeId, employeeStatus, idType, who, q, readable = true, editable = true, correctable = false, children }: {
  employeeId: string; employeeStatus: components["schemas"]["Employee"]["status"]; idType?: string | null; who: string;
  q: ReadState<components["schemas"]["EmployeeRrnStatus"]>; readable?: boolean; editable?: boolean;
  /** The number on record can be corrected here (the identifiers page). */
  correctable?: boolean; children?: ReactNode;
}) {
  const live = readable && editable && !q.error && employeeStatus !== "EXITED";
  const value = q.data;
  return <div className={s.field}><KeyValue items={[{
    // The number is named by its kind: a foreign registration number is not a resident registration number.
    key: "rrn", label: idType && idType !== "NOT_ISSUED" ? label(ID_TYPE, idType as (typeof ID_TYPE.values)[number]) : t("empCard.f.rrn"),
    value: <>
      {readable ? (
        <QueryState q={q}>
          {status => (
            <>
              {status.recorded ? <RrnValue employeeId={employeeId} who={who} masked={status.masked ?? ""} /> : t("empCard.rrn.none")}
              {!status.recorded && idType === "NOT_ISSUED" && <> <Chip tone="warn">{label(ID_TYPE, "NOT_ISSUED")}</Chip></>}
            </>
          )}
        </QueryState>
      ) : t("people.field.restricted")}
      {" "}{children}
    </>,
    action: live && value?.can_record && !value.recorded ? <RrnEntry employeeId={employeeId} who={who} />
      : live && correctable && value?.can_correct && value.recorded ? <RrnEntry employeeId={employeeId} who={who} correct /> : undefined,
  }]} /></div>;
}
