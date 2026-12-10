import { realpathSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { defineConfig, searchForWorkspaceRoot, type Plugin } from "vite";
import react from "@vitejs/plugin-react";
import { fontPolicy } from "./font-policy.ts";
import { assetSecurity } from "./asset-security.ts";
import postcss from "../../postcss.config.mjs";

// Same-origin: the backend has no CORS layer and the refresh cookie is SameSite=Strict,
// so dev proxies /api (incl. the /api/v1/ws upgrade) and prod serves both from one host.
const backend = process.env.CONSOLE_BACKEND ?? "http://127.0.0.1:8090";
// Mocked browser runs preview with CONSOLE_BACKEND=none: an API request no test route answered, or a held one that still
// reaches the server as its page closes, gets an immediate 501 here instead of a proxy error against no backend.
const noBackend: Plugin = {
  name: "no-backend",
  configurePreviewServer(server) {
    server.middlewares.use("/api", (_req, res) => {
      res.writeHead(501, { "content-type": "application/json" }).end(JSON.stringify({ error: { code: "unmocked_request", message: "No backend in a mocked run" } }));
    });
  },
};
// A worktree may link its packages from another checkout's node_modules; serve their real files too (the fonts).
// On a checkout with its own node_modules this is the workspace's own folder again.
const deps = dirname(realpathSync(resolve(import.meta.dirname, "../../node_modules/pretendard")));

export default defineConfig({
  plugins: [react(), fontPolicy(), assetSecurity(), ...(backend === "none" ? [noBackend] : [])],
  css: { postcss },
  // The backend CSP allows fonts/images only from 'self' (no data: URIs), so never inline assets.
  build: {
    assetsInlineLimit: 0, manifest: true,
    rolldownOptions: {
      output: { codeSplitting: { groups: [
        { name: "initial", tags: ["$initial"] },
        // Field feedback shares the controls chunk to avoid separate gzip overhead on wizard routes.
        { name: "controls", test: /src[\\/]ui[\\/](banner|button(?![\\/]segmented)|chip|disabled-reason|error-summary|field|skeleton|step-line)([\\/.])/ },
      ] } },
      // Keep shared chunks separate when splitting conditional forms.
      experimental: { chunkOptimization: { avoidRedundantChunkLoads: false } },
    },
  },
  // CONSOLE_WEB_PORT: an E2E slot other than 0 (e2e/slot.ts) serves on its own port, with its own dep cache
  // so two dev servers in one worktree never race on the same optimizer output.
  cacheDir: resolve(import.meta.dirname, `../../.cache/vite-${process.env.CONSOLE_WEB_PORT ?? "dev"}`),
  server: { fs: { allow: [searchForWorkspaceRoot(process.cwd()), deps] }, port: Number(process.env.CONSOLE_WEB_PORT ?? 5173), strictPort: true, proxy: { "/api": { target: backend, ws: true }, "/__e2e": { target: backend } } },
});
