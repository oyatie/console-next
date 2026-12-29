import { useState, type ComponentProps } from "react";
import { Link } from "@tanstack/react-router";
import { isMessageId, t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Button, Form } from "../../../ui/button/button";
import { Field, TextInput } from "../../../ui/field/field";
import { TextArea } from "../../../ui/field/text-area";
import { KeyValue, type KeyValueItem } from "../../../ui/key-value/key-value";
import { RecordPaneSection } from "../../../ui/patterns/list-record-parts";
import { ApiError } from "../../../reference/authz/api";
import { RollbackBlockers } from "../../../reference/import/ui/rollback-blockers";
import { mySub } from "../api";
import { decideRequest, type ChangeRequest } from "../api";
import { reasonText, requestedChanges, subjectText, requestedText } from "../present";
import s from "./requests.module.css";

type Decision = "APPLY" | "DECLINE" | "WITHDRAW";
const REASON_MAX = 100;
const NOTE_MAX = 1000;

function subjectNode(r: ChangeRequest) {
  if (r.kind === "IMPORT_ROLLBACK") {
    return <Link to="/people/import" search={{ run: r.subject_id }}>{t("importRollback.reviewRun")}</Link>;
  }
  if (r.subject_type === "EMPLOYEE" && r.subject_name?.trim()) {
    return <Link to="/people/$id" params={{ id: r.subject_id }} search={{}}>{subjectText(r)}</Link>;
  }
  return subjectText(r);
}

function decidedNode(r: ChangeRequest) {
  if (!r.decided_at) return null;
  return (
    <>
      <time className="num" dateTime={r.decided_at}>{fmtDateTime(r.decided_at)}</time> · {r.decision_reason_code ? reasonText(r.decision_reason_code) : "—"}
      {r.decision_note ? ` · ${r.decision_note}` : ""}
    </>
  );
}

function answerKind(r: ChangeRequest) {
  return r.kind === "ACCESS_EXPLANATION" || r.kind === "POLICY_QUESTION";
}

function decisionChoices(r: ChangeRequest): Decision[] {
  if (r.status !== "OPEN") return [];
  const me = mySub();
  if (!me) return [];
  if (r.requested_by === me) return ["WITHDRAW"];
  // A visible, unassigned row filed by someone else proves the caller has management reach.
  // An older response also identifies named answer handlers. Other named rows need the scope projection.
  const eligible = r.can_review ?? (!r.assignee_user_id || (r.assignee_user_id === me && answerKind(r)));
  return eligible ? ["APPLY", "DECLINE"] : [];
}

function DecisionBlock({ r, choices, onDecided }: {
  r: ChangeRequest;
  choices: Decision[];
  onDecided: (out: ChangeRequest) => void;
}) {
  return (
    <>
      {r.review_required && <p className="muted">{t("requests.review")}</p>}
      {choices.length > 0 && <Decide key={r.id} r={r} choices={choices} onDecided={onDecided} />}
    </>
  );
}

/** Console `PaneGrid.record` body for `/people/requests` (SidePane owns `<aside>` and `.paneHead`). */
export function RequestPanelBody({ r, onDecided }: { r: ChangeRequest; onDecided: (out: ChangeRequest) => void }) {
  const mine = r.requested_by === mySub();
  const choices = decisionChoices(r);
  const changes = requestedChanges(r);
  const items: KeyValueItem[] = [
    { key: "subject", label: t("requests.col.subject"), value: subjectNode(r) },
    {
      key: "at",
      label: t("requests.col.at"),
      value: (
        <>
          <time className="num" dateTime={r.created_at}>{fmtDateTime(r.created_at)}</time>
          {mine ? ` · ${t("requests.mine")}` : ""}
        </>
      ),
    },
    { key: "reason", label: t("requests.col.reason"), value: reasonText(r.reason_code) },
    ...(r.note ? [{ key: "note", label: t("requests.note"), value: r.note }] : []),
    ...(r.decided_at ? [{ key: "decided", label: t("requests.decided"), value: decidedNode(r) }] : []),
  ];
  const hasDecisionSection = Boolean(r.review_required || choices.length > 0);
  return (
    <>
      <RecordPaneSection title={t("requests.panel")} padded={false}>
        <KeyValue density="dense" items={items} />
      </RecordPaneSection>
      {changes.length > 0 ? (
        <RecordPaneSection title={t("requests.changes")}>
          <ul className={s.changes}>
            {changes.map(c => (
              <li key={c.field}>{t("requests.change", { field: t(`profile.field.${c.field}`), value: requestedText(c.field, c.value) })}</li>
            ))}
          </ul>
        </RecordPaneSection>
      ) : null}
      {hasDecisionSection ? (
        <RecordPaneSection title={t("requests.decision")}>
          <DecisionBlock r={r} choices={choices} onDecided={onDecided} />
        </RecordPaneSection>
      ) : null}
    </>
  );
}

