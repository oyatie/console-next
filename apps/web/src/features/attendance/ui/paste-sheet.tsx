// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { session } from "../api";
import type { PasteResult } from "../domain/grid";
import type { TitleAnswers } from "../domain/paste-titles";
import { PastePreviewSheet, type PastePerson } from "./paste-preview";

/** What a paste was read against: the people and records on screen when it came, however often it is read again. `base`: the record a cell replaces (If-Match). */
export type PasteRead = { people: PastePerson[]; read: (answers: TitleAnswers) => PasteResult; base: (cell: { r: number; date: string }) => string | null };

// shortcut: a company's answers are kept in this browser; keep them with the company once two clerks paste its sheets.
const memory = () => `console.attendance.rowTitles.${session.claims?.org ?? ""}`;

function remembered(): TitleAnswers {
  try {
    const kept: unknown = JSON.parse(localStorage.getItem(memory()) ?? "{}");
    // An answer that is none of a title's choices is not used (domain/paste-titles).
    return kept && typeof kept === "object" ? (kept as TitleAnswers) : {};
  } catch {
    return {};
  }
}

function remember(answers: TitleAnswers) {
  try {
    localStorage.setItem(memory(), JSON.stringify(answers));
  } catch {
    return; // Asked again next time.
  }
}

/** A paste under review: read again with each answer about a row title, and the answers are kept once it is taken. */
export function PasteSheet({ read, onAccept, ...shown }: Pick<PasteRead, "read" | "people"> & { month: string; onClose: () => void; onAccept: (plan: PasteResult) => void }) {
  const [answers, setAnswers] = useState(remembered);
  const [plan, setPlan] = useState(() => read(answers));
  const answer = (key: string, reading: TitleAnswers[string]) => {
    const next = { ...answers, [key]: reading };
    setAnswers(next);
    setPlan(read(next));
  };
  const accept = () => {
    if (plan.titles?.length) remember(answers);
    onAccept(plan);
  };
  return <PastePreviewSheet {...shown} plan={plan} onAnswer={answer} onAccept={accept} />;
}
