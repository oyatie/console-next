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

/** JSON routes from the generated API contract, on one page or every page of a context. Query strings reach factories unchanged. */
export async function mockRoute<P extends keyof paths, M extends Methods<P>>(
  target: Page | BrowserContext, method: M, path: P,
  reply: Reply<NoInfer<P>, NoInfer<M>> | ((request: Request) => Reply<NoInfer<P>, NoInfer<M>> | Promise<Reply<NoInfer<P>, NoInfer<M>>>),
) {
  const parts = path.split("/");
  await target.route(url => {
    const actual = url.pathname.split("/");
    return actual.length === parts.length && parts.every((part, i) => /^\{[^}]+\}$/.test(part) ? Boolean(actual[i]) : part === actual[i]);
  }, async route => {
    if (route.request().method().toLowerCase() !== method) return route.fallback();
    const response = typeof reply === "function" ? await reply(route.request()) : reply;
    if (!("isClosed" in target && target.isClosed())) await route.fulfill(response);
  });
}