/** The run's page shows no plan while a request on it is open, so its refusal says itself who holds it. */
const rollbackHolders = (error: unknown) => error instanceof ApiError && error.code === "import_rollback_blocked"
  && <RollbackBlockers blockers={error.refusals as unknown as ComponentProps<typeof RollbackBlockers>["blockers"]} />;
const rollbackError = (code: string) => {
  const id = `import.error.${code}`;
  return isMessageId(id) ? t(id) : undefined;
};

/** The decision with its reason; the commit names what happens and is red for a decline or a withdrawal. */
function Decide({ r, choices, onDecided }: { r: ChangeRequest; choices: Decision[]; onDecided: (out: ChangeRequest) => void }) {
  const [decision, setDecision] = useState<Decision | null>(choices.length === 1 ? choices[0]! : null);
  const [reason, setReason] = useState("");
  const [note, setNote] = useState("");
  const [tried, setTried] = useState(false);
  const needsAnswer = answerKind(r) && decision !== "WITHDRAW";
  const run = useCommand({
    run: () => decideRequest(r.id, { decision: decision!, reason: reason.trim(), note: note.trim() }),
    invalidates: ["/api/v1/change-requests", "/api/v1/employees"],
    // A decided request leaves the open list: the page says what was done.
    onSuccess: onDecided,
  });
  return (
    <Form
      className={s.decide}
      noValidate
      onSubmit={() => {
        setTried(true);
        if (decision && reason.trim() && (!needsAnswer || note.trim())) run.mutate(undefined);
      }}
    >
      {choices.length > 1 && (
        <div className="row" role="group" aria-label={t("requests.decision")}>
          {choices.map((c) => (
            <Button key={c} aria-pressed={decision === c} onClick={() => (run.reset(), setDecision(c))}>{t(`requests.decide.${c}`)}</Button>
          ))}
        </div>
      )}
      {tried && !decision && <p className="field__error">{t("requests.decision.missing")}</p>}
      {decision && <p className="muted">{t(needsAnswer ? "requests.answer.consequence" : r.kind === "IMPORT_ROLLBACK" && decision === "APPLY" ? "importRollback.applyConsequence" : `requests.consequence.${decision}`)}</p>}
      <Field label={t("requests.decision.reason")} required hint={t("lifecycle.reason.count", { count: reason.length, max: REASON_MAX })} error={tried && !reason.trim() ? t("lifecycle.reason.missing") : undefined}>
        {(p) => <TextInput {...p} value={reason} maxLength={REASON_MAX} onChange={(e) => (run.reset(), setReason(e.target.value))} />}
      </Field>
      <Field label={t(needsAnswer ? "requests.answer" : "requests.note")} required={needsAnswer} error={tried && needsAnswer && !note.trim() ? t("requests.answer.missing") : undefined} hint={t("lifecycle.reason.count", { count: note.length, max: NOTE_MAX })}>
        {(p) => <TextArea {...p} value={note} maxLength={NOTE_MAX} onChange={(e) => setNote(e.target.value)} />}
      </Field>
      <CommandError error={run.error} own={r.kind === "IMPORT_ROLLBACK" ? rollbackError : undefined}>{rollbackHolders(run.error)}</CommandError>
      <div className="row">
        <span className="grow" />
        <Button type="submit" variant={decision === "APPLY" ? "primary" : "danger"} aria-disabled={run.isPending || undefined}>
          {t(`requests.commit.${decision ?? "none"}`)}
        </Button>
      </div>
    </Form>
  );
}
