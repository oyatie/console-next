// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useState } from "react";

/**
 * `value` as it stood when nothing was being pressed. For a line that comes or goes as a field is left: were it to move
 * the page between a press and its release, the button would be gone from under the finger and the press lost.
 */
export function useAfterPress<T>(value: T): T {
  const [shown, setShown] = useState(value);
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout>;
    const release = new AbortController();
    const show = () => { timer = setTimeout(() => setShown(value)); };
    if (document.querySelector(":active")) for (const end of ["pointerup", "pointercancel"]) addEventListener(end, show, release);
    else show();
    return () => (release.abort(), clearTimeout(timer));
  }, [value]);
  return shown;
}
