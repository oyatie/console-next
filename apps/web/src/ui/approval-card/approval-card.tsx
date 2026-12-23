import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { Button } from "react-aria-components";
import { t } from "@console/i18n";
import { isImeKey } from "../../lib/pure/ime";
import { PaneHead } from "../pane-grid/pane-grid";
import css from "./approval-card.module.css";

type Form = "reject" | "return";
/**
 * Which command is in flight; every control is inert while one is (the card is aria-busy), and nothing shows as
 * done until the server's receipt. Not React Aria's isPending: its announcement points at the button by id, and
 * the decided card unmounts it, leaving a nameless live node behind (axe role-img-alt).
 */
export type ApprovalPending = "approve" | Form | undefined;

/** Reject, all three or none: leave has no refusal, so its card offers none. */
type RejectProps =
  | { rejectLabel: string; rejectConsequence: ReactNode; onReject: () => void }
  | { rejectLabel?: never; rejectConsequence?: never; onReject?: never };
/**
 * Sending it back, all three or none: without it the card offers approve and reject only (a record kind
 * whose server has no request-changes command yet). `returnTrigger` names the button that opens the form when it is
 * not a request for changes; `returnBlocked` is why it cannot be opened now.
 */
type ReturnProps =
  | { returnLabel: string; returnConsequence: ReactNode; onReturn: () => void; returnTrigger?: string; returnBlocked?: ReactNode }
  | { returnLabel?: never; returnConsequence?: never; onReturn?: never; returnTrigger?: never; returnBlocked?: never };

/**
 * Desktop executive approval card: one item, only the step this person holds. The consequence sentence sits
 * above all three decisions, and reject and request-changes stand at the same height as approve. Choosing either
 * opens a reason form whose commit stays disabled, with the reason beside it, until `reasonComplete`.
 * The reason field itself is a slot (ReasonField from DS-02); the card owns no codes and no other-needs-a-memo rule.
 * Key the card by the item id, so the open form never carries over to the next item.
 */
