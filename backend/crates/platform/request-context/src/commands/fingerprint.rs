// SPDX-License-Identifier: LicenseRef-Proprietary
use crate::body_media::BodyMedia;
use serde_json::Value;
use std::borrow::Cow;

pub(super) fn for_body(bytes: &[u8], media: BodyMedia) -> Cow<'_, [u8]> {
    // Uploads bind the exact wire representation, even when the bytes are valid JSON.
    if media != BodyMedia::Json {
        return Cow::Borrowed(bytes);
    }
    let Ok(mut body) = serde_json::from_slice::<Value>(bytes) else {
        return Cow::Borrowed(bytes);
    };
    if let Some(object) = body.as_object_mut() {
        object.remove("step_up");
    }
    body.sort_all_objects();
    Cow::Owned(body.to_string().into_bytes())
}

#[cfg(test)]
mod tests {
    use super::BodyMedia;
    #[test]
    fn fingerprint_ignores_proof_but_binds_actual_inputs() {
        assert_eq!(
            super::for_body(
                br#"{"a":1,"step_up":{"ceremony_id":"old"}}"#,
                BodyMedia::Json
            ),
            super::for_body(
                br#"{"step_up":{"ceremony_id":"new"},"a":1}"#,
                BodyMedia::Json
            )
        );
        assert_ne!(
            super::for_body(br#"{"a":1}"#, BodyMedia::Json),
            super::for_body(br#"{"a":2}"#, BodyMedia::Json)
        );
    }

    #[test]
    fn non_json_commands_bind_the_wire_representation_at_any_size() {
        let bytes = br#"{ "x": 1 }"#;
        for media in [
            BodyMedia::Text,
            BodyMedia::Other,
            BodyMedia::Unspecified,
            BodyMedia::JsonBaseSubtype,
        ] {
            assert_eq!(super::for_body(bytes, media).as_ref(), bytes);
        }
        assert_eq!(
            super::for_body(bytes, BodyMedia::Json).as_ref(),
            br#"{"x":1}"#
        );
    }
}
