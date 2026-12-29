// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import s from "./field-row.module.css";

/**
 * One line of a desktop form: the label in a left column, the control and what it says in the right, a rule under it.
 * Its child is a `Field` or `ChoiceField` (or one wrapped once), whose own label takes the column; `label` names a line
 * whose control is not a field.
 */
export function FieldRow({ label, className, held, beside, children }: {
  label?: ReactNode;
  className?: string;
  /** Marks the line for the caller's own rules, such as a sentence kept unseen until it is true. */
  held?: boolean;
  /** What a choice says or brings with it stands beside it, not under it: a line that comes or goes then moves nothing. */
  beside?: boolean;
  children: ReactNode;
}) {
  return (
    <div className={`${s.row}${className ? ` ${className}` : ""}`} data-held={held || undefined} data-beside={beside || undefined}>
      {label === undefined ? children : <div className={s.named}><div className={s.name}>{label}</div>{children}</div>}
    </div>
  );
}
