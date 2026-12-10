// SPDX-License-Identifier: LicenseRef-Proprietary
import {
  cloneElement,
  isValidElement,
  useEffect,
  useId,
  useRef,
  useState,
  type FocusEvent,
  type KeyboardEvent,
  type MouseEvent,
  type PointerEvent,
  type ReactElement,
  type ReactNode,
} from "react";
import s from "./tooltip.module.css";

type TooltipPlacement = "top" | "bottom" | "start" | "end";

type Phase = "closed" | "opening" | "open" | "closing";

type TriggerChildProps = {
  "aria-describedby"?: string;
  onMouseEnter?: (event: MouseEvent<HTMLElement>) => void;
  onMouseLeave?: (event: MouseEvent<HTMLElement>) => void;
  onPointerDown?: (event: PointerEvent<HTMLElement>) => void;
  onFocus?: (event: FocusEvent<HTMLElement>) => void;
  onBlur?: (event: FocusEvent<HTMLElement>) => void;
  onKeyDown?: (event: KeyboardEvent<HTMLElement>) => void;
};

type TooltipProps = {
  /** Short supplementary label or hint displayed on hover, touch, and keyboard focus. */
  content: ReactNode;
  /** Interactive element that triggers the tooltip. */
  children: ReactElement<TriggerChildProps>;
  /** Preferred side relative to the trigger. */
  placement?: TooltipPlacement;
  /** Hover open delay in milliseconds; keyboard focus and touch open immediately. */
  delay?: number;
  /** Disables tooltip display and omits aria-describedby wiring. */
  disabled?: boolean;
  /** Opens the tooltip initially (useful for static snapshots and tests). */
  defaultOpen?: boolean;
  /** Optional wrapper class name. */
  className?: string;
};

/**
 * Accessible keyboard-focusable, touch-toggleable, and hoverable tooltip replacing raw `title=` attributes.
 * Exposes `role="tooltip"` linked via `aria-describedby`, stays open while the pointer moves
 * onto the tooltip bubble, and dismisses cleanly on `Escape` or outside pointer interaction.
 */
export function Tooltip({
  content,
  children,
  placement = "top",
  delay = 250,
  disabled = false,
  defaultOpen = false,
  className,
}: TooltipProps) {
  const id = useId();
  const rootRef = useRef<HTMLSpanElement>(null);
  const [phase, setPhase] = useState<Phase>(defaultOpen && !disabled ? "open" : "closed");
  const active = !disabled && content != null && content !== "";
  const shown = active && (phase === "open" || phase === "closing");

  useEffect(() => {
    if (!active) return;
    if (phase === "opening") {
      const handle = setTimeout(() => setPhase("open"), Math.max(0, delay));
      return () => clearTimeout(handle);
    }
    if (phase === "closing") {
      const handle = setTimeout(() => setPhase("closed"), 80);
      return () => clearTimeout(handle);
    }
  }, [active, delay, phase]);

  useEffect(() => {
    if (!shown || typeof document === "undefined") return;
    const onEscape = (event: globalThis.KeyboardEvent) => {
      if (event.key === "Escape" && !event.isComposing) setPhase("closed");
    };
    const onOutsidePointer = (event: globalThis.PointerEvent) => {
      const target = event.target;
      if (rootRef.current && target instanceof Node && rootRef.current.contains(target)) return;
      setPhase("closed");
    };
    document.addEventListener("keydown", onEscape);
    document.addEventListener("pointerdown", onOutsidePointer);
    return () => {
      document.removeEventListener("keydown", onEscape);
      document.removeEventListener("pointerdown", onOutsidePointer);
    };
  }, [shown]);

  const enter = () => {
    if (!active) return;
    setPhase((current) => (current === "open" || current === "closing" || delay <= 0 ? "open" : "opening"));
  };
  const leave = () => {
    setPhase((current) => (current === "open" ? "closing" : "closed"));
  };
  const openNow = () => {
    if (active) setPhase("open");
  };
  const closeNow = () => {
    setPhase("closed");
  };

  const trigger = isValidElement<TriggerChildProps>(children)
    ? cloneElement(children, {
        "aria-describedby": active
          ? [children.props["aria-describedby"], id].filter(Boolean).join(" ")
          : children.props["aria-describedby"],
        onPointerDown: (event: PointerEvent<HTMLElement>) => {
          children.props.onPointerDown?.(event);
          if (event.pointerType === "touch" && active) {
            setPhase((current) => (current === "open" ? "closed" : "open"));
          }
        },
        onFocus: (event: FocusEvent<HTMLElement>) => {
          children.props.onFocus?.(event);
          openNow();
        },
        onBlur: (event: FocusEvent<HTMLElement>) => {
          children.props.onBlur?.(event);
          closeNow();
        },
        onKeyDown: (event: KeyboardEvent<HTMLElement>) => {
          children.props.onKeyDown?.(event);
          if (event.key === "Escape" && !event.nativeEvent?.isComposing) closeNow();
        },
      })
    : children;

  return (
    <span
      ref={rootRef}
      className={className ? `${s.root} ${className}` : s.root}
      onMouseEnter={enter}
      onMouseLeave={leave}
    >
      {trigger}
      {active && (
        <span
          id={id}
          role="tooltip"
          className={s.bubble}
          data-placement={placement}
          data-open={shown || undefined}
          hidden={!shown}
        >
          {content}
        </span>
      )}
    </span>
  );
}
