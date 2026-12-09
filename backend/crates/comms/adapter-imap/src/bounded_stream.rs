// SPDX-License-Identifier: LicenseRef-Proprietary
//! Hard per-command transport read budget for IMAP streams.
//!
//! Protects worker memory against servers that ignore RFC 3501 partial
//! `BODY.PEEK[]<0.N>` bounds and attempt to stream unbounded literals.

use std::fmt;
use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::task::{Context, Poll};

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

pub(crate) const RESPONSE_TOO_LARGE_MSG: &str = "imap_response_too_large";

/// Shared read-budget handle paired with a [`BoundedImapStream`].
///
/// When `remaining` is `u64::MAX`, reads are uncapped. Calling [`arm`]
/// installs a hard byte ceiling for the lifetime of the returned guard.
#[derive(Clone, Debug)]
pub(crate) struct ReadBudget {
    remaining: Arc<AtomicU64>,
    exceeded: Arc<AtomicBool>,
}

impl ReadBudget {
    pub(crate) fn new() -> Self {
        Self {
            remaining: Arc::new(AtomicU64::new(u64::MAX)),
            exceeded: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Arm a per-operation read budget, automatically disarmed on drop so
    /// timeouts, cancellations, or errors never leak a stale budget.
    pub(crate) fn arm(&self, max_bytes: u64) -> ReadBudgetGuard {
        self.exceeded.store(false, Ordering::Release);
        self.remaining.store(max_bytes, Ordering::Release);
        ReadBudgetGuard {
            budget: self.clone(),
        }
    }

    pub(crate) fn was_exceeded(&self) -> bool {
        self.exceeded.load(Ordering::Acquire)
    }
}

pub(crate) struct ReadBudgetGuard {
    budget: ReadBudget,
}

impl Drop for ReadBudgetGuard {
    fn drop(&mut self) {
        self.budget.remaining.store(u64::MAX, Ordering::Release);
    }
}

/// Transport wrapper enforcing a shared per-command [`ReadBudget`].
pub(crate) struct BoundedImapStream<T> {
    inner: T,
    budget: ReadBudget,
}

impl<T> BoundedImapStream<T> {
    pub(crate) fn new(inner: T) -> (Self, ReadBudget) {
        let budget = ReadBudget::new();
        (
            Self {
                inner,
                budget: budget.clone(),
            },
            budget,
        )
    }
}

impl<T: fmt::Debug> fmt::Debug for BoundedImapStream<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BoundedImapStream")
            .field("remaining", &self.budget.remaining.load(Ordering::Relaxed))
            .field("exceeded", &self.budget.exceeded.load(Ordering::Relaxed))
            .finish_non_exhaustive()
    }
}

impl<T: AsyncRead + Unpin> AsyncRead for BoundedImapStream<T> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        let limit = this.budget.remaining.load(Ordering::Acquire);
        if limit == 0 {
            this.budget.exceeded.store(true, Ordering::Release);
            return Poll::Ready(Err(io::Error::new(
                io::ErrorKind::InvalidData,
                RESPONSE_TOO_LARGE_MSG,
            )));
        }
        let before = buf.filled().len();
        let poll = Pin::new(&mut this.inner).poll_read(cx, buf);
        if let Poll::Ready(Ok(())) = &poll {
            let read = (buf.filled().len() - before) as u64;
            if read > 0 && limit < u64::MAX {
                if read > limit {
                    this.budget.remaining.store(0, Ordering::Release);
                    this.budget.exceeded.store(true, Ordering::Release);
                    return Poll::Ready(Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        RESPONSE_TOO_LARGE_MSG,
                    )));
                }
                this.budget.remaining.store(limit - read, Ordering::Release);
            }
        }
        poll
    }
}

impl<T: AsyncWrite + Unpin> AsyncWrite for BoundedImapStream<T> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.get_mut().inner).poll_write(cx, buf)
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_shutdown(cx)
    }

    fn poll_write_vectored(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.get_mut().inner).poll_write_vectored(cx, bufs)
    }

    fn is_write_vectored(&self) -> bool {
        self.inner.is_write_vectored()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn budget_allows_exact_cap_and_aborts_on_next_byte() {
        let (client, mut server) = tokio::io::duplex(1024);
        let (mut stream, budget) = BoundedImapStream::new(client);
        server.write_all(&[b'x'; 20]).await.unwrap();
        drop(server);

        let guard = budget.arm(10);
        let mut buf = [0u8; 10];
        stream.read_exact(&mut buf).await.unwrap();
        assert!(!budget.was_exceeded());

        let mut extra = [0u8; 1];
        let err = stream.read(&mut extra).await.unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        assert_eq!(err.to_string(), RESPONSE_TOO_LARGE_MSG);
        assert!(budget.was_exceeded());

        // Dropping the guard disarms the cap for subsequent reads.
        drop(guard);
        let n = stream.read(&mut buf).await.unwrap();
        assert_eq!(n, 10);
    }
}
