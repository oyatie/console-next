import { useLayoutEffect, useRef, useState, type ComponentProps, type ReactNode } from "react";
import { ComboBox, Label, ListBox, ListBoxItem, Popover } from "react-aria-components";
import { MapPin, Search } from "lucide-react";
import { t } from "@console/i18n";
import { district } from "../../lib/pure/address";
import { isImeKey } from "../../lib/pure/ime";
import { focusOnce } from "../../lib/react/focus-once";
import { Field, FieldSet, Marker, TextInput } from "../field/field";
import { PickerInput } from "../server-picker/picker-input";
import { useNonModalSurroundings } from "../use-non-modal-surroundings";
import fieldCss from "../field/field.module.css";
import css from "../server-picker/server-picker.module.css";
import s from "./address-field.module.css";

/** One road-name address search result (juso.go.kr via the server). `key` is the building management number. */
export type AddressHit = { key: string; road: string; jibun: string; zip: string; building?: string };
/** A chosen address: `verified` when it came from the search, false when typed by hand while search was down. */
export type AddressValue = { key?: string; road: string; jibun?: string; zip: string; detail: string; verified: boolean };
/** Why the search cannot answer: too broad a keyword, or the service is unavailable (then the field turns manual). */
export type AddressProblem = "narrow" | "unavailable";

/** An address typed by hand, not found by the search. */
const typed = (a: Pick<AddressValue, "road" | "zip" | "detail">): AddressValue => ({ road: a.road, zip: a.zip, detail: a.detail, verified: false });
const EMPTY = { road: "", zip: "", detail: "" };

/**
 * A Korean address (design §2.3): search the official road-name address service, pick a result, then add
 * the unit (building, floor and room). The search runs on the server; the caller passes its results. Text no result was
 * picked for is an address typed by hand, marked "needs verification": it is the form's as soon as it names a district
 * or its box is left, and its postcode may wait. If the service is unavailable the field turns into those boxes, so setup
 * never stops on it. An address is there until another takes its place. `printed` is the address as printed on a document,
 * shown for comparison. `children` show under a hand-typed address only (e.g. a district pick that gives it its codes).
 */
export function AddressField({ label, required, value, onChange, query, onQueryChange, hits, loading, problem, printed, error, children }: {
  label: string;
  required: boolean;
  value: AddressValue | null;
  onChange: (v: AddressValue | null) => void;
  query: string;
  onQueryChange: (q: string) => void;
  hits: readonly AddressHit[];
  loading?: boolean;
  problem?: AddressProblem | null;
  printed?: ReactNode;
  error?: ReactNode;
  children?: ReactNode;
}) {
  // The boxes the person is working in, null until they do: then the address itself says how it is shown.
  const [way, setWay] = useState<"search" | "type" | null>(null);
  const [searching, setSearching] = useState(false);
  const unavailable = problem === "unavailable";
  const compare = printed != null && <span className={s.printed}>{t("uiAddressField.printed")} {printed}</span>;
  if (value?.verified && way === null)
    return (
      <div className={s.wrap} role="group" aria-label={label} data-form-value={value.key ?? value.road}>
        <span className={fieldCss.label}>{label}<Marker required={required} /></span>
        <div className={s.chosen}>
          <MapPin size={16} aria-hidden className={s.pin} />
          <span className={s.lines}>
            <span className={s.road}>{value.road}</span>
            {value.jibun && <span className={s.sub}>{t("uiAddressField.jibun", { jibun: value.jibun })}</span>}
            <span className={s.sub}>{t("uiAddressField.zip", { zip: value.zip })}</span>
          </span>
          <button type="button" className="btn btn--ghost" onClick={() => { onQueryChange(value.road); setWay("search"); }}>{t("uiAddressField.change")}</button>
        </div>
        {compare}
        <Unit value={value.detail} onChange={(detail) => onChange({ ...value, detail })} error={error} />
      </div>
    );
  if (unavailable || way === "type" || (value && !value.verified && way === null))
    return (
      <Manual {...{ label, required, value, onChange, query, error, compare, unavailable }} focus={way === "type" || searching} onUse={() => setWay("type")} onSearch={unavailable ? undefined : (road) => { onQueryChange(road); setWay("search"); }}>
        {children}
      </Manual>
    );
  return (
    <AddressSearch
      {...{ label, required, value, query, onQueryChange, hits, loading, problem, error, compare }}
      focus={way !== null}
      onFocused={(on) => { setSearching(on); if (on) setWay("search"); }}
      onChange={onChange}
      onPick={(v) => { setWay(null); onChange(v); }}
      onManual={() => setWay("type")}
    />
  );
}

/** The unit inside the building: floor and room. */
function Unit({ value, onChange, error }: { value: string; onChange: (detail: string) => void; error?: ReactNode }) {
  return (
    <Field label={t("uiAddressField.detail")} required={false} example={t("uiAddressField.detailExample")} error={error}>
      {(p) => <TextInput {...p} maxLength={100} value={value} onChange={(e) => onChange(e.target.value)} />}
    </Field>
  );
}

/** The link to the other way of giving the address, and that one typed by hand is still to be verified. */
function OtherWay({ value, children }: { value: AddressValue | null; children: ReactNode }) {
  return <span className={s.row}>{children}{value && !value.verified && <span className={s.unverified}>{t("uiAddressField.unverified")}</span>}</span>;
}

