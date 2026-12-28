import { useContext, useRef, useState, type FocusEvent, type KeyboardEvent, type ReactNode, type RefObject } from "react";
import { flushSync } from "react-dom";
import { Button, ComboBox, ComboBoxStateContext, Input, ListBox, ListBoxItem, Popover } from "react-aria-components";
import { ChevronDown } from "lucide-react";
import { t } from "@console/i18n";
import { isImeKey, leaveImeKey } from "../../lib/pure/ime";
import { useNonModalSurroundings } from "../use-non-modal-surroundings";
import s from "./path-picker.module.css";

/**
 * One place: its full path as text (searched and shown), its own `name` where the path says more, `also` the other names it
 * is found by, `was` those it is offered for and never taken by, and a count beside it (e.g. its headcount). `always`: offered whatever is typed, and never what a text means.
 */
export type PathOption = { id: string; text: string; name?: string; also?: readonly string[]; was?: readonly string[]; content?: ReactNode; count?: string; always?: boolean };

type Named = (typed: string) => readonly string[];
const plain = (text: string) => text.normalize("NFC").trim().toLowerCase();
const holds = (o: PathOption, text: string) => [o.text, ...(o.also ?? [])].some((name) => plain(name).includes(text));
/** The one place a typed text means: the place so named, else the only one it is found in. */
function meant(options: readonly PathOption[], typed: string, names?: Named) {
  const text = plain(typed);
  const ids = names?.(typed);
  const named = options.filter((o) => ids ? ids.includes(o.id) : plain(o.text) === text || plain(o.name ?? "") === text);
  const found = named.length > 0 ? named : options.filter((o) => !o.always && holds(o, text));
  return found.length === 1 ? found[0] : undefined;
}

/** The text box: what was typed is settled when it is left or entered, unless the arrows chose a place in the list, which React Aria takes. */
function PathInput({ input, popover, placeholder, onSettle }: { input: RefObject<HTMLInputElement | null>; popover: RefObject<HTMLElement | null>; placeholder: string; onSettle: (text: string) => void }) {
  const state = useContext(ComboBoxStateContext);
  const arrows = useRef(false);
  const taken = useRef(false);
  const filtering = useRef(false);
  const [, setCaughtUp] = useState(0);
  const onKeyDownCapture = (e: KeyboardEvent<HTMLInputElement>) => {
    leaveImeKey(e);
    if (!state || isImeKey(e)) return;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") arrows.current = true;
    // Dropped while the list is still open: a text that changes under a closed list opens it.
    filtering.current = state.isOpen && state.selectionManager.isEmpty && e.currentTarget.value !== "";
    if (e.key === "Escape" && filtering.current) flushSync(() => state.setInputValue(""));
    if (e.key !== "Enter" && e.key !== "Tab") return;
    // An effect of React Aria's that still waits would put the place chosen before back over what was typed since.
    flushSync(() => setCaughtUp((n) => n + 1));
    // A list that opens stands on the place chosen before, and the mouse may rest on another: neither is what was typed.
    if (!arrows.current) state.selectionManager.setFocusedKey(null);
    taken.current = state.isOpen && state.selectionManager.focusedKey !== null;
  };
  const onKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (!state || isImeKey(e)) return;
    // Closing the list is all this Escape does.
    if (e.key === "Escape" && filtering.current) e.stopPropagation();
    if (e.key !== "Enter") return;
    // React Aria takes the bare key only, and a chord may send the form.
    if (e.ctrlKey || e.metaKey) state.commit();
    if (!taken.current) onSettle(e.currentTarget.value);
  };
  const onBlur = (e: FocusEvent<HTMLInputElement>) => {
    if (!e.currentTarget.parentElement?.contains(e.relatedTarget) && !popover.current?.contains(e.relatedTarget)) onSettle(e.currentTarget.value);
  };
  return <Input ref={input} className={s.input} placeholder={placeholder} onInput={() => { arrows.current = false; }} onKeyDownCapture={onKeyDownCapture} onKeyDown={onKeyDown} onBlur={onBlur} />;
}

