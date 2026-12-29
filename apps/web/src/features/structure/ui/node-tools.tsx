import { Link } from "@tanstack/react-router";
import { useCallback, useState } from "react";
import { UserPlus } from "lucide-react";
import { t } from "@console/i18n";
import { buttonClass } from "../../../ui/button/button-class";
import { CanvasToolbar } from "../../../ui/org-canvas/node-actions";
import type { View } from "../../../ui/org-canvas/use-view";
import { keepsSpot, toolsSpot, type Box, type Layout, type ToolsSpot } from "../domain/layout";

import { DetailLink } from "./detail-link";
import type { Gestures } from "../present";
import { AddUnit } from "./add-unit";

type Size = { w: number; h: number };

/** Measured full actions, or just add when space is tight, placed clear of every box. */
export function NodeTools({ box, layout, scale, view, visible, g, canEdit }: {
  box: Box;
  layout: Layout;
  scale: number;
  /** The canvas's pan and zoom: the user moving the chart places the toolbar again. */
  view: View;
  visible: Pick<Box, "x" | "y" | "w" | "h">;
  g: Gestures;
  canEdit: boolean;
}) {
  const [sizes, setSizes] = useState<Partial<Record<"full" | "compact", Size>>>({});
  // Where it was drawn, for this box, view and size: kept (with its form) while it is placed no worse, so a bar coming
  // or going never moves it; the user panning or zooming places it again.
  const [placed, setPlaced] = useState<{ at: string; compact: boolean; spot: ToolsSpot }>();
  const at = [box.x, box.y, box.w, box.h, view.x, view.y, view.zoom, sizes.full?.w, sizes.full?.h, sizes.compact?.w, sizes.compact?.h].join();
  const kept = placed?.at === at && sizes[placed.compact ? "compact" : "full"];
  const held = kept && keepsSpot(layout, placed.spot, kept.w * scale, kept.h * scale, visible) ? placed : undefined;
  const full = !held && sizes.full && toolsSpot(layout, box, scale, sizes.full.w * scale, sizes.full.h * scale, visible);
  const compact = held ? held.compact : !!full && full.overlap > 0;
  const size = sizes[compact ? "compact" : "full"];
  const spot = held?.spot ?? (size && toolsSpot(layout, box, scale, size.w * scale, size.h * scale, visible));
  if (spot && !held) setPlaced({ at, compact, spot });
  const measure = useCallback((next: Size) => {
    const key = compact ? "compact" : "full";
    setSizes(before => before[key]?.w === next.w && before[key]?.h === next.h ? before : { ...before, [key]: next });
  }, [compact]);
  const n = box.node;
  return (
    <CanvasToolbar
      anchor={{ left: spot?.x ?? box.x, top: spot?.y ?? box.y }}
      ready={!!spot}
      onSize={measure}
      label={t("structure.tools.label", { name: n.name })}
    >
      {canEdit && !n.locked && <AddUnit n={n} icon={compact} onAdd={() => g.add(n)} />}
      {!compact && <DetailLink n={n} className={buttonClass("ghost")} />}
      {/* Registering people is the other half of setup (#21): straight from the place they work, prefilled. */}
      {!compact && canEdit && (n.kind === "site" || n.kind === "dept") && n.unitId && (
        <Link to="/people/new" search={{ unit: n.unitId }} className={buttonClass("ghost")} aria-label={t("structure.tools.registerLabel", { name: n.name })}>
          <UserPlus size={14} aria-hidden />
          {t("structure.tools.register")}
        </Link>
      )}
    </CanvasToolbar>
  );
}
