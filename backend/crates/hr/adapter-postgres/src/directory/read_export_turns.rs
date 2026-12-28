// SPDX-License-Identifier: LicenseRef-Proprietary
//! How many downloads run beside each other, and when one loses its place.

use std::time::Duration;

use futures::SinkExt;
use futures::channel::mpsc;
use http::StatusCode;
use tokio::sync::{Semaphore, SemaphorePermit};

use crate::HrError;
use crate::rrn::govern::refused;

/// A download keeps a database connection until its reader has taken the last row, so only a few
/// run at once; the next one is told so and asks again.
static DOWNLOADS: Semaphore = Semaphore::const_new(3);
/// A reader that takes nothing for this long loses its place.
const PATIENCE: Duration = Duration::from_secs(60);

type Pieces = mpsc::Sender<Result<String, HrError>>;

pub(super) fn own_turn() -> Result<SemaphorePermit<'static>, HrError> {
    DOWNLOADS.try_acquire().map_err(|_| {
        refused(
            StatusCode::TOO_MANY_REQUESTS,
            "export_busy",
            "other downloads are running; try again in a few seconds",
        )
    })
}

/// Whether the reader is still there; an error, which breaks the file off, when it stopped taking.
pub(super) async fn hand_over(sender: &mut Pieces, piece: String) -> Result<bool, HrError> {
    within(PATIENCE, sender, piece).await
}

async fn within(patience: Duration, sender: &mut Pieces, piece: String) -> Result<bool, HrError> {
    match tokio::time::timeout(patience, sender.send(Ok(piece))).await {
        Ok(sent) => Ok(sent.is_ok()),
        Err(_) => Err(HrError::internal("the download was not read")),
    }
}

#[cfg(test)]
mod tests {
    use futures::StreamExt;

    use super::*;

    #[tokio::test]
    async fn a_reader_that_stops_loses_its_place_and_its_file_ends_in_an_error() {
        let (mut sender, reader) = mpsc::channel(1);
        let mut failed = sender.clone();
        let mut handed = 0;
        let error = loop {
            match within(Duration::from_millis(20), &mut sender, "piece".into()).await {
                Ok(there) => assert!(there),
                Err(error) => break error,
            }
            handed += 1;
            assert!(handed < 10, "it went on without a reader");
        };
        assert!(failed.try_send(Err(error)).is_ok());
        drop((sender, failed));
        let pieces = reader.collect::<Vec<_>>().await;
        assert!(pieces.last().is_some_and(Result::is_err));
    }

    #[tokio::test]
    async fn a_reader_that_left_ends_the_download_quietly() {
        let (mut sender, reader) = mpsc::channel(1);
        drop(reader);
        let there = hand_over(&mut sender, "piece".into()).await;
        assert!(matches!(there, Ok(false)));
    }
}
