// SPDX-License-Identifier: LicenseRef-Proprietary
import { useContext, type ReactNode } from "react";
import { QueryState } from "../../lib/react/query-state";
import { queryView, type ReadState } from "../../lib/react/query-view";
import { SheetReadContext } from "./read-context";
import { Sheet } from "./sheet";

/** A sheet's read waits, fails or is refused inside a sheet of that title; once answered, the sheet it feeds draws itself. */
export function ReadInSheet<T>({ q, title, onClose, own, children }: { q: ReadState<T>; title: string; onClose: () => void; own?: (code: string) => string | undefined; children: (data: T) => ReactNode }) {
  const view = queryView(q);
  const reads = useContext(SheetReadContext);
  const read = <QueryState q={q} layout="form" own={own}>{children}</QueryState>;
  // Sheet reads must not insert a page-sized placeholder beside the chart they cover.
  return q.data !== undefined && view !== "denied" && view !== "not-found" ? <SheetReadContext value={[...reads, q]}>{children(q.data)}</SheetReadContext>
    : <Sheet open title={title} onClose={onClose} consequence={null} actions={null}>{read}</Sheet>;
}
