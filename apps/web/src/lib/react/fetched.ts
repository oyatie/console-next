// SPDX-License-Identifier: LicenseRef-Proprietary
import { createElement, lazy, useState, type ComponentType } from "react";
import { chunk, localChunk } from "../chunk-guard";

/**
 * A component whose code is fetched ahead (`fetch`) and, once there, drawn in the frame that asks for it. A `lazy` one
 * shows its placeholder first even then, and React keeps a placeholder up for 300 ms: what stands under it moves late.
 */
export function fetched<P extends object>(load: () => Promise<ComponentType<P>>) {
  let ready: ComponentType<P> | undefined;
  const Later = lazy(() => chunk(load()).then(component => ({ default: component })));
  const Fetched = (props: P) => {
    const [Content] = useState<ComponentType<P>>(() => ready ?? Later);
    return createElement(Content, props);
  };
  /** A fetch that fails leaves the page as it is; the code is asked for again when the component is drawn. */
  const fetch = () => localChunk(load()).then(component => { ready = component; }, () => undefined);
  return Object.assign(Fetched, { fetch });
}
