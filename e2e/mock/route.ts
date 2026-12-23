// SPDX-License-Identifier: LicenseRef-Proprietary
import type { BrowserContext, Page, Request } from "@playwright/test";
import type { components, paths } from "@console/api";

type Method = "get" | "post" | "put" | "patch" | "delete" | "head" | "options";
type Methods<P extends keyof paths> = { [M in Method]: paths[P][M] extends { responses: object } ? M : never }[Method];
type Responses<P extends keyof paths, M extends Methods<P>> = paths[P][M] extends { responses: infer R } ? R : never;
type Json<R> = R extends { content: { "application/json": infer J } } ? J : never;
type Reply<P extends keyof paths, M extends Methods<P> = Methods<P>> = {
  // A response with no content (204) replies with its status alone.
  [S in keyof Responses<P, M> & number]: [Json<Responses<P, M>[S]>] extends [never] ? { status: S } : { status: S; json: Json<Responses<P, M>[S]> }
}[keyof Responses<P, M> & number] |
  // Middleware can refuse or shed any operation, using the generated common error envelope.
  { status: 403 | 503; json: components["schemas"]["ErrorBody"] };

/** Static paths mocked on each page or context, per method: they win over a path parameter, as in the server's router. */
const statics = new WeakMap<Page | BrowserContext, Set<string>>();

/**
 * JSON routes from the generated API contract, on one page or every page of a context. Query strings reach factories unchanged.
 * A path parameter never answers a path mocked as a static route for its method on the same page or context, whichever came
 * first (`/employees/{id}` leaves `/employees/facets` to its own route).
 */
export async function mockRoute<P extends keyof paths, M extends Methods<P>>(
  target: Page | BrowserContext, method: M, path: P,
  reply: Reply<NoInfer<P>, NoInfer<M>> | ((request: Request) => Reply<NoInfer<P>, NoInfer<M>> | Promise<Reply<NoInfer<P>, NoInfer<M>>>),
) {
  const parts = path.split("/");
  const param = (part: string) => /^\{[^}]+\}$/.test(part);
  const templated = parts.some(param);
  if (!templated) statics.set(target, (statics.get(target) ?? new Set()).add(`${method} ${path}`));
  await target.route(url => {
    const actual = url.pathname.split("/");
    return actual.length === parts.length && parts.every((part, i) => param(part) ? Boolean(actual[i]) : part === actual[i]);
  }, async route => {
    const request = route.request();
    if (request.method().toLowerCase() !== method) return route.fallback();
    if (templated && statics.get(target)?.has(`${method} ${new URL(request.url()).pathname}`)) return route.fallback();
    const response = typeof reply === "function" ? await reply(request) : reply;
    if (!("isClosed" in target && target.isClosed())) await route.fulfill(response);
  });
}
