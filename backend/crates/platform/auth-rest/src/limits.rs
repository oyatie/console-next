use time::Duration;

pub(crate) const GROUP_ADMIN_TENANT_CONTEXT_TTL: Duration = Duration::minutes(15);

/// How long a first code lives when the issuer names no time, for an account that is
/// more than a plain employee login (that one: `issue_first_sign_in_tx`). The same day
/// as for an invitation: whoever hands out a code must not have to know where it was issued.
pub(crate) const DEFAULT_OTP_TTL: Duration = Duration::hours(24);
/// A code that one operations holder has mailed to the other. It opens every door of the
/// company and is read at once.
pub(crate) const OPS_PEER_RESET_OTP_TTL: Duration = Duration::hours(4);
/// Upper bound on a caller-specified OTP TTL; rejects absurd values. Tightened to
/// 24h (from 30d): no legitimate first sign-in needs a code that outlives a day.
pub(crate) const MAX_OTP_TTL: Duration = Duration::hours(24);

/// Lifetime of a cross-device passkey-enrollment HANDOFF code. Deliberately SHORT
/// (5 min, distinct from an admin-issued code): the handoff is minted by the user for
/// themselves and scanned onto a second device within seconds, so a tight window
/// keeps the leaked-code blast radius minimal for this credential-handoff path.
pub(crate) const ENROLL_HANDOFF_TTL: Duration = Duration::minutes(5);

/// Lifetime of a desktop-login QR handoff. The QR approve token and desktop poll
/// token are separate bearer secrets; both expire quickly like enrollment QR.
pub(crate) const DEVICE_LOGIN_HANDOFF_TTL: Duration = Duration::minutes(5);

/// Per-client-IP cap per window on unauthenticated auth endpoints that take a
/// guessable secret (OTP redeem, signup). Passkey login start and device login
/// use the NAT-sized caps in [`RateLimitEndpoint::limits`] instead.
pub(crate) const RATE_LIMIT_PER_IP: i64 = 10;
/// Per-device cap per window (device id is optional and client-controlled).
pub(crate) const RATE_LIMIT_PER_DEVICE: i64 = 10;
/// Global per-endpoint cap per window — defense-in-depth against distributed
/// guessing across many IPs/devices.
pub(crate) const RATE_LIMIT_GLOBAL: i64 = 100;
/// Per-caller cap per window on admin credential actions (OTP issue, reset),
/// which mint sign-in codes for other users.
pub(crate) const RATE_LIMIT_PER_CALLER: i64 = 10;
/// Per-caller cap per window on saving a recovery address, which mails that address.
pub(crate) const RATE_LIMIT_RECOVERY_CONTACT: i64 = 3;
/// Per-IP cap per window on passkey login start and device-login start. Sized
/// for a whole office behind one NAT address (hundreds of people signing in at
/// 9am); a start only mints a challenge, so it guards nothing guessable.
pub(crate) const RATE_LIMIT_LOGIN_START_PER_IP: i64 = 300;
/// Cap per window on FAILED passkey login finishes for one credential from one
/// client address. Only failures count, and they count per address, so junk
/// finishes naming someone's (public) credential id lock out only the sender.
pub(crate) const RATE_LIMIT_PER_CREDENTIAL: i64 = 30;
/// Cap per window on identifier-first sign-in starts for one normalised
/// identifier (decisions #33), counted the same for unknown identifiers so a 429
/// says nothing about the account. A person retrying stays far below it.
pub(crate) const RATE_LIMIT_PER_IDENTIFIER: i64 = 20;
/// Per-refresh-family cap per window. Refresh tokens are 256-bit secrets, so the
/// limit bounds one session's churn (a runaway client), never an office's IP.
pub(crate) const RATE_LIMIT_PER_REFRESH_FAMILY: i64 = 60;

/// Display metadata limit shared by registration, rename and the client policy read.
pub(crate) const PASSKEY_LABEL_MAX_LENGTH: usize = 80;
