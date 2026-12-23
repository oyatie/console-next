// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useRef } from "react";
import { useQuery } from "@tanstack/react-query";
import { useNavigate, useSearch } from "@tanstack/react-router";
import { queryView } from "../../../lib/react/query-view";
import { myPayslipDetailQuery, myPayslipsListQuery, type InboxDocSummary } from "../api";
import { findDocForMonth, parsePayslipPayload, payslipMonth, selectPayslipDoc } from "../domain/payslip";
import { printPayslip } from "./payslip-print";

export type PayslipState = ReturnType<typeof usePayslip>;

/** What both layouts show: my payslips, the one the address picks, and its breakdown. */
export function usePayslip() {
  const search = useSearch({ strict: false }) as { doc?: string; month?: string };
  const navigate = useNavigate();
  const printCleanupRef = useRef<(() => void) | null>(null);
  /** The payslip whose PDF waits for its breakdown. */
  const waitingRef = useRef<string | null>(null);

  useEffect(
    () => () => {
      printCleanupRef.current?.();
      printCleanupRef.current = null;
    },
    [],
  );

  const listQuery = useQuery(myPayslipsListQuery);
  const items = listQuery.data?.items ?? [];
  const { active, month } = selectPayslipDoc(items, search);

  const detailQuery = useQuery({
    ...myPayslipDetailQuery(active?.id ?? ""),
    enabled: Boolean(active?.id),
  });
  const detailView = queryView(detailQuery);
  const detailMatchesActive = Boolean(
    active?.id && !detailQuery.isPlaceholderData && detailQuery.data?.id === active.id,
  );
  const payload =
    detailMatchesActive && detailView !== "denied" && detailView !== "not-found"
      ? parsePayslipPayload(detailQuery.data?.payload)
      : null;
  const printable = payload && payload.earningItems !== null ? payload : null;

  // One whose items do not reconcile is never printed.
  useEffect(() => {
    if (!payload || !active || waitingRef.current !== active.id) return;
    waitingRef.current = null;
    if (!printable) return;
    printCleanupRef.current?.();
    printCleanupRef.current = printPayslip(printable, month);
  }, [active, payload, printable, month]);

  const open = (doc: InboxDocSummary) => {
    const docMonth = payslipMonth(doc);
    void navigate({ to: "/payslips", search: docMonth ? { doc: doc.id, month: docMonth } : { doc: doc.id } });
  };
  const selectDoc = (doc: InboxDocSummary) => {
    waitingRef.current = null;
    open(doc);
  };

  return {
    listQuery,
    items,
    active,
    month,
    detailQuery,
    payload,
    canSavePdf: Boolean(printable),
    selectDoc,
    selectMonth: (next: string) => {
      const matched = findDocForMonth(items, next);
      void navigate({ to: "/payslips", search: matched ? { doc: matched.id, month: next } : { month: next } });
    },
    savePdf: (doc: InboxDocSummary | null = active) => {
      if (!doc) return;
      if (doc.id === active?.id && printable) {
        printCleanupRef.current?.();
        printCleanupRef.current = printPayslip(printable, month);
        return;
      }
      waitingRef.current = doc.id;
      if (doc.id !== active?.id) open(doc);
    },
  };
}
