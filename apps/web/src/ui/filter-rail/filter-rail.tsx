// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState, type ReactNode } from "react";
import { ChevronDown, ChevronRight, SlidersHorizontal } from "lucide-react";
import { Button, Check, IconButton } from "../button/button";
import s from "./filter-rail.module.css";

export type FilterRailTreeNode = {
  id: string;
  label: ReactNode;
  checked: boolean;
  count?: number | string;
  expanded?: boolean;
  expandLabel?: string;
  onToggleExpand?: () => void;
  onChange: (checked: boolean) => void;
  children?: readonly FilterRailTreeNode[];
};

const canOpen = (node: FilterRailTreeNode) => Boolean(node.children?.length && node.onToggleExpand);

type FilterRailGroup = {
  id: string;
  title: ReactNode;
  items: readonly {
    id: string;
    label: ReactNode;
    checked: boolean;
    count?: number | string;
    onChange: (checked: boolean) => void;
  }[];
};

type FilterRailProps = {
  label: string;
  toggleLabel: string;
  activeCount?: number;
  phoneTools?: ReactNode;
  org?: {
    title: ReactNode;
    all?: { label: ReactNode; checked: boolean; onChange: (checked: boolean) => void };
    nodes: readonly FilterRailTreeNode[];
    /** Below the groups, for a screen whose own facets come first. */
    last?: boolean;
  };
  groups?: readonly FilterRailGroup[];
  reset?: { label: string; disabled?: boolean; onReset: () => void };
};

/** One place and, opened, those under it. `aligned`: a sibling opens, so this label keeps the room of its arrow. */
function TreeNode({ node, aligned }: { node: FilterRailTreeNode; aligned: boolean }) {
  const opens = canOpen(node);
  return (
    <li className={s.node}>
      <div className={s.nodeRow}>
        {opens ? (
          <IconButton
            size="sm"
            className={s.chevBtn}
            label={node.expandLabel ?? String(node.label)}
            aria-expanded={Boolean(node.expanded)}
            onClick={node.onToggleExpand}
          >
            {node.expanded ? <ChevronDown size={13} aria-hidden="true" /> : <ChevronRight size={13} aria-hidden="true" />}
          </IconButton>
        ) : aligned ? (
          <bdi className={s.chevSpacer} aria-hidden="true" />
        ) : null}
        <div className={s.checkWrap}>
          <Check checked={node.checked} onChange={node.onChange} count={node.count}>
            <bdi title={typeof node.label === "string" ? node.label : undefined}>{node.label}</bdi>
          </Check>
        </div>
      </div>
      {node.expanded && node.children && node.children.length > 0 ? (
        <ul className={s.children}>
          {node.children.map(child => <TreeNode key={child.id} node={child} aligned={node.children!.some(canOpen)} />)}
        </ul>
      ) : null}
    </li>
  );
}

/** Left-hand facet and hierarchy filter rail that collapses into a compact phone disclosure under 768px. */
export function FilterRail({ label, toggleLabel, activeCount = 0, phoneTools, org, groups = [], reset }: FilterRailProps) {
  const [phoneOpen, setPhoneOpen] = useState(false);

  const facets = groups.map(group => (
    <section key={group.id} className={s.section}>
      <div className={s.heading}>{group.title}</div>
      <ul className={s.groupList}>
        {group.items.map(item => (
          <li key={item.id} className={s.groupItem}>
            <Check checked={item.checked} onChange={item.onChange} count={item.count}>
              {item.label}
            </Check>
          </li>
        ))}
      </ul>
    </section>
  ));

  return (
    <nav className={s.rail} aria-label={label} data-open={phoneOpen || undefined}>
      <div className={s.phoneBar}>
        <div className={s.phoneBarStart}>
          <Button
            variant="secondary"
            size="sm"
            aria-expanded={phoneOpen}
            onClick={() => setPhoneOpen(open => !open)}
          >
            <SlidersHorizontal size={13} aria-hidden="true" />
            <bdi>{toggleLabel}</bdi>
            {activeCount > 0 ? <bdi className={s.badge}>{activeCount}</bdi> : null}
          </Button>
          {reset && activeCount > 0 ? (
            <Button variant="ghost" size="sm" disabled={reset.disabled} onClick={reset.onReset}>
              {reset.label}
            </Button>
          ) : null}
        </div>
        {phoneTools ? <div className={s.phoneTools}>{phoneTools}</div> : null}
      </div>

      <div className={s.body}>
        {org?.last ? facets : null}
        {org ? (
          <section className={s.section} aria-label={typeof org.title === "string" ? org.title : undefined}>
            <div className={s.heading}>{org.title}</div>
            {org.all ? (
              <div className={s.allRow}>
                <Check checked={org.all.checked} onChange={org.all.onChange}>
                  {org.all.label}
                </Check>
              </div>
            ) : null}
            <ul className={s.tree}>
              {org.nodes.map(node => <TreeNode key={node.id} node={node} aligned />)}
            </ul>
          </section>
        ) : null}

        {org?.last ? null : facets}
      </div>

      {reset ? (
        <div className={s.foot}>
          <Button variant="secondary" size="sm" className={s.resetBtn} disabled={reset.disabled} onClick={reset.onReset}>
            {reset.label}
          </Button>
        </div>
      ) : null}
    </nav>
  );
}
