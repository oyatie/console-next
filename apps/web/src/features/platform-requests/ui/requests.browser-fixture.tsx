// SPDX-License-Identifier: LicenseRef-Proprietary
export const requestsHarness = `
import { createElement as e } from 'react';
import { createRoot } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { createMemoryHistory, createRootRoute, createRouter, RouterContextProvider } from '@tanstack/react-router';
import { configure, session } from '@console/api';
import { i18n, loadCatalog } from '@console/i18n';
import { ConsoleAccountMenu } from '/apps/web/src/shell/console/console-account-menu.tsx';
import '/apps/web/src/app.css';
configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => ({ id: 'staff-key', type: 'public-key' }), create: async () => null } });
const claims = { sub: 'sender', org: 'tenant', platform: location.search.includes('operator'), roles: [], read_only: false };
session.set({ access_token: 'local.' + btoa(JSON.stringify(claims)) + '.test', privacy_consent_accepted: true });
i18n.set(location.search.includes('english') ? 'en' : 'ko');
await loadCatalog();
const router = createRouter({ routeTree: createRootRoute(), history: createMemoryHistory({ initialEntries: ['/'] }) });
const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
createRoot(document.getElementById('root')).render(e(QueryClientProvider, { client },
  e(RouterContextProvider, { router }, e(ConsoleAccountMenu, { id: 'account', name: 'Morgan' }))));
`;
