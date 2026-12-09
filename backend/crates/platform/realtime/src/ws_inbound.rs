// SPDX-License-Identifier: LicenseRef-Proprietary
//! Per-connection inbound WebSocket frame rate limiter.

use std::time::Duration;

use axum::extract::ws::Message;
use tokio::time::Instant;

/// Maximum inbound client WebSocket frames admitted per rate-limit window.
pub const MAX_WS_INBOUND_FRAMES_PER_WINDOW: u32 = 30;
/// Fixed-window duration for the inbound WebSocket frame rate limiter.
pub const WS_INBOUND_RATE_WINDOW: Duration = Duration::from_secs(10);
/// RFC 6455 close code 1008 (Policy Violation) for inbound rate-limit breaches.
pub const WS_CLOSE_POLICY_VIOLATION: u16 = 1008;
pub(crate) const WS_CLOSE_RATE_LIMIT_REASON: &str = "inbound frame rate limit exceeded";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InboundDecision {
    Continue,
    CloseClean,
    PolicyViolation,
}

#[derive(Debug)]
pub(crate) struct InboundFrameLimiter {
    window_start: Instant,
    count: u32,
    max_frames: u32,
    window: Duration,
}

impl InboundFrameLimiter {
    pub(crate) fn new(now: Instant) -> Self {
        Self::with_limits(
            now,
            MAX_WS_INBOUND_FRAMES_PER_WINDOW,
            WS_INBOUND_RATE_WINDOW,
        )
    }

    pub(crate) fn with_limits(now: Instant, max_frames: u32, window: Duration) -> Self {
        Self {
            window_start: now,
            count: 0,
            max_frames,
            window,
        }
    }

    pub(crate) fn evaluate(
        &mut self,
        incoming: Option<Result<Message, axum::Error>>,
        now: Instant,
    ) -> InboundDecision {
        match incoming {
            None | Some(Err(_)) | Some(Ok(Message::Close(_))) => InboundDecision::CloseClean,
            Some(Ok(
                Message::Text(_) | Message::Binary(_) | Message::Ping(_) | Message::Pong(_),
            )) => {
                if self.admit(now) {
                    InboundDecision::Continue
                } else {
                    InboundDecision::PolicyViolation
                }
            }
        }
    }

    fn admit(&mut self, now: Instant) -> bool {
        if now.saturating_duration_since(self.window_start) >= self.window {
            self.window_start = now;
            self.count = 0;
        }
        if self.count >= self.max_frames {
            return false;
        }
        self.count += 1;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_normal_ping_pong_and_data_frames_up_to_cap_then_rejects() {
        let start = Instant::now();
        let mut limiter = InboundFrameLimiter::new(start);
        for i in 0..MAX_WS_INBOUND_FRAMES_PER_WINDOW {
            let msg = match i % 4 {
                0 => Message::Ping(Vec::new().into()),
                1 => Message::Pong(Vec::new().into()),
                2 => Message::Text("ok".into()),
                _ => Message::Binary(Vec::new().into()),
            };
            assert_eq!(
                limiter.evaluate(Some(Ok(msg)), start),
                InboundDecision::Continue
            );
        }
        assert_eq!(
            limiter.evaluate(Some(Ok(Message::Text("flood".into()))), start),
            InboundDecision::PolicyViolation
        );
        // Close frames still terminate cleanly even at the limit.
        assert_eq!(
            limiter.evaluate(Some(Ok(Message::Close(None))), start),
            InboundDecision::CloseClean
        );
    }

    #[test]
    fn window_resets_after_interval_so_steady_traffic_stays_open() {
        let start = Instant::now();
        let mut limiter = InboundFrameLimiter::with_limits(start, 2, WS_INBOUND_RATE_WINDOW);
        assert_eq!(
            limiter.evaluate(Some(Ok(Message::Ping(Vec::new().into()))), start),
            InboundDecision::Continue
        );
        assert_eq!(
            limiter.evaluate(Some(Ok(Message::Pong(Vec::new().into()))), start),
            InboundDecision::Continue
        );
        assert_eq!(
            limiter.evaluate(Some(Ok(Message::Ping(Vec::new().into()))), start),
            InboundDecision::PolicyViolation
        );
        let next_window = start + WS_INBOUND_RATE_WINDOW;
        assert_eq!(
            limiter.evaluate(Some(Ok(Message::Ping(Vec::new().into()))), next_window),
            InboundDecision::Continue
        );
    }

    #[test]
    fn transport_errors_and_eof_close_cleanly() {
        let start = Instant::now();
        let mut limiter = InboundFrameLimiter::new(start);
        assert_eq!(limiter.evaluate(None, start), InboundDecision::CloseClean);
        assert_eq!(
            limiter.evaluate(Some(Err(axum::Error::new("frame too big"))), start),
            InboundDecision::CloseClean
        );
    }
}
