// SPDX-License-Identifier: LicenseRef-Proprietary
import { useId, useRef, useState, type ReactNode } from "react";
import { t } from "@console/i18n";
import { Button } from "../button/button";
import { TextArea } from "../field/text-area";
import { TextInput } from "../field/text-input";
import s from "./decision-pane.module.css";

/**
 * Side-by-side approval decision area for record and document panes: comment is optional on approve and required on
 * reject or request-changes, preserving typed text across validation and conflict alerts.
 */
export function DecisionPane({
  opinion,
  onOpinionChange,
  onApprove,
  onReject,
  onReturn,
  approveLabel,
  rejectLabel,
  returnLabel,
  pending,
  held = false,
  resetKey,
  multiline = false,
  rows = 4,
  consequence,
}: {
  /** Controlled comment string preserved across attempts and server errors. */
  opinion: string;
  /** Updates the controlled comment string. */
  onOpinionChange: (next: string) => void;
  /** Invoked when approve is pressed (`opinion` may be empty). */
  onApprove: (opinion: string) => void;
  /** Invoked when reject is pressed with a non-empty `opinion`. */
  onReject: (opinion: string) => void;
  /** Optional request-changes callback; rendered only when the record kind supports returning. */
  onReturn?: (opinion: string) => void;
  /** Custom approve button label; defaults to `uiWorklist.approve`. */
  approveLabel?: string;
  /** Custom reject button label; defaults to `uiWorklist.reject`. */
  rejectLabel?: string;
  /** Custom request-changes button label; defaults to `uiWorklist.return`. */
  returnLabel?: string;
  /** In-flight action (`"approve"`, `"reject"`, or `"return"`). */
  pending?: "approve" | "reject" | "return";
  /** What is decided was drawn only now: the buttons keep the focus, and no press counts yet. */
  held?: boolean;
  /** Optional record key; changing it clears stale missing-reason validation alerts. */
  resetKey?: string | number;
  /** Render a multi-line `TextArea` instead of a single-line `TextInput` for full-document decision panes. */
  multiline?: boolean;
  /** Visible row count when `multiline` is true. */
  rows?: number;
  /** Optional consequence note rendered below the action buttons. */
  consequence?: ReactNode;
}) {
  const id = useId();
  const inputRef = useRef<HTMLInputElement>(null);
  const areaRef = useRef<HTMLTextAreaElement>(null);
  const [missingReason, setMissingReason] = useState(false);
  const [prevResetKey, setPrevResetKey] = useState(resetKey);
  if (prevResetKey !== resetKey) {
    setPrevResetKey(resetKey);
    if (missingReason) setMissingReason(false);
  }
  const busy = pending !== undefined;
  const trimmed = opinion.trim();
  if (trimmed.length > 0 && missingReason) setMissingReason(false);
  const invalid = missingReason && trimmed.length === 0;
  const errorId = `${id}-error`;

  const requireReasonThen = (act: (memo: string) => void) => {
    if (held) return;
    if (trimmed.length === 0) {
      setMissingReason(true);
      (multiline ? areaRef.current : inputRef.current)?.focus();
      return;
    }
    setMissingReason(false);
    act(trimmed);
  };

  const handleOpinionChange = (next: string) => {
    onOpinionChange(next);
    if (next.trim().length > 0) setMissingReason(false);
  };

  return (
    <div className={s.pane} data-decision-pane="">
      <label htmlFor={id} className={s.label}>
        {t("uiWorklist.opinionOptional")}
      </label>
      {multiline ? (
        <TextArea
          ref={areaRef}
          id={id}
          rows={rows}
          className={s.area}
          value={opinion}
          aria-invalid={invalid || undefined}
          aria-describedby={invalid ? errorId : undefined}
          onChange={event => handleOpinionChange(event.target.value)}
        />
      ) : (
        <TextInput
          ref={inputRef}
          id={id}
          type="text"
          className={s.input}
          value={opinion}
          aria-invalid={invalid || undefined}
          aria-describedby={invalid ? errorId : undefined}
          onChange={event => handleOpinionChange(event.target.value)}
        />
      )}
      {invalid ? (
        <div id={errorId} role="alert" className={s.error}>
          {t("uiWorklist.opinionRequired")}
        </div>
      ) : null}
      <div className={s.actions}>
        <Button
          size="lg"
          className={s.secondaryBtn}
          pending={pending === "reject"}
          disabled={busy && pending !== "reject"}
          aria-disabled={held || undefined}
          onClick={() => requireReasonThen(onReject)}
        >
          {rejectLabel ?? t("uiWorklist.reject")}
        </Button>
        {onReturn ? (
          <Button
            size="lg"
            className={s.secondaryBtn}
            pending={pending === "return"}
            disabled={busy && pending !== "return"}
            aria-disabled={held || undefined}
            onClick={() => requireReasonThen(onReturn)}
          >
            {returnLabel ?? t("uiWorklist.return")}
          </Button>
        ) : null}
        <Button
          variant="primary"
          size="lg"
          className={s.approveBtn}
          pending={pending === "approve"}
          disabled={busy && pending !== "approve"}
          aria-disabled={held || undefined}
          onClick={() => {
            if (held) return;
            setMissingReason(false);
            onApprove(trimmed);
          }}
        >
          {approveLabel ?? t("uiWorklist.approve")}
        </Button>
      </div>
      {consequence != null ? <div className={s.consequence}>{consequence}</div> : null}
    </div>
  );
}
