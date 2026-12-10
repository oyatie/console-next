// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { i18n, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { KeyValue } from "../../../ui/key-value/key-value";
import { Ledger, type LedgerRow } from "../../../ui/ledger/ledger";
import type { ApprovalDocument, ApprovalRouteStep } from "../api";
import { proposalDiffs } from "../present";

// A full timestamp prints its Korean calendar day; cutting the UTC text would move late-evening decisions a day back.
const day = (value: unknown) => fmtDate(value, { style: "locale" });

function stepStatusText(step: ApprovalRouteStep): string {
  const dateText = step.decided_at ? day(step.decided_at) : null;
  const labelText =
    step.decision === "RETURNED"
      ? t("approvals.print.returned")
      : step.decision === "REJECTED" || step.state === "failed"
        ? t("approvals.print.rejected")
        : step.decision === "APPROVED" || step.state === "done"
          ? t("approvals.print.approved")
          : t("approvals.print.pending");
  return dateText ? `${labelText} · ${dateText}` : labelText;
}

function stepSignerText(step: ApprovalRouteStep): string {
  const signer = step.assignee?.trim() || "—";
  if (step.acted_as_delegate_for?.name) {
    return `${signer} (${t("approvals.delegate.for", { name: step.acted_as_delegate_for.name })})`;
  }
  return signer;
}

function buildStampRows(document: ApprovalDocument): LedgerRow[] {
  const rows: LedgerRow[] = [
    {
      key: "slot-drafter",
      label: t("approvals.print.slotDrafter"),
      detail: document.requester?.name || "—",
      amount: `${t("approvals.print.drafted")} · ${day(document.requested_at)}`,
    },
  ];
  const lastIndex = document.route.length - 1;
  for (let idx = 0; idx < document.route.length; idx++) {
    const step = document.route[idx]!;
    const slotPrefix = idx === lastIndex ? t("approvals.print.slotApprove") : t("approvals.print.slotReview");
    rows.push({
      key: `slot-${step.id}`,
      label: `${slotPrefix} · ${step.label}`,
      detail: stepSignerText(step),
      amount: stepStatusText(step),
    });
  }
  return rows;
}

/**
 * Builds a standalone printable approval document with a print-only approval
 * stamp grid via React static markup (never rendered on screen).
 */
export function buildApprovalPrintHtml(document: ApprovalDocument): string {
  const heading = `${document.source.label} · ${document.title}`;
  const metaLine = [document.document_no, document.source.label, document.status.label].filter(Boolean).join(" · ");
  const stampRows = buildStampRows(document);

  const factItems = [
    ...(document.document_no
      ? [{ key: "document_no", label: t("approvals.field.documentNo"), value: document.document_no }]
      : []),
    { key: "source", label: t("approvals.col.source"), value: document.source.label },
    { key: "status", label: t("approvals.col.status"), value: document.status.label },
    { key: "requester", label: t("approvals.field.requester"), value: document.requester?.name || "—" },
    { key: "requested_at", label: t("approvals.field.requestedAt"), value: day(document.requested_at) },
    ...(document.due_at
      ? [{ key: "due_at", label: t("approvals.field.dueAt"), value: day(document.due_at) }]
      : []),
    ...(document.effective_date
      ? [{ key: "effective_date", label: t("approvals.field.effectiveDate"), value: day(document.effective_date) }]
      : []),
    ...document.facts.filter(fact => fact.key !== "effective_date"),
  ];

  const diffs = proposalDiffs(document);
  const bodyItems = [
    ...(document.summary && document.summary !== document.title
      ? [{ key: "summary", label: t("home.inbox.record.reason"), value: document.summary }]
      : []),
    ...diffs.map(diff => ({
      key: diff.id,
      label: diff.subject,
      value: `${diff.before} → ${diff.after}`,
    })),
    ...document.body.filter(item => !item.key.startsWith("proposal-")),
  ];

  const markup = renderToStaticMarkup(
    <html lang={i18n.locale}>
      <head>
        <meta charSet="utf-8" />
        <title>{heading}</title>
        <link rel="stylesheet" href="/payslip-print.css" />
      </head>
      <body>
        <header>
          <div role="heading" aria-level={1} className="print-title">
            {document.title}
          </div>
          {metaLine ? <div className="meta">{metaLine}</div> : null}
        </header>
        <Ledger
          level={2}
          title={t("approvals.print.stampBox")}
          headerSurface="muted"
          detailLayout="column"
          columns={{
            item: t("approvals.print.colRole"),
            detail: t("approvals.print.colSigner"),
            amount: t("approvals.print.colStatus"),
          }}
          rows={stampRows}
        />
        <KeyValue readOnly label={t("approvals.preview.facts")} items={factItems} />
        {bodyItems.length > 0 ? <KeyValue readOnly label={t("approvals.viewer.body")} items={bodyItems} /> : null}
      </body>
    </html>,
  );

  return `<!doctype html>${markup}`;
}

const PRINT_CLEANUP_FALLBACK_MS = 60_000;

/**
 * Opens a hidden print iframe (never mounted into the visible UI) so the
 * approval stamp grid renders strictly for print/PDF export.
 */
export function printApprovalDocument(document: ApprovalDocument): () => void {
  const frame = window.document.createElement("iframe");
  frame.className = "sr-only";
  frame.setAttribute("aria-hidden", "true");
  let cleaned = false;
  let fallbackTimer: ReturnType<typeof setTimeout> | null = null;
  const cleanup = () => {
    if (cleaned) return;
    cleaned = true;
    if (fallbackTimer !== null) {
      clearTimeout(fallbackTimer);
      fallbackTimer = null;
    }
    window.removeEventListener("pagehide", cleanup);
    frame.remove();
  };
  window.addEventListener("pagehide", cleanup, { once: true });
  frame.onload = () => {
    const win = frame.contentWindow;
    win?.addEventListener("afterprint", cleanup, { once: true });
    win?.focus();
    win?.print();
    if (!cleaned) {
      fallbackTimer = setTimeout(cleanup, PRINT_CLEANUP_FALLBACK_MS);
    }
  };
  frame.srcdoc = buildApprovalPrintHtml(document);
  window.document.body.append(frame);
  return cleanup;
}