export function ApprovalCard(p: RejectProps & ReturnProps & {
  /** Kind and record id (org change · OC-2026-0418). */
  eyebrow: ReactNode;
  /** The step this person holds (my step · delegated, 1 step). */
  step?: ReactNode;
  /** The decision as a sentence (dissolves the support team on 2 Nov). */
  title: ReactNode;
  /** Content, preflight in words, diff, chain. */
  children: ReactNode;
  /** What approving does and who can undo it. Required: the type forces the sentence above the decision. */
  consequence: ReactNode;
  /** Verb + object for the commit (approve the dissolution). */
  approveLabel: string;
  /** The reason field for the open form (codes + memo). */
  reason: (form: Form) => ReactNode;
  /** The reason field is complete (a code; "other" with a memo). */
  reasonComplete: boolean | ((form: Form) => boolean);
  /** What is missing while it is not, beside the commit (defaults to choosing a reason code). */
  reasonMissing?: ReactNode;
  onApprove: () => void;
  pending?: ApprovalPending;
  /** Why approve cannot be pressed now (e.g. the content changed while reviewing); shown next to it. */
  approveBlocked?: ReactNode;
  /** Why no decision commit (approve, reject, or return) may run until the stale read refreshes. */
  staleBlocked?: ReactNode;
  /** Streamlined docked pane layout with PaneHead (`title` + `meta`), single turn row, and compact spacing. */
  docked?: boolean;
  /** Compact pinned footer layout inside a side pane. */
  compact?: boolean;
  /** Optional due-date summary shown beside the turn badge in docked mode. */
  due?: ReactNode;
  /** Queue position (1st of 3 left) and its bar. */
  progress?: ReactNode;
  /** Left of the decisions: when the card was opened and its content fingerprint. */
  meta?: ReactNode;
  /** The server receipt once recorded; it replaces the decisions. */
  receipt?: ReactNode;
  /** The open-next-approval link, placed away from where approve was. */
  next?: ReactNode;
}) {
  const [form, setForm] = useState<Form>();
  const rejectButton = useRef<HTMLButtonElement>(null);
  const returnButton = useRef<HTMLButtonElement>(null);
  const lastForm = useRef<Form>(undefined);
  const cardBox = useRef<HTMLElement>(null);
  const formHead = useRef<HTMLHeadingElement>(null);
  const doneHead = useRef<HTMLHeadingElement>(null);
  const id = useId();
  const recorded = Boolean(p.receipt);
  const wasRecorded = useRef(recorded);
  useEffect(() => {
    // The receipt replaces the buttons, so focus they held is on the page by now; focus the person put elsewhere stays.
    if (recorded && !wasRecorded.current && document.activeElement === document.body) doneHead.current?.focus();
    wasRecorded.current = recorded;
  }, [recorded]);
  useEffect(() => {
    if (form) {
      lastForm.current = form;
      formHead.current?.focus();
    } else if (lastForm.current) (lastForm.current === "return" ? returnButton : rejectButton).current?.focus();
  }, [form]);
  const busy = p.pending !== undefined;
  const blocked = p.staleBlocked ?? p.approveBlocked;
  const complete = typeof p.reasonComplete === "function" ? Boolean(form && p.reasonComplete(form)) : p.reasonComplete;
  const pressed = useRef<Element>(null);
  // A pressed commit is disabled while its command runs, and the browser then drops focus to the page, at once or a
  // moment later. After a refusal the commit takes focus back once it can be pressed again, unless the person has
  // moved focus elsewhere. Checked after every render: a stale read keeps the commits blocked after the command ends.
  useEffect(() => {
    const button = pressed.current;
    const at = document.activeElement;
    if (busy || !(button instanceof HTMLButtonElement)) return;
    if (!button.isConnected || (at !== document.body && at !== button)) pressed.current = null;
    else if (!button.disabled) { button.focus(); pressed.current = null; }
  });
  const commit = (run?: () => void) => (event: { target: Element }) => { pressed.current = event.target; run?.(); };
  useEffect(() => {
    const box = cardBox.current;
    if (!form || !box || busy) return;
    const escape = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.defaultPrevented || isImeKey(event)) return;
      event.preventDefault();
      event.stopPropagation();
      setForm(undefined);
    };
    box.addEventListener("keydown", escape);
    return () => box.removeEventListener("keydown", escape);
  }, [form, busy]);

  if (p.receipt) {
    return (
      <article className={p.docked ? css.card : `card ${css.card}`} aria-labelledby={`${id}-title`} data-compact={p.compact || undefined}>
        {p.progress && <div className={css.progress}>{p.progress}</div>}
        {p.docked && <PaneHead title={p.title} meta={p.meta} titleId={`${id}-title`} titleRef={doneHead} />}
        <div className={css.done}>
          {!p.docked && <h2 id={`${id}-title`} ref={doneHead} tabIndex={-1} className={css.title}>{p.title}</h2>}
          {p.next && <div className={css.next}>{p.next}</div>}
          {p.receipt}
        </div>
      </article>
    );
  }

  return (
    <article ref={cardBox} className={p.docked ? css.card : `card ${css.card}`} aria-labelledby={`${id}-title`} aria-busy={busy || undefined} data-escape-scope={form || busy ? "" : undefined} data-compact={p.compact || undefined}>
      {p.progress && <div className={css.progress}>{p.progress}</div>}
      {p.docked ? (
        <>
          <PaneHead title={p.title} meta={p.meta} titleId={`${id}-title`} />
          <div className={css.body}>
            {(p.step || p.due) && (
              <div className={css.turnRow}>
                {p.step && <bdi className={css.step}>{p.step}</bdi>}
                {p.due && <bdi className={css.due}>{p.due}</bdi>}
              </div>
            )}
            {p.children}
          </div>
        </>
      ) : (
        <div className={css.body}>
          <div className={css.eyebrow}>{p.eyebrow}</div>
          <span className={css.step}>{p.step}</span>
          <h2 id={`${id}-title`} className={css.title}>{p.title}</h2>
          {p.children}
        </div>
      )}
      {form ? (
        <section className={css.form} aria-labelledby={`${id}-form`}>
          <h3 id={`${id}-form`} ref={formHead} tabIndex={-1} className={css.formHead}>
            {form === "reject" ? p.rejectLabel : p.returnLabel}
          </h3>
          {p.reason(form)}
          <div id={`${id}-then`} className={css.consequence} role="note">{form === "reject" ? p.rejectConsequence : p.returnConsequence}</div>
          <div className={css.bar}>
            <Button className="btn" isDisabled={busy} onPress={() => setForm(undefined)}>{t("uiApprovalCard.back")}</Button>
            <span className={css.spacer} />
            {p.staleBlocked ? (
              <bdi id={`${id}-blocked`} className={`${css.why} ${css.whyLine}`}>{p.staleBlocked}</bdi>
            ) : (
              !complete && <span id={`${id}-why`} className={css.why}>{p.reasonMissing ?? t("uiApprovalCard.reasonMissing")}</span>
            )}
            <Button
              className={`btn ${form === "reject" ? "btn--danger" : "btn--primary"}`}
              isDisabled={!complete || Boolean(p.staleBlocked) || busy}
              aria-describedby={p.staleBlocked ? `${id}-blocked` : complete ? `${id}-then` : `${id}-why`}
              onPress={commit(form === "reject" ? p.onReject : p.onReturn)}
            >
              {form === "reject" ? p.rejectLabel : p.returnLabel}
            </Button>
          </div>
        </section>
      ) : (
        <>
          <div id={`${id}-then`} className={css.consequence} role="note">{p.consequence}</div>
          <div className={css.bar}>
            {/* Why a decision below cannot be pressed now, one line each. */}
            {([["blocked", blocked], ["return", p.returnBlocked]] as const).map(([key, why]) => why && (
              <span key={key} id={`${id}-${key}`} className={`${css.why} ${css.whyLine}`}>{why}</span>
            ))}
            {!p.docked && p.meta && <span className={css.meta}>{p.meta}</span>}
            <span className={css.spacer} />
            {p.onReject && <Button ref={rejectButton} className="btn" isDisabled={busy} onPress={() => setForm("reject")}>{t("uiApprovalCard.reject")}</Button>}
            {p.onReturn && (
              <Button ref={returnButton} className="btn" isDisabled={busy || Boolean(p.returnBlocked)} aria-describedby={p.returnBlocked ? `${id}-return` : undefined} onPress={() => setForm("return")}>
                {p.returnTrigger ?? t("uiApprovalCard.return")}
              </Button>
            )}
            <Button
              className="btn btn--primary"
              isDisabled={Boolean(blocked) || busy}
              aria-describedby={blocked ? `${id}-blocked` : `${id}-then`}
              onPress={commit(p.onApprove)}
            >
              {p.approveLabel}
            </Button>
          </div>
        </>
      )}
    </article>
  );
}
