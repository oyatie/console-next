import type { ReactNode } from "react";
import s from "./key-value.module.css";

/** One fact: its label, its value, and at most one verb on it (fix, correct, change). */
export type KeyValueItem = {
  key: string;
  label: ReactNode;
  value: ReactNode;
  action?: ReactNode;
  readOnly?: boolean;
};

/**
 * Facts as label and value pairs (kit .kvx): a `dl`, labels in a fixed column so values line up down a panel, the
 * one verb per fact in a fitted column at the end. An empty value is the caller's dash with its reason, never blank.
 */
export function KeyValue({
  items,
  label,
  loading,
  empty,
  error,
  readOnly,
  density,
  columns,
}: {
  items: readonly KeyValueItem[];
  label?: string;
  loading?: boolean;
  empty?: ReactNode;
  error?: ReactNode;
  readOnly?: boolean;
  density?: "dense" | "default";
  columns?: 1 | 2;
}) {
  const acts = items.some((i) => i.action != null);
  return (
    <dl className={s.kv} data-acts={acts || undefined} data-density={density} data-cols={columns === 2 && !acts ? "2" : undefined} aria-label={label} data-readonly={readOnly || undefined} aria-busy={loading || undefined}>
      {loading || error || (items.length === 0 && empty != null) ? (
        <div className={s.state}><dt className="sr-only">{label}</dt><dd className={error ? s.error : loading ? s.loading : s.empty} data-state={error ? "error" : undefined}>
          <div role={error ? "alert" : loading ? "status" : undefined}>{error || (loading ? <div className={s.skeleton} /> : empty)}</div>
        </dd></div>
      ) : items.map((i) => (
        <div
          key={i.key}
          className={s.row}
          data-readonly={i.readOnly || readOnly || undefined}
        >
          <dt className={s.label}>{i.label}</dt>
          <dd className={s.value}>{i.value}</dd>
          {acts && <dd className={s.act}>{!readOnly && !i.readOnly && i.action}</dd>}
        </div>
      ))}
    </dl>
  );
}

/** Render props passed to `StatRow`'s optional `renderLink` for router integration. */
type StatRowLinkRenderProps = {
  href: string;
  className: string;
  "aria-current"?: "page";
  children: ReactNode;
};

/** One summary count tile in a `StatRow`: label over tabular value, with optional contextual meta, urgency tone, link destination, and press handler. */
export type StatRowItem = {
  key: string;
  label: ReactNode;
  value: ReactNode;
  meta?: ReactNode;
  tone?: "warn" | "danger" | "ok" | "primary" | "muted";
  active?: boolean;
  /** Internal route path; uses `StatRow`'s `renderLink` when provided, otherwise renders a native `<a>`. */
  to?: string;
  /** Direct link URL rendered as a native `<a>`. */
  href?: string;
  onPress?: () => void;
};

/** Counts side by side in one bordered row (kit .statrow): the label over the number. Never a vanity KPI: each is a count the view acts on. */
export function StatRow({
  items,
  label,
  phoneCols,
  renderLink,
}: {
  items: readonly StatRowItem[];
  label?: string;
  phoneCols?: 2 | 3;
  /** Optional custom link renderer for internal `to` items (for example TanStack Router `<Link>`). */
  renderLink?: (item: StatRowItem, props: StatRowLinkRenderProps) => ReactNode;
}) {
  return (
    <dl className={s.stats} data-phone-cols={phoneCols} aria-label={label}>
      {items.map((i) => {
        const destination = i.to ?? i.href;
        const interactive = Boolean(destination || i.onPress);
        const linkProps: StatRowLinkRenderProps | undefined = destination
          ? {
              href: destination,
              className: s.statLink!,
              "aria-current": i.active ? "page" : undefined,
              children: i.label,
            }
          : undefined;
        return (
          <div
            key={i.key}
            className={s.stat}
            data-tone={i.tone}
            data-active={i.active || undefined}
            data-interactive={interactive || undefined}
          >
            <dt className={s.statLabel}>
              {linkProps ? (
                i.to && renderLink ? (
                  renderLink(i, linkProps)
                ) : (
                  <a
                    href={linkProps.href}
                    className={linkProps.className}
                    aria-current={linkProps["aria-current"]}
                    onClick={
                      i.onPress
                        ? (event) => {
                            if (event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
                            event.preventDefault();
                            i.onPress?.();
                          }
                        : undefined
                    }
                  >
                    {linkProps.children}
                  </a>
                )
              ) : i.onPress ? (
                <button type="button" className={s.statBtn} aria-pressed={Boolean(i.active)} onClick={i.onPress}>
                  {i.label}
                </button>
              ) : (
                i.label
              )}
            </dt>
            <dd className={s.statValue}>{i.value}</dd>
            {i.meta != null && <dd className={s.statMeta}>{i.meta}</dd>}
          </div>
        );
      })}
    </dl>
  );
}
