// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { expect, test } from "vitest";
import { opening } from "../opening";
import { invalidatePaths, read } from "../query";
import { useReadOnOpen } from "./arrival";

test("an answer read ahead is drawn where the console opens; on a later visit, or after a change, the screen waits for a new one", async () => {
  const path = "/api/v1/employees";
  const client = new QueryClient({ defaultOptions: { queries: { staleTime: 30_000 } } });
  await client.prefetchQuery(read(path, async () => "read ahead"));
  function Screen() {
    const { isPending, data, isFetching } = useReadOnOpen(read(path, async () => "new"));
    return `${isPending ? "waiting" : data}${isFetching ? ", asked again" : ""}`;
  }
  const opened = () => renderToStaticMarkup(<QueryClientProvider client={client}><Screen /></QueryClientProvider>);
  try {
    expect(opened()).toBe("read ahead");
    opening.first = false;
    expect(opened()).toBe("waiting, asked again");
    opening.first = true;
    await Promise.all(invalidatePaths(client, [path]));
    expect(opened()).toBe("waiting, asked again");
  } finally { opening.first = true; client.clear(); }
});
