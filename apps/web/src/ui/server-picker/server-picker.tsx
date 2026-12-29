import { useRef, useState, type ReactElement, type ReactNode } from "react";
import { Button, ComboBox, FieldError, Label, ListBox, ListBoxItem, Popover, Text } from "react-aria-components";
import { Plus, Search, Send } from "lucide-react";
import { t } from "@console/i18n";
import { homonymOf } from "./homonym";
import { HomonymField } from "./homonym-field";
import { useNonModalSurroundings } from "../use-non-modal-surroundings";
import { PickerInput } from "./picker-input";
import css from "./server-picker.module.css";

/** One server result. People carry `code` (employee number) and `status`, so a partial match or a namesake is never a guess. */
export type PickerOption = { id: string; name: string; display?: ReactNode; code?: string; status?: ReactNode; context?: ReactNode };

/**
 * The escape when the server finds nothing, never a dead end: with permission, add to the list right here
 * (recorded); without it, send a request to whoever can (it shows in the requester's waiting lane).
 */
export type PickerEscape =
  | { kind: "add"; label?: string; note?: ReactNode; onAdd: () => void }
  | { kind: "request"; label?: string; note: ReactNode; onRequest: () => void };

/**
 * Search picker over a large server list (people, units, positions). The caller owns the query: it searches on the
 * server (debounced by its setting) and passes the results. Nothing is picked from text alone: an option is chosen
 * only by selecting it, and choosing one of several people with the same name asks for the last digits of their
 * code first. No results show what is missing and the escape below the field, reachable by Tab.
 */
