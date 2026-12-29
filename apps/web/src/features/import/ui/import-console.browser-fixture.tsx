// SPDX-License-Identifier: LicenseRef-Proprietary

/** The import page on a router of its own, with the app's styles. The test answers its requests. */
export const CONSOLE_PAGE = `
import { createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { createHashHistory, createRootRoute, createRoute, createRouter, Outlet, RouterProvider } from '@tanstack/react-router';
import { configure } from '@console/api';
import { loadCatalog } from '@console/i18n';
import { ImportConsole } from '/apps/web/src/features/import/ui/import-console.tsx';
import '/apps/web/src/app.css';
configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
await loadCatalog('ko');
const root = createRootRoute({ component: Outlet });
const app = createRoute({ getParentRoute: () => root, id: 'app', component: Outlet });
const page = createRoute({ getParentRoute: () => app, path: '/people/import', validateSearch: (s) => s, component: ImportConsole });
const people = createRoute({ getParentRoute: () => app, path: '/people', component: Outlet });
const router = createRouter({ routeTree: root.addChildren([app.addChildren([page, people])]), history: createHashHistory() });
createRoot(document.getElementById('root')).render(
  createElement(QueryClientProvider, { client: new QueryClient({ defaultOptions: { queries: { retry: false } } }) },
    createElement(RouterProvider, { router })));
`;
