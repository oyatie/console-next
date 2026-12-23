// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useNavigate, useSearch } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { queryView } from "../../../lib/react/query-view";
import { useSharedRead } from "../../../lib/react/shared-read";
import { readFailureText } from "../../../lib/refusal";
import { myPayslipDetailQuery, myPayslipsListQuery, type InboxDocSummary } from "../api";
import { findDocForMonth, parsePayslipPayload, payslipMonth, selectPayslipDoc } from "../domain/payslip";
import { useHiddenPay } from "./hidden-pay";
import { printPayslip } from "./payslip-print";

export type PayslipState = ReturnType<typeof usePayslip>;

/** What both layouts show: my payslips, the one the address picks, and its breakdown. */
export function usePayslip() {
  const search = useSearch({ strict: false }) as { doc?: string; month?: string };
  const navigate = useNavigate();
  const readShared = useSharedRead();
  const hiddenPay = useHiddenPay();
  const printCleanupRef = useRef<(() => void) | null>(null);
  /** The PDF being prepared. It is dropped once another payslip is on screen: nothing prints that nobody waits for. */
  const savingRef = useRef<{ id: string; abort: AbortController } | null>(null);
  const [unsaved, setUnsaved] = useState<{ id: string; why: string; at: number } | null>(null);

  useEffect(
    () => () => {
      savingRef.current?.abort.abort();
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

  const activeId = active?.id;
  useEffect(() => {
    if (savingRef.current?.id !== activeId) savingRef.current?.abort.abort();
    return () => setUnsaved(last => (last?.id === activeId ? null : last));
  }, [activeId]);

  const open = (doc: InboxDocSummary) => {
    const docMonth = payslipMonth(doc);
    void navigate({ to: "/payslips", search: docMonth ? { doc: doc.id, month: docMonth } : { doc: doc.id } });
  };

  const savePdf = async (doc: InboxDocSummary | null = active) => {
    if (!doc) return;
    const failed = (why: string) => setUnsaved({ id: doc.id, why, at: Date.now() });
    savingRef.current?.abort.abort();
    const abort = new AbortController();
    savingRef.current = { id: doc.id, abort };
    setUnsaved(null);
    if (doc.id !== activeId) open(doc);
    try {
      const read = doc.id === activeId && payload
        ? payload
        : parsePayslipPayload((await readShared(myPayslipDetailQuery(doc.id), abort.signal))?.payload);
      if (abort.signal.aborted) return;
      if (!read) return failed(t("payslip.detail.unavailable"));
      if (read.earningItems === null) return failed(t("payslip.desk.unsavedItems"));
      printCleanupRef.current?.();
      printCleanupRef.current = printPayslip(read, payslipMonth(doc));
    } catch (error) {
      if (!abort.signal.aborted) failed(`${t("payslip.desk.unsaved")} ${readFailureText(error)}`);
    }
  };

  const canSavePdf = Boolean(payload && payload.earningItems !== null);

  return {
    ...hiddenPay,
    listQuery,
    items,
    active,
    month,
    detailQuery,
    payload,
    canSavePdf,
    /** Why the payslip on screen could not be saved as PDF, until a later read lets it be saved. */
    unsaved: unsaved && unsaved.id === activeId && !(canSavePdf && detailQuery.dataUpdatedAt > unsaved.at) ? unsaved.why : undefined,
    selectDoc: (doc: InboxDocSummary) => {
      setUnsaved(null);
      open(doc);
    },
    selectMonth: (next: string) => {
      const matched = findDocForMonth(items, next);
      setUnsaved(null);
      void navigate({ to: "/payslips", search: matched ? { doc: matched.id, month: next } : { month: next } });
    },
    savePdf: (doc?: InboxDocSummary) => void savePdf(doc),
  };
}
