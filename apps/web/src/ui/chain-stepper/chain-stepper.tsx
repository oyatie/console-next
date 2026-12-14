import type { ReactNode } from "react";
import { Check, Circle, CircleDot, X } from "lucide-react";
import { t } from "@console/i18n";
import { Chip } from "../chip";
import css from "./chain-stepper.module.css";

export type ChainStep = {
  key: string;
  /** Who acts at this step, by name and role (name, title · approves). */
  who: ReactNode;
  state: "done" | "current" | "waiting" | "failed";
  /** When it happened, or whose turn it is (approved 10/1 09:12, my turn). */
  meta?: ReactNode;
  /** What happens once this step is done; shown under the current step only. */
  note?: ReactNode;
  /** A server-computed DeadlineChip for this step. */
  deadline?: ReactNode;
};

const GLYPH = { done: Check, current: CircleDot, waiting: Circle, failed: X };
const TONE = { done: "ok", current: "info", waiting: "neutral", failed: "danger" } as const;

/** One line for a list row: the steps around the current one as DS chips, with hidden steps announced accessibly. */
function ChainChips({ steps, label, max }: { steps: ChainStep[]; label: string; max: number }) {
  const at = steps.findIndex(s => s.state === "current" || s.state === "failed");
  const start = Math.max(0, Math.min(at < 0 ? steps.length : at - max + 2, steps.length - max));
  const shown = steps.slice(start, start + max);
  const hidden = [...steps.slice(0, start), ...steps.slice(start + shown.length)];
  const hiddenSummary = hidden
    .map(s => `${t(`uiChainStepper.state.${s.state}`)} ${typeof s.who === "string" ? s.who : ""}`.trim())
    .join(" · ");
  const hiddenText = hiddenSummary ? ` (${hiddenSummary})` : "";
  return (
    <ol className={css.chips} aria-label={label}>
      {shown.map(s => {
        // A state this build does not know still renders, as a waiting step, instead of failing the whole row.
        const Glyph = GLYPH[s.state] ?? Circle;
        return (
          <li key={s.key} className={css.chipItem} data-state={s.state} aria-current={s.state === "current" ? "step" : undefined}>
            <Chip tone={TONE[s.state] ?? "neutral"} className={css.chip}>
              <Glyph size={12} aria-hidden="true" />
              <bdi className="sr-only">{t(`uiChainStepper.state.${s.state}`)}</bdi>
              <bdi className={css.chipText}>{s.who}</bdi>
            </Chip>
          </li>
        );
      })}
      {hidden.length > 0 && (
        <li className={css.chipOverflow}>
          <Chip tone="neutral">
            {t("uiChainStepper.more", { count: hidden.length })}
            {hiddenText && <bdi className="sr-only">{hiddenText}</bdi>}
          </Chip>
        </li>
      )}
    </ol>
  );
}

/** A multi-party chain (approval, exit, invite, a second person's approval): named people, whose turn it is. */
export function ChainStepper({
  steps,
  label,
  variant,
  max = 3,
  orientation = "vertical",
}: {
  steps: ChainStep[];
  label?: string;
  variant?: "chips";
  max?: number;
  /** Layout axis of the step list when `variant` is not `"chips"`. Defaults to `"vertical"`. */
  orientation?: "vertical" | "horizontal";
}) {
  if (variant === "chips") return <ChainChips steps={steps} label={label ?? t("uiChainStepper.label")} max={max} />;
  return (
    <ol className={css.steps} data-orientation={orientation} aria-label={label ?? t("uiChainStepper.label")}>
      {steps.map((s, i) => (
        <li key={s.key} className={css.step} data-state={s.state} aria-current={s.state === "current" ? "step" : undefined}>
          <span className={css.n} aria-hidden="true">
            {s.state === "done" ? <Check size={12} aria-hidden="true" /> : s.state === "failed" ? <X size={12} aria-hidden="true" /> : i + 1}
          </span>
          <span className={css.who}>
            <bdi className="sr-only">{t(`uiChainStepper.state.${s.state}`)}</bdi>
            {s.who}
          </span>
          {(s.meta || s.deadline) && <span className={css.meta}>{s.meta}{s.deadline}</span>}
          {s.note && s.state === "current" && <span className={css.note}>{s.note}</span>}
        </li>
      ))}
    </ol>
  );
}
