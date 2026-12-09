// SPDX-License-Identifier: LicenseRef-Proprietary
import { useId, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { X } from "lucide-react";
import { t } from "@console/i18n";
import s from "./tag-group.module.css";

export type TagTone = "neutral" | "outline" | "accent" | "ok" | "warn" | "danger" | "info";
export type TagSelectionMode = "none" | "single" | "multiple";

export type TagItem = {
  id: string;
  label: ReactNode;
  /** Plain-text label used in accessible remove button names when `label` is rich markup. */
  textValue?: string;
  tone?: TagTone;
  disabled?: boolean;
  /** Overrides group removability for an individual tag when `onRemove` is provided. */
  removable?: boolean;
};

export type TagGroupProps = {
  /** Visible heading rendered above the tag list. */
  label?: ReactNode;
  /** Accessible name for the tag list when `label` is omitted. */
  "aria-label"?: string;
  /** Ordered tag items to render. */
  items: readonly TagItem[];
  /** Optional selection mode: `"none"`, `"single"`, or `"multiple"`. */
  selectionMode?: TagSelectionMode;
  /** Currently selected tag ids when `selectionMode` is `"single"` or `"multiple"`. */
  selectedIds?: readonly string[];
  /** Emits the updated list of selected tag ids. */
  onSelectionChange?: (ids: string[]) => void;
  /** Enables tag removal via click and Backspace/Delete keys. */
  onRemove?: (id: string) => void;
  /** Custom formatter for each tag's remove button `aria-label`. */
  removeLabel?: (tagText: string) => string;
  /** Content rendered when `items` is empty. */
  empty?: ReactNode;
  /** Optional container class name. */
  className?: string;
};

function tagText(item: TagItem): string {
  if (item.textValue) return item.textValue;
  if (typeof item.label === "string" || typeof item.label === "number") return String(item.label);
  return item.id;
}

/**
 * Accessible tag list supporting optional single/multiple selection, tag removal, roving
 * ArrowLeft/ArrowRight focus, Backspace/Delete removal, and balanced multi-line wrapping.
 */
export function TagGroup({
  label,
  "aria-label": ariaLabel,
  items,
  selectionMode = "none",
  selectedIds = [],
  onSelectionChange,
  onRemove,
  removeLabel,
  empty,
  className,
}: TagGroupProps) {
  const labelId = useId();
  const [activeId, setActiveId] = useState<string | null>(null);
  const refs = useRef<Map<string, HTMLButtonElement>>(new Map());

  const selectable = selectionMode !== "none";
  const selectedSet = new Set(selectedIds);
  const interactiveItems = items.filter((item) => !item.disabled && (selectable || (Boolean(onRemove) && item.removable !== false)));
  const currentActiveId = interactiveItems.some((item) => item.id === activeId)
    ? activeId
    : (interactiveItems[0]?.id ?? null);

  const focusTag = (id: string | undefined) => {
    if (!id) return;
    setActiveId(id);
    refs.current.get(id)?.focus();
  };

  const toggleSelect = (id: string) => {
    if (!selectable || !onSelectionChange) return;
    if (selectionMode === "single") {
      onSelectionChange(selectedSet.has(id) ? [] : [id]);
      return;
    }
    const next = selectedSet.has(id)
      ? selectedIds.filter((existing) => existing !== id)
      : [...selectedIds, id];
    onSelectionChange(next);
  };

  const removeTag = (item: TagItem) => {
    if (!onRemove || item.disabled || item.removable === false) return;
    const index = interactiveItems.findIndex((entry) => entry.id === item.id);
    const fallback = interactiveItems[index + 1]?.id ?? interactiveItems[index - 1]?.id;
    onRemove(item.id);
    if (fallback) focusTag(fallback);
  };

  const handleKeyDown = (item: TagItem) => (event: KeyboardEvent<HTMLButtonElement>) => {
    const index = interactiveItems.findIndex((entry) => entry.id === item.id);
    if (index < 0) return;
    if (event.key === "ArrowRight") {
      event.preventDefault();
      focusTag(interactiveItems[(index + 1) % interactiveItems.length]?.id);
    } else if (event.key === "ArrowLeft") {
      event.preventDefault();
      focusTag(interactiveItems[(index - 1 + interactiveItems.length) % interactiveItems.length]?.id);
    } else if (event.key === "Home") {
      event.preventDefault();
      focusTag(interactiveItems[0]?.id);
    } else if (event.key === "End") {
      event.preventDefault();
      focusTag(interactiveItems[interactiveItems.length - 1]?.id);
    } else if ((event.key === "Backspace" || event.key === "Delete") && onRemove && item.removable !== false) {
      event.preventDefault();
      removeTag(item);
    }
  };

  const bindRef = (id: string) => (node: HTMLButtonElement | null) => {
    if (node) refs.current.set(id, node);
    else refs.current.delete(id);
  };

  return (
    <div className={className ? `${s.root} ${className}` : s.root}>
      {label != null && <div id={labelId} className={s.groupLabel}>{label}</div>}
      {items.length === 0 ? (
        empty != null ? <div className={s.empty}>{empty}</div> : null
      ) : (
        <ul
          className={s.list}
          aria-labelledby={label != null ? labelId : undefined}
          aria-label={label == null ? ariaLabel : undefined}
        >
          {items.map((item) => {
            const selected = selectable && selectedSet.has(item.id);
            const removable = Boolean(onRemove) && item.removable !== false;
            const disabled = Boolean(item.disabled);
            const isTabStop = !disabled && item.id === currentActiveId;
            const nameText = tagText(item);
            const dismissLabel = removeLabel ? removeLabel(nameText) : `${t("uiSheet.close")}: ${nameText}`;

            return (
              <li
                key={item.id}
                className={s.tag}
                data-tone={item.tone ?? "neutral"}
                data-selected={selected || undefined}
                data-disabled={disabled || undefined}
              >
                {selectable ? (
                  <button
                    ref={bindRef(item.id)}
                    type="button"
                    className={s.toggle}
                    aria-pressed={selected}
                    disabled={disabled}
                    tabIndex={isTabStop ? 0 : -1}
                    onFocus={() => setActiveId(item.id)}
                    onClick={() => toggleSelect(item.id)}
                    onKeyDown={handleKeyDown(item)}
                  >
                    {item.label}
                  </button>
                ) : (
                  <bdi className={s.text}>{item.label}</bdi>
                )}
                {removable && (
                  <button
                    ref={selectable ? undefined : bindRef(item.id)}
                    type="button"
                    className={s.remove}
                    aria-label={dismissLabel}
                    disabled={disabled}
                    tabIndex={selectable ? -1 : isTabStop ? 0 : -1}
                    onFocus={selectable ? undefined : () => setActiveId(item.id)}
                    onClick={() => removeTag(item)}
                    onKeyDown={selectable ? undefined : handleKeyDown(item)}
                  >
                    <X size={12} aria-hidden="true" />
                  </button>
                )}
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}
