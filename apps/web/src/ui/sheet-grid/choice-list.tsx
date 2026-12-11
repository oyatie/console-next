// SPDX-License-Identifier: LicenseRef-Proprietary

/**
 * A choice cell's options beside its input. The one Enter saves is selected and bold; until there is one, the first
 * shows unchosen. A click picks the option shown, and the input keeps focus, so its text is not saved on the way.
 */
export function ChoiceList({ id, label, options, on, onPick }: {
  id: string; label: string; options: readonly string[]; on: number | null; onPick: (option: string) => void;
}) {
  return (
    <span id={id} role="listbox" aria-label={label}>
      {options.map((o, i) => (
        // oxlint-disable-next-line jsx-a11y/click-events-have-key-events, jsx-a11y/interactive-supports-focus -- The combobox input keeps focus and picks with the arrows and Enter; the click is the pointer's way.
        <span key={o} id={`${id}-${i}`} role="option" aria-selected={i === on} className={i === (on ?? 0) ? undefined : "sr-only"}
          onMouseDown={(e) => e.preventDefault()} onClick={() => onPick(o)}>{i === on ? <b>{o}</b> : o}</span>
      ))}
      {options.length > 1 && on !== null && <span className="muted num" aria-hidden> {on + 1}/{options.length}</span>}
    </span>
  );
}
