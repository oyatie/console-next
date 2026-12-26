// SPDX-License-Identifier: LicenseRef-Proprietary
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, expect, test, vi } from "vitest";
import { ApiError } from "@console/api";
import { useDownload } from "./download";

const saved = vi.hoisted(() => [] as [Blob, string][]);
vi.mock("../download", () => ({ saveFile: (blob: Blob, name: string) => { saved.push([blob, name]); } }));
beforeEach(() => { saved.length = 0; });

function capture(read: () => Promise<Blob>) {
  const client = new QueryClient();
  let download!: ReturnType<typeof useDownload>;
  function Probe({ collect }: { collect: (value: typeof download) => void }) {
    collect(useDownload(read, "form.xlsx"));
    return null;
  }
  renderToStaticMarkup(createElement(QueryClientProvider, { client }, createElement(Probe, { collect: (value) => { download = value; } })));
  const last = () => client.getMutationCache().getAll().at(-1)?.state;
  return { download, last };
}

// A download changes nothing on the server: however the last one failed, the next press asks again.
test.each([
  ["a dropped connection", new TypeError("Failed to fetch")],
  ["a server that is away", new ApiError(503, "service_unavailable", "")],
])("after %s the same button downloads", async (_what, failure) => {
  const blob = new Blob(["xlsx"]);
  const read = vi.fn<() => Promise<Blob>>().mockRejectedValueOnce(failure).mockResolvedValueOnce(blob);
  const { download, last } = capture(read);
  download.start();
  await vi.waitFor(() => expect(last()).toMatchObject({ status: "error", error: failure }));
  expect(saved).toEqual([]);
  download.start();
  await vi.waitFor(() => expect(saved).toEqual([[blob, "form.xlsx"]]));
  expect(read).toHaveBeenCalledTimes(2);
  // The file itself is not kept in memory once it is saved.
  await vi.waitFor(() => expect(last()?.status ?? "success").toBe("success"));
  expect(last()?.data).toBeUndefined();
});
