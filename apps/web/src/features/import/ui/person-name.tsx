// SPDX-License-Identifier: LicenseRef-Proprietary
import { Link } from "@tanstack/react-router";
import s from "./import.module.css";

/**
 * A person's name; someone on file (`id`) opens in another tab, where what an import does not write is done. The link is
 * a box, not text in a line, so it has the least height of a target in a table's row.
 */
export const PersonName = ({ id, name }: { id?: string | null; name: string }) =>
  id ? <Link to="/people/$id" params={{ id }} target="_blank" rel="noopener noreferrer" className={`link ${s.cellLine}`}>{name}</Link> : name;
