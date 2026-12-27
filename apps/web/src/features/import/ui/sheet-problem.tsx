// SPDX-License-Identifier: LicenseRef-Proprietary
import { Fragment } from "react";
import { t } from "@console/i18n";
import { Button } from "../../../ui/button/button";
import type { ImportSheet } from "../domain/contract";
import { columnName } from "../domain/left-out";
import { problemColumns, type Draft, type DraftProblem } from "../domain/mapping";
import { fieldLabel } from "../present";

/** Why a sheet cannot be sent as it stands, with the columns it is about. `onColumns` makes them lead there, or the words where no column is meant. */
export function SheetProblem({ s, d, problem, onColumns }: { s: ImportSheet; d: Draft; problem: DraftProblem; onColumns?: (sheet: string, column?: string) => void }) {
  const about = problemColumns(d, problem);
  const text = t(`importSheet.map.problem.${problem}`, { field: fieldLabel(about[0]?.target ?? "name"), count: about.length });
  if (about.length === 0) return onColumns ? <Button variant="link" onClick={() => onColumns(s.name)}>{text}</Button> : text;
  return <>{text}: {about.map(({ column }, i) => {
    const name = columnName(s, d, column);
    return <Fragment key={column}>{i > 0 && ", "}{onColumns
      ? <Button variant="link" onClick={() => onColumns(s.name, column)}>{name}</Button>
      : name}</Fragment>;
  })}</>;
}
