// SPDX-License-Identifier: LicenseRef-Proprietary
import s from "./me.module.css";

/** Times that belong to one day, each of them whole. */
export const TimeParts = ({ parts }: { parts: readonly string[] }) => <div className={`num ${s.shift}`}>{parts.map(part => <bdi key={part}>{part}</bdi>)}</div>;
