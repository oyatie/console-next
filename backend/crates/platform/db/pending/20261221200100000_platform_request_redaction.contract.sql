-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — only the runtime role may call the redaction function.
-- contract-of: 20261221200100000
SET LOCAL lock_timeout = '2s';
REVOKE ALL ON FUNCTION platform_request_redact(UUID, UUID, UUID, UUID) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION platform_request_redact(UUID, UUID, UUID, UUID) TO console_rt;