export function ServerPicker(p: {
  label: string;
  placeholder?: string;
  hideLabel?: boolean;
  query: string;
  onQueryChange: (q: string) => void;
  options: PickerOption[];
  value: string | null;
  onChange: (id: string | null) => void;
  /** For a caller that picks several: it asks for the digits itself (`HomonymField`) where its list keeps the pick, so the next name typed cannot lose it. */
  onHomonym?: (option: PickerOption, count: number) => void;
  /** The kind of result, shown over the list with its count (people, units). */
  group: string;
  loading?: boolean;
  /** What is missing and why (no such branch; HQ HR opens branches), shown beside the escape. */
  empty: ReactNode;
  instructions?: ReactNode;
  escape?: PickerEscape;
  isRequired?: boolean;
  /** Total matching results when the server returns a page. */
  total?: number;
  readOnly?: boolean;
  disabledReason?: string;
  /**
   * The search failed: the message stands in for the count, and the list shows neither its empty state nor the
   * no-match escape. An empty list closes, so it never covers the caller's recovery below the field, and the
   * field's message alerts the failure in the list's place. A failure that arrives with the list closed is the
   * caller's to report, as a page reports its own read. An element brings its own alert, as `CommandError` does.
   */
  readError?: ReactElement | string;
  /** What is wrong with the pick, such as none made: the list, its count and the no-match escape stay. */
  error?: ReactElement | string;
  /** Page search controls keep one feedback line; form fields keep their natural height. */
  reserveError?: boolean;
}) {
  const [pending, setPending] = useState<PickerOption>();
  const input = useRef<HTMLInputElement>(null);
  const popover = useRef<HTMLDivElement>(null);
  const onOpenChange = useNonModalSurroundings(input, popover);
  const [open, setOpen] = useState(false);
  const [alerted, setAlerted] = useState(false);
  const homonyms = homonymOf(p.options, pending);
  const picked = useRef<string | null>(null);
  // A caller that picks several empties the search after each choice and keeps `value` empty, which would leave the list open
  // over what was just added. The next letter or the arrow key opens it; emptied by hand, the search keeps its list.
  const [chose, setChose] = useState(false);
  const done = chose && p.value === null && p.query === "";
  const pick = (key: string | null) => {
    if (p.readOnly || p.disabledReason) return;
    // React Aria re-reports the current key (e.g. on blur); a confirmed namesake must not be asked again.
    if (key !== null && key === p.value) return;
    // Tab commits the highlighted option, then the blur re-commits the selection from before React re-rendered.
    // Firefox fires that blur inside the same keydown, so it reports null: an echo of the old state, not a clear.
    // A real clear (emptying the field) always arrives in a later task.
    if (key === null && picked.current !== null) return;
    if (key !== null) {
      picked.current = key;
      setTimeout(() => { picked.current = null; });
    }
    setChose(key !== null);
    const o = p.options.find((x) => x.id === key);
    const same = homonymOf(p.options, o).length;
    if (o?.code?.trim() && same > 1) {
      if (p.onHomonym) return p.onHomonym(o, same);
      setPending(o);
      p.onChange(null);
      return;
    }
    setPending(undefined);
    p.onChange(o ? o.id : null);
  };
  const confirm = (id: string) => {
    p.onChange(id);
    setPending(undefined);
    // The confirm field unmounts; keep focus on the picker instead of dropping it to the page.
    input.current?.focus();
  };
  // Only while nothing is chosen: a selection writes its name back into the query, which may itself find nothing.
  const none = p.value === null && !pending && p.query.trim() !== "" && !p.loading && p.readError == null && p.options.length === 0;
  const problem = p.readError ?? p.error;
  const truncated = !p.loading && p.total != null && p.options.length > 0 && p.total > p.options.length;
  // While results remain, the list's header reports the failure. A failure that empties the open list closes it, so
  // the message alerts it instead, held after the close; its line is keyed to mount anew as an alert, since a status
  // region mounted together with its text is not spoken.
  const alert = typeof p.readError === "string" && p.options.length === 0 && (alerted || open);
  if (alert !== alerted) setAlerted(alert);

  return (
    <div className={css.picker} data-readonly={p.readOnly || undefined}>
      <ComboBox
        className="field"
        items={done ? [] : p.options}
        inputValue={p.query}
        onInputChange={(query) => { setChose(false); p.onQueryChange(query); }}
        onOpenChange={(next, by) => { if (by === "manual") setChose(false); setOpen(next); onOpenChange(next); }}
        selectedKey={pending ? pending.id : (p.value ?? null)}
        onSelectionChange={(k) => pick(k === null ? null : String(k))}
        menuTrigger={p.readOnly ? "manual" : "input"}
        allowsEmptyCollection={p.readError == null && !done}
        isRequired={p.isRequired}
        isDisabled={Boolean(p.disabledReason)}
        isReadOnly={p.readOnly}
        isInvalid={problem != null || undefined}
        data-form-value={p.value ?? ""}
      >
        <Label className={p.hideLabel ? "field__label sr-only" : "field__label"}>{p.label}</Label>
        <div className={css.input}>
          <Search aria-hidden="true" className={css.icon} />
          <PickerInput ref={input} className="field__input" placeholder={p.placeholder} textOf={(key) => p.loading || truncated ? "" : p.options.filter((o) => o.id === key).map((o) => `${o.name} ${o.code ?? ""}`).join("")} />
        </div>
        {p.disabledReason && <Text slot="description" className={css.sub}>{p.disabledReason}</Text>}
        {(p.reserveError || problem != null) && <div key={String(alert)} className={css.feedback} data-reserved={p.reserveError || undefined} role={alert ? "alert" : undefined}>
          <FieldError className={css.error}>{problem}</FieldError>
        </div>}
        <Popover ref={popover} className={`popover ${css.pop}`}>
          <div className={css.group}>
            <span aria-hidden="true">{p.group}</span>
            <span role="status">{p.loading ? t("uiServerPicker.loading") : p.readError ?? t("uiServerPicker.count", { count: p.total ?? p.options.length })}</span>
          </div>
          <ListBox className="listbox" shouldFocusOnHover={false} renderEmptyState={p.readError != null ? undefined : () => <div className={css.empty}>{p.loading ? t("uiServerPicker.loading") : t("uiServerPicker.none")}</div>}>
            {(o: PickerOption) => (
              <ListBoxItem id={o.id} textValue={o.name} className={`listbox__item ${css.option}`}>
                <span className={css.name}>{o.display ?? o.name}</span>
                {o.code && !o.display && <span className={css.code}>{o.code}</span>}
                {(o.context || o.status) && <span className={css.sub}>{o.context && <span>{o.context}</span>}{o.status && <span>{o.status}</span>}</span>}
              </ListBoxItem>
            )}
          </ListBox>
          <div className={css.foot}>{truncated ? t("uiServerPicker.narrow", { count: p.options.length }) : p.instructions ?? t("uiServerPicker.keys")}</div>
        </Popover>
      </ComboBox>
      {pending && homonyms.length > 1 && (
        <HomonymField key={pending.id} option={pending} count={homonyms.length} onMatch={() => confirm(pending.id)} isReadOnly={p.readOnly} isDisabled={Boolean(p.disabledReason)} />
      )}
      {none && (
        <div className={css.escape}>
          <span className={css.missing} role="status">{p.empty}</span>
          {p.escape && (
            <Button className="btn" isDisabled={Boolean(p.readOnly || p.disabledReason)} onPress={p.escape.kind === "add" ? p.escape.onAdd : p.escape.onRequest}>
              {p.escape.kind === "add" ? <Plus aria-hidden="true" /> : <Send aria-hidden="true" />}
              {p.escape.label ?? t(`uiServerPicker.escape.${p.escape.kind}`, { query: p.query.trim() })}
            </Button>
          )}
          {p.escape?.note && <span className={css.sub}>{p.escape.note}</span>}
        </div>
      )}
    </div>
  );
}
