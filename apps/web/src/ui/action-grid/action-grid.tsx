import { useContext, useEffect, useLayoutEffect, useRef, type ReactNode } from "react";
import { Ban } from "lucide-react";
import { modHint } from "../../lib/mod-hint";
import { isImeKey } from "../../lib/pure/ime";
import { singleKey } from "../../lib/pure/keys";
import { singleKeysOn } from "../../lib/prefs";
import { useSingleKeys } from "../../lib/react/use-single-keys";
import { Kbd } from "../kbd/kbd";
import { PagePhase } from "../page/page-scope";
import s from "./action-grid.module.css";

/** One act: `keys` is its letter (typed while the grid is open); `disabled` is why it cannot be done now. */
export type ActionItem = { id: string; icon: ReactNode; title: string; desc: string; keys?: string; disabled?: string };
export type ActionGroup = { title: string; items: readonly ActionItem[] };

/**
 * A grid of acts in groups (spec E5-menu): each with its icon, a short description and its letter key; an act that
 * cannot be done now stays listed, dimmed, with why. Opens anchored under its trigger (top right of the record),
 * focuses the first available act, picks by click, Enter or the letter, and closes on Esc or a click outside. The
 * letters act from anywhere on the page while the grid is open, so they wait, and their hints are not drawn, while this
 * device has single keys off.
 */
export function ActionGrid({ label, head, groups, tail, foot, onPick, onClose }: {
  label: string;
  head: ReactNode;
  groups: readonly ActionGroup[];
  /** A full-width row under the groups (e.g. an act offered elsewhere, with why). */
  tail?: ActionItem;
  foot?: ReactNode;
  onPick: (id: string) => void;
  onClose: () => void;
}) {
  const box = useRef<HTMLDivElement>(null);
  const singleKeys = useSingleKeys();
  const all = [...groups.flatMap((g) => g.items), ...(tail ? [tail] : [])];
  const latest = useRef({ all, onPick, onClose });
  useLayoutEffect(() => void (latest.current = { all, onPick, onClose }));
  // Drawn in a page the shell still holds (unseen and inert), the grid takes no focus, keys or clicks until it is shown.
  const { settled } = useContext(PagePhase);
  useEffect(() => {
    if (!settled) return;
    box.current?.querySelector<HTMLElement>("button:not([aria-disabled])")?.focus();
    const key = (e: KeyboardEvent) => {
      const { all: items, onPick: pick, onClose: close } = latest.current;
      if (e.key === "Escape" && !isImeKey(e)) return close();
      if (e.altKey || e.isComposing || (singleKey(e) && !singleKeysOn())) return;
      // Command or Control, as every Mod chord takes; the item's cap names it as modHint does.
      const chord = e.metaKey || e.ctrlKey ? modHint(e.key.toUpperCase()) : e.key.toUpperCase();
      const hit = items.find((i) => i.keys === chord && !i.disabled);
      if (!hit) return;
      e.preventDefault();
      pick(hit.id);
    };
    const away = (e: PointerEvent) => !box.current?.contains(e.target as Node) && latest.current.onClose();
    window.addEventListener("keydown", key);
    window.addEventListener("pointerdown", away);
    return () => (window.removeEventListener("keydown", key), window.removeEventListener("pointerdown", away));
  }, [settled]);
  const row = (i: ActionItem) => (
    <button key={i.id} type="button" className={s.item} aria-disabled={i.disabled ? true : undefined} aria-describedby={`${i.id}-d`} onClick={() => !i.disabled && onPick(i.id)}>
      <span className={s.icon} aria-hidden>{i.disabled ? <Ban size={14} /> : i.icon}</span>
      <span className={s.title}>{i.title}</span>
      <small id={`${i.id}-d`} className={s.desc}>{i.disabled ?? i.desc}</small>
      {i.keys && !i.disabled && (i.keys.length > 1 || singleKeys) && <Kbd keys={i.keys} />}
    </button>
  );
  return (
    <div ref={box} className={s.grid} role="dialog" aria-label={label}>
      <div className={s.head}>{head}</div>
      <div className={s.groups}>
        {groups.map((g) => (
          <section key={g.title} className={s.group} aria-label={g.title}>
            <h3 className={s.groupTitle}>{g.title}</h3>
            {g.items.map(row)}
          </section>
        ))}
      </div>
      {tail && <div className={s.tail}>{row(tail)}</div>}
      {foot != null && <div className={s.foot}>{foot}</div>}
    </div>
  );
}
