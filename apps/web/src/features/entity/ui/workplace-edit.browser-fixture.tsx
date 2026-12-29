// SPDX-License-Identifier: LicenseRef-Proprietary
// The modules the workplace edit's browser test serves in place of the real ones: a command without the network, the
// writes it would send kept on `window`, and a page that opens one sheet by its `mode`.

export const commandStub = `
import { useState } from 'react';
export function useCommand(opts) {
  const [isPending, setPending] = useState(false);
  return {
    isPending,
    error: null,
    mutate: async (v) => {
      setPending(true);
      try {
        const res = await opts.run(v, 'idem-key');
        window.announcedMsg = opts.announce?.(res, v) ?? '';
        opts.onSuccess?.(res, v);
      } finally {
        setPending(false);
      }
    },
  };
}
`;

export const entityApiStub = `
import { read } from '/apps/web/src/lib/query.ts';
export class ApiError extends Error {}
export const ENTITY_READS = [];
export const stepKey = (k, n) => k + ':' + n;
export const unserved = () => false;
export { readVersion } from '/apps/web/src/features/entity/domain/revise.ts';
export const isStale = () => false;
export const fieldIssues = () => [];
export const codesQuery = () => read('/api/v1/branches', async () => ({ items: [] }));
export const reviseInsurance = async (_key, _id, body) => { window.insuranceWrites = (window.insuranceWrites ?? 0) + 1; window.savedInsurance = body; return {}; };
export const reviseWorkplace = async (_key, workplaceId, body) => {
  window.savedBody = { workplaceId, body };
  return {};
};
`;

export const editPage = `
import { createElement as h } from 'react';
import { createRoot } from 'react-dom/client';
import { loadCatalog } from '@console/i18n';
import { WorkplaceEdit } from '/apps/web/src/features/entity/ui/workplace-edit.tsx';
import '/apps/web/src/app.css';
await loadCatalog('ko');
const params = new URLSearchParams(location.search);
const mode = params.get('mode') ?? 'first';
const field = params.get('field') ?? (mode === 'phone' || mode === 'scheduled' ? 'phone' : mode === 'name' || mode === 'draft' ? 'name' : mode === 'insurance' ? 'insurance' : 'openedOn');
const current = {
  version: 2,
  effective_from: '2026-01-01',
  name: 'Head Office',
  opened_on: mode === 'first' || mode === 'draft' ? null : mode === 'unentered' ? '2026-01-01' : '2020-01-01',
  status: 'CONTINUING',
  is_construction_site: false,
  representative_name: 'Representative A',
  mobile: { value: '+821012340000', display: '010-1234-0000' },
  email: 'place@example.com',
  address: mode === 'draft' ? null : { source: 'MANUAL_UNVERIFIED', road_addr_part1: '209 Sejong-daero, Seoul' },
};
const insured = (insurer) => ({
  insurer, version: 1, effective_from: '2026-01-01', before_first_record: false, status: insurer === 'IACI' ? 'ENDED' : 'ESTABLISHED',
  mgmt_no: { value: '12345678901', display: '12345678901' }, established_on: '2020-03-02', unit_mode: 'PART_OF', main_workplace_id: 'wp-0',
});
const w = {
  id: 'wp-1',
  registration_id: null,
  not_registered_reason: null,
  is_abstract: false,
  insurance: mode !== 'insurance' ? [] : ['NPS', 'EI', 'IACI'].map(insured),
  insurance_scheduled: mode !== 'insurance' ? [] : [{ ...insured('EI'), version: 4, effective_from: '2027-01-01', mgmt_no: { value: '12345678902', display: '123-45-67890-2' } }],
  insurance_version: mode !== 'insurance' ? 0 : 5,
  opened_on_basis: mode === 'unentered' ? 'NOT_ENTERED' : 'ENTERED',
  current,
  // Two changes were recorded for days before the state in force: neither is in force nor planned.
  newest_version: mode === 'backdated' ? 4 : undefined,
  scheduled: mode === 'scheduled' ? [{ ...current, version: 3, effective_from: '2026-04-01', name: 'Seoul HQ' }] : [],
};
const e = { id: 'ent-1', registrations: [], workplaces: [w] };
window.closedFlag = false;
createRoot(document.getElementById('root')).render(
  h(WorkplaceEdit, {
    e,
    w,
    field,
    setup: params.get('setup') !== '0',
    onClose: () => { window.closedFlag = true; },
  }),
);
`;