function AddressSearch({ label, required, value, onChange, query, onQueryChange, hits, loading, problem, error, compare, focus, onFocused, onPick, onManual }: Omit<ComponentProps<typeof AddressField>, "printed" | "children"> & {
  compare: ReactNode;
  /** Whether the box takes focus as it appears: the person asked for it. */
  focus: boolean;
  onFocused: (on: boolean) => void;
  onPick: (v: AddressValue) => void;
  onManual: () => void;
}) {
  const input = useRef<HTMLInputElement>(null);
  const popover = useRef<HTMLDivElement>(null);
  const onOpenChange = useNonModalSurroundings(input, popover);
  const [asked] = useState(focus);
  useLayoutEffect(() => {
    if (!asked) return;
    input.current?.focus();
    input.current?.select();
  }, [asked]);
  // The text as it is left: what no result was picked for is typed by hand, an emptied box is no address.
  const settle = () => {
    const road = query.trim();
    if (road !== (value?.road ?? "")) onChange(road ? typed({ ...EMPTY, road }) : null);
  };
  return (
    <div className={s.wrap}>
      <ComboBox onOpenChange={onOpenChange} className={`field ${css.picker}`} items={hits} inputValue={query} onInputChange={onQueryChange} onSelectionChange={(k) => {
        const h = hits.find((x) => x.key === k);
        if (h) onPick({ key: h.key, road: h.road, jibun: h.jibun, zip: h.zip, detail: "", verified: true });
      }} menuTrigger="input" allowsEmptyCollection allowsCustomValue isRequired={required} isInvalid={error != null} data-form-value={value?.road ?? ""}>
        <Label className={fieldCss.label}>{label}<Marker required={required} /></Label>
        <div className={css.input}>
          <Search aria-hidden="true" className={css.icon} />
          <PickerInput
            ref={input}
            className="field__input"
            maxLength={200}
            textOf={(key) => loading ? "" : hits.filter((h) => h.key === key).map((h) => `${h.road} ${h.jibun} ${h.building ?? ""}`).join("")}
            onFocus={() => onFocused(true)}
            onBlur={(e) => {
              onFocused(false);
              if (!popover.current?.contains(e.relatedTarget)) settle();
            }}
            onKeyDownCapture={(e) => {
              if (e.key === "Enter" && !isImeKey(e)) settle();
            }}
          />
        </div>
        <Popover ref={popover} className={`popover ${css.pop}`}>
          <ListBox className="listbox" renderEmptyState={() => <div className={css.empty}>{loading ? t("uiAddressField.loading") : problem === "narrow" ? t("uiAddressField.narrow") : t("uiAddressField.none")}</div>}>
            {(h: AddressHit) => (
              <ListBoxItem id={h.key} textValue={h.road} className={`listbox__item ${css.option}`}>
                <span className={css.name}>{h.road}</span>
                <span className={css.code}>{h.zip}</span>
                <span className={css.sub}><span>{h.jibun}</span>{h.building && <span>{h.building}</span>}</span>
              </ListBoxItem>
            )}
          </ListBox>
        </Popover>
      </ComboBox>
      <span className={s.sub}>{problem === "narrow" ? t("uiAddressField.narrow") : t("uiAddressField.hint")}</span>
      {compare}
      {error != null && <p className={s.error}>{error}</p>}
      <OtherWay value={value}><button type="button" className={`link ${s.link}`} onClick={onManual}>{t("uiAddressField.manual")}</button></OtherWay>
    </div>
  );
}

/** The address in boxes: typed by hand, or a found one corrected by hand. */
function Manual({ label, required, value, onChange, query, error, compare, unavailable, focus, onUse, onSearch, children }: Pick<ComponentProps<typeof AddressField>, "label" | "required" | "value" | "onChange" | "query" | "error" | "children"> & {
  compare: ReactNode;
  unavailable: boolean;
  focus: boolean;
  onUse: () => void;
  onSearch?: (road: string) => void;
}) {
  // What the boxes hold while it is no address yet; empty as soon as the form has one, so a form that clears it clears them.
  const [kept, setKept] = useState(() => (value ? EMPTY : { ...EMPTY, road: query }));
  const [asked] = useState(focus);
  const shown = value ?? kept;
  const take = (next: typeof EMPTY) => {
    setKept(EMPTY);
    // The district picked for the road stays with it.
    onChange(value && !value.verified && next.road === value.road ? { ...value, ...typed(next) } : typed(next));
  };
  const change = (part: Partial<typeof EMPTY>) => {
    const next = { road: shown.road, zip: shown.zip, detail: shown.detail, ...part };
    if (next.road.trim() && (value || district(next.road).sgg_nm)) return take(next);
    setKept(next);
    if (value) onChange(null);
  };
  const settle = () => { if (!value && kept.road.trim()) take(kept); };
  return (
    <FieldSet className={s.wrap} label={label} aria-label={label} required={required} data-form-value={shown.road} onFocus={onUse} onBlur={settle} onKeyDownCapture={(e) => { if (e.key === "Enter" && !isImeKey(e)) settle(); }}>
      {unavailable && <p className={s.note} role="status">{t("uiAddressField.unavailable")}</p>}
      <Field label={t("uiAddressField.road")} required={required} example={t("uiAddressField.roadExample")} error={error}>
        {(p) => <TextInput {...p} ref={asked ? focusOnce : undefined} maxLength={200} value={shown.road} onChange={(e) => change({ road: e.target.value })} />}
      </Field>
      <Field label={t("uiAddressField.zipLabel")} required={false}>
        {(p) => <TextInput {...p} className="code" inputMode="numeric" maxLength={5} value={shown.zip} onChange={(e) => change({ zip: e.target.value.replace(/\D/g, "") })} />}
      </Field>
      <Unit value={shown.detail} onChange={(detail) => change({ detail })} />
      {compare}
      <OtherWay value={value}>{onSearch && <button type="button" className={`link ${s.link}`} onClick={() => onSearch(shown.road.trim())}>{t("uiAddressField.backToSearch")}</button>}</OtherWay>
      {value && !value.verified && children}
    </FieldSet>
  );
}
