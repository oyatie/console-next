import type { InlineUnitValues } from "../../../reference/org/api";
import type { Structure } from "../domain/model";
import type { ChartState } from "./use-chart-state";
import { NameBox } from "./name-box";
import { SiteSlot } from "./site-slot";
import { RootActions } from "./root-actions";
import type { Rect } from "../../../ui/org-canvas/use-view";

/**
 * The fields and next steps drawn over the chart in its layer (outside the tree role, so the tree holds only its
 * boxes): the add box under a parent, the rename box over a box, and a legal entity's 「first workplace」 slot.
 */
export function ChartEditors({ s, c, zoom, visible, pending, onHeight, onAdd, onRename }: {
  s: Structure;
  zoom: number;
  visible: Rect;
  /** The last applied batch: a new one opens a fresh, empty add box for the next name. */
  batch?: string;
  c: ChartState;
  pending: boolean;
  /** The open editor's height as its text and controls make it. */
  onHeight: (height: number) => void;
  onAdd: (parentId: string, name: string, values: InlineUnitValues, done: () => void) => void;
  onRename: (id: string, name: string, values: InlineUnitValues, at: number) => void;
}) {
  if (s.readOnly) return null;
  const setup = s.phase === "SETUP";
  const renamed = c.renaming ? c.shown.get(c.renaming) : undefined;
  const parent = renamed?.node.parentId ? s.byId.get(renamed.node.parentId) : undefined;
  // The keyboard goes back to the box the editor was opened from.
  const leave = (id: string, close: () => void) => {
    document.getElementById(`node-${id}`)?.focus({ preventScroll: true });
    close();
  };
  return (
    <>
      {c.L.boxes.map((b) =>
        b.slot ? <SiteSlot key={`slot:${b.node.id}`} box={b} />
        : b.ghost ? <NameBox key={`add:${b.node.id}`} box={b} parent={b.node} setup={setup} asOf={s.asOf} pending={pending} onHeight={onHeight} onSubmit={(name, date, done) => onAdd(b.node.id, name, date, done)} onCancel={() => leave(b.node.id, () => c.setAdding(null))} />
        : null,
      )}
      {!s.readOnly && !s.root.locked && c.focus.kind === "tenant" && c.shown.get(s.root.id) && <RootActions box={c.shown.get(s.root.id)!} zoom={zoom} visible={visible} setup={s.phase === "SETUP"} />}
      {renamed && parent && (
        <NameBox key={`ren:${renamed.node.id}`} box={renamed} parent={parent} renaming={renamed.node} setup={setup} asOf={s.asOf} pending={pending} onHeight={onHeight} onSubmit={(name, date, _done, at) => onRename(renamed.node.id, name, date, at)} onCancel={() => leave(renamed.node.id, () => c.setRenaming(null))} />
      )}
    </>
  );
}
