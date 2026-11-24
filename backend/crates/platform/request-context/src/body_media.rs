// SPDX-License-Identifier: LicenseRef-Proprietary
//! The request media type selects both command fingerprinting and body admission.

use axum::body::{Bytes, HttpBody};
use axum::extract::rejection::MissingJsonContentType;
use axum::extract::{FromRequest, Request};
use axum::http::{HeaderMap, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BodyMedia {
    Json,
    Unspecified,
    Text,
    // Axum also accepts application/json with a non-JSON structured suffix.
    // Keep its wire fingerprint and reserve for the possible JSON extractor.
    JsonBaseSubtype,
    Other,
}

impl BodyMedia {
    pub fn from_headers(headers: &HeaderMap) -> Self {
        let Some(header) = headers.get(header::CONTENT_TYPE) else {
            return Self::Unspecified;
        };
        let Ok(media) = header.to_str() else {
            return Self::Other;
        };
        let media = media.split(';').next().unwrap_or_default().trim();
        let Some((family, subtype)) = media.split_once('/') else {
            return Self::Other;
        };
        let (base, suffix) = subtype.rsplit_once('+').unwrap_or((subtype, ""));
        if family.eq_ignore_ascii_case("application") {
            if subtype.eq_ignore_ascii_case("json") || suffix.eq_ignore_ascii_case("json") {
                Self::Json
            } else if base.eq_ignore_ascii_case("json") {
                Self::JsonBaseSubtype
            } else {
                Self::Other
            }
        } else if media.eq_ignore_ascii_case("text/plain") {
            Self::Text
        } else {
            Self::Other
        }
    }
}

fn accepts_json(request: &Request) -> bool {
    request.body().is_end_stream() || BodyMedia::from_headers(request.headers()) == BodyMedia::Json
}

/// JSON wire bytes for handlers that verify a signature or accept an empty command.
pub struct JsonBytes(pub Bytes);

impl<S: Send + Sync> FromRequest<S> for JsonBytes {
    type Rejection = Response;

    async fn from_request(request: Request, state: &S) -> Result<Self, Self::Rejection> {
        if !accepts_json(&request) {
            return Err(MissingJsonContentType::default().into_response());
        }
        Bytes::from_request(request, state)
            .await
            .map(Self)
            .map_err(IntoResponse::into_response)
    }
}

/// Applies the same media contract to a router that handles JSON commands exclusively.
pub async fn require_json_body(request: Request, next: Next) -> Response {
    if accepts_json(&request) {
        next.run(request).await
    } else {
        MissingJsonContentType::default().into_response()
    }
}
