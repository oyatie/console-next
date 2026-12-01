// SPDX-License-Identifier: LicenseRef-Proprietary
use super::{
    AVAILABILITY_MAX_CHARS, BADGE_MAX_CHARS, CONDITION_LABEL_MAX_CHARS, CreateListingRequest,
    DESCRIPTION_MAX_CHARS, KernelError, LOCATION_MAX_CHARS, MODEL_NAME_MAX_CHARS,
    MODEL_NAME_MIN_CHARS, MODEL_YEAR_MAX, MODEL_YEAR_MIN, RestError, USAGE_LABEL_MAX_CHARS,
    UpdateListingRequest, validate_bounded_text,
};

/// Bound an optional integer to `[min, max]`, returning a 422 when out of range
/// so a present value never surfaces as a raw DB CHECK violation (500). Absent
/// values pass.
fn validate_int_range(
    value: Option<i64>,
    min: i64,
    max: i64,
    field: &str,
) -> Result<(), RestError> {
    if let Some(v) = value
        && !(min..=max).contains(&v)
    {
        return Err(RestError::from_kernel(KernelError::validation(format!(
            "{field} must be between {min} and {max}"
        ))));
    }
    Ok(())
}

/// Validate the create-listing body against the migration 0043 CHECKs, mapping
/// any out-of-bounds value to a 422 before the write.
pub(super) fn validate_create_listing(body: &CreateListingRequest) -> Result<(), RestError> {
    if body.model_name.trim().chars().count() < MODEL_NAME_MIN_CHARS {
        return Err(RestError::from_kernel(KernelError::validation(
            "model_name is required",
        )));
    }
    validate_bounded_text(&body.model_name, MODEL_NAME_MAX_CHARS, "model_name")
        .map_err(RestError::from_kernel)?;
    validate_listing_text_bounds(
        body.badge.as_deref(),
        body.usage_label.as_deref(),
        body.condition_label.as_deref(),
        body.availability.as_deref(),
        body.location.as_deref(),
        body.description.as_deref(),
    )?;
    validate_int_range(body.price_won, 0, i64::MAX, "price_won")?;
    validate_int_range(body.capacity_milli, 1, i64::MAX, "capacity_milli")?;
    validate_int_range(
        body.model_year.map(i64::from),
        i64::from(MODEL_YEAR_MIN),
        i64::from(MODEL_YEAR_MAX),
        "model_year",
    )?;
    validate_int_range(body.usage_hours.map(i64::from), 0, i64::MAX, "usage_hours")?;
    Ok(())
}

/// Validate the present (`Some` / `Some(Some(_))`) fields on an update body
/// against the same migration 0043 CHECKs. Absent or explicit-null clears are
/// not bound (an explicit null clears a nullable column).
pub(super) fn validate_update_listing(body: &UpdateListingRequest) -> Result<(), RestError> {
    if let Some(model_name) = &body.model_name {
        let trimmed = model_name.trim();
        if trimmed.chars().count() < MODEL_NAME_MIN_CHARS {
            return Err(RestError::from_kernel(KernelError::validation(
                "model_name is required",
            )));
        }
        validate_bounded_text(model_name, MODEL_NAME_MAX_CHARS, "model_name")
            .map_err(RestError::from_kernel)?;
    }
    for (change, max, field) in [
        (&body.badge, BADGE_MAX_CHARS, "badge"),
        (&body.usage_label, USAGE_LABEL_MAX_CHARS, "usage_label"),
        (
            &body.condition_label,
            CONDITION_LABEL_MAX_CHARS,
            "condition_label",
        ),
        (&body.availability, AVAILABILITY_MAX_CHARS, "availability"),
        (&body.location, LOCATION_MAX_CHARS, "location"),
        (&body.description, DESCRIPTION_MAX_CHARS, "description"),
    ] {
        if let Some(Some(text)) = change {
            validate_bounded_text(text, max, field).map_err(RestError::from_kernel)?;
        }
    }
    if let Some(Some(price)) = body.price_won {
        validate_int_range(Some(price), 0, i64::MAX, "price_won")?;
    }
    if let Some(Some(capacity)) = body.capacity_milli {
        validate_int_range(Some(capacity), 1, i64::MAX, "capacity_milli")?;
    }
    if let Some(Some(year)) = body.model_year {
        validate_int_range(
            Some(i64::from(year)),
            i64::from(MODEL_YEAR_MIN),
            i64::from(MODEL_YEAR_MAX),
            "model_year",
        )?;
    }
    if let Some(Some(hours)) = body.usage_hours {
        validate_int_range(Some(i64::from(hours)), 0, i64::MAX, "usage_hours")?;
    }
    Ok(())
}

/// Bound the optional listing text fields shared by create/update against the
/// migration 0043 `char_length` CHECKs. Counts the raw persisted text.
fn validate_listing_text_bounds(
    badge: Option<&str>,
    usage_label: Option<&str>,
    condition_label: Option<&str>,
    availability: Option<&str>,
    location: Option<&str>,
    description: Option<&str>,
) -> Result<(), RestError> {
    for (value, max, field) in [
        (badge, BADGE_MAX_CHARS, "badge"),
        (usage_label, USAGE_LABEL_MAX_CHARS, "usage_label"),
        (
            condition_label,
            CONDITION_LABEL_MAX_CHARS,
            "condition_label",
        ),
        (availability, AVAILABILITY_MAX_CHARS, "availability"),
        (location, LOCATION_MAX_CHARS, "location"),
        (description, DESCRIPTION_MAX_CHARS, "description"),
    ] {
        if let Some(text) = value {
            validate_bounded_text(text, max, field).map_err(RestError::from_kernel)?;
        }
    }
    Ok(())
}
