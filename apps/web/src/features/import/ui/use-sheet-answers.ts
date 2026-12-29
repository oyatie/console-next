// SPDX-License-Identifier: LicenseRef-Proprietary
import { createContext, useEffect, useState } from "react";
import { focusIfLost, focusSoon } from "../../../lib/react/announce";
import type { ImportPreview, ImportSheet } from "../domain/contract";
import { exitsAnswered, exitsChanged } from "../domain/exit-columns";
import { answer, changedSince, confirmingSaved, draftOf, draftProblem, rereadsSkipped, sheetsToMap, type Answers, type Mapping, type Unsent } from "../domain/mapping";

export const headingId = (sheet: string) => `import-sheet-${encodeURIComponent(sheet)}`;
export const saveId = (sheet: string) => `import-sheet-save-${encodeURIComponent(sheet)}`;

/** Whether the file is being read right now. The page stays held longer: until the outcome of a lost request is known. */
export const Reading = createContext(false);

/**
 * What a person answered about the sheets since the last reading, and which sheet is open. A reading takes all answers of
 * the sheets it was asked for; one that fails takes none. They are not kept in the mapping before that: the server takes
 * a sheet for confirmed once the mapping names every column that has a field.
 */
export function useSheetAnswers(preview: ImportPreview, mapping: Mapping, onRead: (m: Mapping) => Promise<ImportPreview>) {
  const next = sheetsToMap(preview.sheets)[0];
  const waiting = () => next?.name ?? null;
  const [open, setOpen] = useState(waiting);
  const [unsent, setUnsent] = useState<Unsent>(new Map());
  const [run, setRun] = useState(preview.run_id);
  const [asked, setAsked] = useState<{ mapping: Mapping; names: readonly string[]; then?: string }>();
  // Where the focus goes if the button that was pressed went with its question: only for the reading it asked for.
  const [landing, setLanding] = useState<{ id: string }>();
  if (run !== preview.run_id) {
    const read = asked?.mapping === mapping ? asked : undefined;
    setRun(preview.run_id);
    setAsked(undefined);
    setUnsent(new Map([...unsent].filter(([name]) => !read?.names.includes(name))));
    if (open == null || read?.names.includes(open)) setOpen(waiting);
    // Questions about exit columns stand above all sheets.
    setLanding(read && { id: read.then ?? (next && exitsAnswered(next, mapping) ? headingId(next.name) : "import-sheets") });
  }
  useEffect(() => { if (landing) focusIfLost(landing.id); }, [landing]);

  const draft = (s: ImportSheet) => draftOf(s, mapping[s.name], unsent.get(s.name));
  const changed = preview.sheets.filter((s) => changedSince(s, draft(s), mapping[s.name]));
  const show = (name: string, id: string) => {
    setOpen(name);
    focusSoon(id);
  };
  const ask = (sent: Mapping, names: readonly string[], then?: string) => {
    setAsked({ mapping: sent, names, then });
    // What it failed with stands on the page.
    return onRead(sent).catch(() => null);
  };
  return {
    open,
    setOpen,
    show,
    draft,
    changed,
    answer: (s: ImportSheet, a: Answers) => setUnsent((all) => new Map(all).set(s.name, answer(all.get(s.name), a))),
    confirm: (sheets: readonly ImportSheet[]) =>
      ask(confirmingSaved(mapping, sheets, unsent), sheets.map((s) => s.name), sheets.length > 1 ? "import-sheets" : headingId(sheets[0]!.name)),
    // A sheet skipped because an earlier import skipped it is read this time, in place.
    unskip: ({ name }: ImportSheet) => ask({ ...mapping, [name]: { skip: false } }, [name], headingId(name)),
    /** The reading that knows every answer on the page. A sheet that cannot be sent as it stands is shown instead, with why. */
    settled: (): ImportPreview | Promise<ImportPreview | null> | null => {
      const stuck = changed.find((s) => !rereadsSkipped(s, draft(s)) && draftProblem(draft(s)));
      if (stuck) {
        show(stuck.name, saveId(stuck.name));
        return null;
      }
      if (changed.length === 0 && !exitsChanged(preview.sheets, mapping)) return preview;
      return ask(confirmingSaved(mapping, changed, unsent), changed.map((s) => s.name));
    },
  };
}
