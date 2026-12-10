// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { modHint } from "../../lib/mod-hint";
import { PagePhase } from "../page/page-scope";
import { ActionGrid } from "./action-grid";

// `#held` draws the grid in a page the shell still holds (inert and hidden from assistive technology), until a `settle` event.
const heldAtStart = location.hash === "#held";

export function Fixture() {
  const [picked, setPicked] = useState<string[]>([]);
  const [open, setOpen] = useState(true);
  const [settled, setSettled] = useState(!heldAtStart);
  useEffect(() => {
    const settle = () => setSettled(true);
    window.addEventListener("settle", settle);
    return () => window.removeEventListener("settle", settle);
  }, []);
  return <main aria-label="Grid test">
    <output aria-label="Picked">{picked.join(" ")}</output>
    <PagePhase value={{ slot: null, settled }}>
      <div data-phase-pending={!settled || undefined} inert={!settled} aria-hidden={!settled || undefined}>
        {open && <ActionGrid label="Acts" head={null} onPick={id => setPicked(all => [...all, id])} onClose={() => setOpen(false)}
          groups={[{ title: "Place", items: [
            { id: "move", icon: null, title: "Move", desc: "Move the person", keys: "M" },
            { id: "exit", icon: null, title: "Exit", desc: "Report an exit", keys: modHint("X") },
          ] }]} />}
      </div>
    </PagePhase>
  </main>;
}
createRoot(document.getElementById("root")!).render(<Fixture />);
