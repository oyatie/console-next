// SPDX-License-Identifier: LicenseRef-Proprietary
import { Link } from "@tanstack/react-router";

/** A person's name; someone on file (`id`) opens in another tab, where what an import does not write is done. */
export const PersonName = ({ id, name }: { id?: string | null; name: string }) =>
  id ? <Link to="/people/$id" params={{ id }} target="_blank" rel="noopener noreferrer" className="link">{name}</Link> : name;
