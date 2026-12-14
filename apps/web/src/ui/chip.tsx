import type { ReactNode } from "react";

type Tone = "ok" | "warn" | "danger" | "info" | "neutral" | "outline" | "accent";
export const Chip = ({ tone = "neutral", className, children }: { tone?: Tone; className?: string; children: ReactNode }) => (
  <span className={[`chip chip--${tone}`, className].filter(Boolean).join(" ")}>{children}</span>
);

/** The viewer's turn on a document: the tinted accent tag in Console. */
export function TurnChip({ children }: { children: ReactNode }) {
  return <Chip tone="accent">{children}</Chip>;
}