/**
 * A searchable picker that reads as the chosen path (spec E3/E5/E8 company › workplace › department boxes): an icon, the path,
 * the count of the chosen option and the list opener. Labelled by `label` (its question sits above it as a group
 * label). Lists only `options`, so an invalid place is never offered. Typing opens the list even before the options
 * have loaded (they appear in it as they land) or when nothing matches (it says so). A place typed by its name is taken as
 * it is left; text that means no one place stays, marked, with no place chosen. Escape drops what was typed.
 */
export function PathPicker({ id, options, value, onChange, onUnknown, names, placeholder, label, invalid, icon, openLabel, empty, dense, required }: {
  /** Its text box's, for a label beside it. */
  id?: string;
  options: readonly PathOption[];
  value: string;
  onChange: (id: string) => void;
  /** The text left that means no one place, "" once it is gone: for a form where no place at all is an answer too. */
  onUnknown?: (text: string) => void;
  /** The ids of the places a text names, by the caller's own rule (default: the text or name as it stands). */
  names?: Named;
  placeholder: string;
  label: string;
  /** Its label carries the mark for it. */
  required?: boolean;
  invalid?: boolean;
  icon?: ReactNode;
  openLabel: string;
  /** What an empty list says, when the caller knows why it is short (default: nothing matches the search). */
  empty?: string;
  /** In a table's cell: as tall and as tight as the cell's other fields. */
  dense?: boolean;
}) {
  const input = useRef<HTMLInputElement>(null);
  const popover = useRef<HTMLDivElement>(null);
  const onOpenChange = useNonModalSurroundings(input, popover);
  const [unknown, setUnknown] = useState("");
  const tell = (text: string) => { setUnknown(text); onUnknown?.(text); };
  const chosen = options.find((o) => o.id === value);
  const settle = (text: string) => {
    if (!text.trim() || text === chosen?.text) return;
    const place = meant(options, text, names);
    if (place) onChange(place.id);
    else tell(text);
  };
  const offers = names && ((text: string, typed: string) => {
    const o = options.find((option) => option.text === text);
    // The list drawn is one step behind `options`: a text just replaced goes with the next step.
    return !o || o.always || holds(o, plain(typed)) || o.was?.some((name) => plain(name).includes(plain(typed))) || names(typed).includes(o.id);
  });
  // React Aria knows the options one step late, and gives a box that is already focused no text after that.
  return (
    <ComboBox id={id} defaultInputValue={chosen?.text} defaultFilter={offers} onOpenChange={onOpenChange} className={s.picker} aria-label={label} selectedKey={value || null} onSelectionChange={(k) => onChange((k as string) ?? "")} onInputChange={() => { if (unknown) tell(""); }} defaultItems={options} allowsEmptyCollection allowsCustomValue isRequired={required} isInvalid={invalid || unknown !== ""} data-dense={dense || undefined} data-chosen={chosen ? true : undefined} data-form-value={value || unknown}>
      <div className={s.box} title={chosen?.text}>
        {icon != null && <span className={s.icon}>{icon}</span>}
        <PathInput input={input} popover={popover} placeholder={placeholder} onSettle={settle} />
        {chosen?.count != null && <span className={s.count}>{chosen.count}</span>}
        <Button className={s.button} aria-label={openLabel}><ChevronDown size={16} aria-hidden /></Button>
      </div>
      <Popover ref={popover} className={`popover ${s.pop}`}>
        <ListBox className="listbox" renderEmptyState={() => <p className={s.empty}>{empty ?? t("uiChoice.noMatch")}</p>}>
          {(o: PathOption) => (
            <ListBoxItem id={o.id} textValue={o.text} className="listbox__item">
              <span className="grow">{o.content ?? o.text}</span>
              {o.count != null && <span className="muted">{o.count}</span>}
            </ListBoxItem>
          )}
        </ListBox>
      </Popover>
    </ComboBox>
  );
}
