// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { Ahead, part } from "../../../lib/react/part";
import { useKeys } from "../../../lib/react/use-keys";

const Search = part(() => import("./people-search").then(m => m.PeopleSearch));
const LATER = [Search.ahead];

/** ⌘K (find and go) and ? (the key map) on the people screens. The page keeps only the keys; what they open comes once it is drawn. */
export function PeopleJump() {
  const [open, setOpen] = useState<"jump" | "keys" | null>(null);
  const [q, setQ] = useState("");
  useKeys({
    "people.find": e => {
      // On the people screens ⌘K is this people search (E1-jump: employee-number aliases, the person's own acts); the shell's jump
      // palette, listening on the way back up, does not open a second dialog over it.
      e.stopPropagation();
      setQ("");
      setOpen("jump");
    },
    "people.keys": () => setOpen("keys"),
  }, { capture: true });
  return <><Ahead of={LATER} />{open && <Search frame={null} open={open} q={q} onQuery={setQ} onClose={() => setOpen(null)} />}</>;
}
