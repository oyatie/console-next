// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useId, useMemo, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from "react";
import { useQuery } from "@tanstack/react-query";
import { Check, ChevronDown } from "lucide-react";
import { t } from "@console/i18n";
import { isImeKey } from "../../lib/pure/ime";
import { orgStructureRef } from "../../reference/entity/api";
import { useEntityScope } from "../entity-scope";
import m from "./console-scope-switcher.module.css";

type ScopeOption = { id: string | null; label: string };

/** Lazy-loaded legal entity scope selector for the Console top bar. */
export function ConsoleScopeSwitcher() {
  const [entityId, setEntityId] = useEntityScope();
  const [open, setOpen] = useState(false);
  const [focusIndex, setFocusIndex] = useState(0);
  const listId = useId();
  const wrapRef = useRef<HTMLDivElement>(null);
  const btnRef = useRef<HTMLButtonElement>(null);
  const optionRefs = useRef<Array<HTMLButtonElement | null>>([]);

  // Read cached structure or load lazily on first interaction (or when restoring a scoped session).
  const structure = useQuery({
    ...orgStructureRef,
    enabled: open || entityId !== null,
    retry: false,
  });

  const entities = structure.data?.entities;
  const options = useMemo<readonly ScopeOption[]>(
    () => [
      { id: null, label: t("shell.scope.allEntities") },
      ...(entities ?? []).map(entity => ({ id: entity.id, label: entity.name })),
    ],
    [entities],
  );

  const selectedIndex = Math.max(
    0,
    options.findIndex(opt => opt.id === entityId),
  );
  const currentLabel = options[selectedIndex]?.label ?? t("shell.scope.allEntities");
  const clampedFocus = Math.min(focusIndex, Math.max(0, options.length - 1));

  useEffect(() => {
    if (!open) return;
    optionRefs.current[clampedFocus]?.focus();
  }, [open, clampedFocus]);

  useEffect(() => {
    if (!open) return;
    const wrap = wrapRef.current;
    const onPointerDown = (event: PointerEvent) => {
      if (wrap && event.target instanceof Node && !wrap.contains(event.target)) {
        setOpen(false);
      }
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || isImeKey(event)) return;
      event.preventDefault();
      event.stopPropagation();
      setOpen(false);
      btnRef.current?.focus();
    };
    document.addEventListener("pointerdown", onPointerDown);
    wrap?.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown);
      wrap?.removeEventListener("keydown", onKeyDown);
    };
  }, [open]);

  const openAt = (index: number) => {
    setFocusIndex(index);
    setOpen(true);
  };

  const selectOption = (nextId: string | null) => {
    setEntityId(nextId);
    setOpen(false);
    btnRef.current?.focus();
  };

  const onTriggerKeyDown = (event: ReactKeyboardEvent<HTMLButtonElement>) => {
    if (isImeKey(event)) return;
    if (event.key === "ArrowDown") {
      event.preventDefault();
      openAt(selectedIndex);
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      openAt(open ? selectedIndex : Math.max(0, options.length - 1));
    }
  };

  const onListKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    if (isImeKey(event) || options.length === 0) return;
    if (event.key === "ArrowDown") {
      event.preventDefault();
      setFocusIndex((clampedFocus + 1) % options.length);
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      setFocusIndex((clampedFocus - 1 + options.length) % options.length);
    } else if (event.key === "Home") {
      event.preventDefault();
      setFocusIndex(0);
    } else if (event.key === "End") {
      event.preventDefault();
      setFocusIndex(options.length - 1);
    } else if (event.key === "Tab") {
      setOpen(false);
    }
  };

  return (
    <div ref={wrapRef} className={m.scopeWrap}>
      <button
        ref={btnRef}
        id="console-scope-switcher"
        type="button"
        className={m.scopeBtn}
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-controls={open ? listId : undefined}
        data-scoped={entityId !== null || undefined}
        onClick={() => (open ? setOpen(false) : openAt(selectedIndex))}
        onKeyDown={onTriggerKeyDown}
      >
        <bdi className={m.scopeLabel}>{currentLabel}</bdi>
        <ChevronDown size={12} className={m.chevron} aria-hidden="true" />
      </button>
      {open ? (
        <div
          id={listId}
          role="listbox"
          tabIndex={-1}
          aria-label={t("shell.scope.label")}
          className={m.scopePop}
          onKeyDown={onListKeyDown}
        >
          {options.map((opt, index) => {
            const selected = opt.id === entityId || (entityId !== null && selectedIndex === 0 && index === 0);
            return (
              <button
                key={opt.id ?? "__all__"}
                ref={el => {
                  optionRefs.current[index] = el;
                }}
                type="button"
                role="option"
                aria-selected={selected}
                tabIndex={index === clampedFocus ? 0 : -1}
                className={m.scopeOption}
                onMouseEnter={() => setFocusIndex(index)}
                onClick={() => selectOption(opt.id)}
              >
                <bdi className={m.optionLabel}>{opt.label}</bdi>
                {selected ? <Check size={13} className={m.checkIcon} aria-hidden="true" /> : null}
              </button>
            );
          })}
          {structure.isPending ? (
            <div role="status" className={m.scopeStatus}>
              {t("common.loading")}
            </div>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}
