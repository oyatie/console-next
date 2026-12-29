-- SPDX-License-Identifier: LicenseRef-Proprietary
AND ($8::jsonb->>'actor' IS NULL OR a.actor=($8::jsonb->>'actor')::uuid
  OR ($8::jsonb->>'actor'='00000000-0000-0000-0000-000000000000' AND a.actor_display IS NULL AND audit_actor_erased(a.actor)))
AND ($8::jsonb->>'action' IS NULL OR a.action=($8::jsonb->>'action'))
AND ($8::jsonb->>'target_type' IS NULL OR a.target_type=($8::jsonb->>'target_type'))
AND ($8::jsonb->>'from' IS NULL OR a.created_at >= (($8::jsonb->>'from')::date::timestamp AT TIME ZONE ($8::jsonb->>'time_zone')))
AND ($8::jsonb->>'to' IS NULL OR a.created_at < ((($8::jsonb->>'to')::date + 1)::timestamp AT TIME ZONE ($8::jsonb->>'time_zone')))
