// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

/// Query string for the list endpoint. Bare scalars so a browser can drive it;
/// converted into the store's typed [`ListEvidenceObjectsQuery`].
#[derive(Debug, Default, Deserialize)]
pub(super) struct ListQuery {
    #[serde(default)]
    q: Option<String>,
    #[serde(default)]
    source_type: Option<EvidenceSourceType>,
    #[serde(default)]
    source_id: Option<String>,
    #[serde(default)]
    admissibility_status: Option<AdmissibilityStatus>,
    #[serde(default)]
    legal_hold_state: Option<LegalHoldState>,
    #[serde(default)]
    custody_stage: Option<CustodyStage>,
    #[serde(default)]
    classification: Option<EvidenceClassification>,
    #[serde(default)]
    limit: Option<i64>,
    #[serde(default)]
    offset: Option<i64>,
    #[serde(default)]
    as_of: Option<String>,
    #[serde(default)]
    cursor: Option<String>,
}

impl TryFrom<ListQuery> for ListEvidenceObjectsQuery {
    type Error = KernelError;

    fn try_from(value: ListQuery) -> Result<Self, Self::Error> {
        let as_of = value
            .as_of
            .as_deref()
            .map(|raw| {
                raw.parse::<i64>()
                    .map_err(|_| KernelError::validation("as_of must be a register sequence"))
            })
            .transpose()?;
        let cursor = value
            .cursor
            .as_deref()
            .map(decode_register_cursor)
            .transpose()?;
        Ok(Self {
            q: value.q,
            source_type: value.source_type,
            source_id: value.source_id,
            admissibility_status: value.admissibility_status,
            legal_hold_state: value.legal_hold_state,
            custody_stage: value.custody_stage,
            classification: value.classification,
            limit: value.limit,
            offset: value.offset,
            as_of,
            cursor,
        })
    }
}

pub(super) fn decode_register_cursor(raw: &str) -> Result<EvidenceObjectCursor, KernelError> {
    use base64::Engine as _;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(raw)
        .map_err(|_| KernelError::validation("cursor is not valid base64url"))?;
    serde_json::from_slice(&bytes).map_err(|_| KernelError::validation("cursor payload is invalid"))
}

pub(super) fn encode_register_cursor(cursor: &EvidenceObjectCursor) -> Result<String, KernelError> {
    use base64::Engine as _;
    let bytes = serde_json::to_vec(cursor)
        .map_err(|_| KernelError::internal("EV cursor serialization failed"))?;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes))
}

#[derive(Debug, Serialize)]
pub(super) struct EvidenceObjectPageResponse {
    items: Vec<console_docs_application::EvidenceObjectView>,
    limit: i64,
    offset: i64,
    total: i64,
    as_of: i64,
    next_cursor: Option<String>,
}

impl TryFrom<EvidenceObjectPage> for EvidenceObjectPageResponse {
    type Error = KernelError;

    fn try_from(page: EvidenceObjectPage) -> Result<Self, Self::Error> {
        Ok(Self {
            items: page.items,
            limit: page.limit,
            offset: page.offset,
            total: page.total,
            as_of: page.as_of,
            next_cursor: page
                .next_cursor
                .as_ref()
                .map(encode_register_cursor)
                .transpose()?,
        })
    }
}

pub(super) async fn list_objects(
    State(state): State<DocsRestState>,
    headers: HeaderMap,
    Query(query): Query<ListQuery>,
) -> Result<Json<EvidenceObjectPageResponse>, RestError> {
    authorize(&state, &headers, Feature::EvidenceAttach).await?;
    let page = state
        .docs
        .list_objects(query.try_into().map_err(RestError::from_kernel)?)
        .await
        .map_err(RestError::from_docs)?;
    Ok(Json(page.try_into().map_err(RestError::from_kernel)?))
}

pub(super) async fn get_object(
    State(state): State<DocsRestState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<EvidenceObjectDetail>, RestError> {
    authorize(&state, &headers, Feature::EvidenceAttach).await?;
    let detail = state
        .docs
        .get_object(EvidenceObjectId::from_uuid(id))
        .await
        .map_err(RestError::from_docs)?
        .ok_or_else(|| RestError::from_kernel(KernelError::not_found("EV object was not found")))?;
    Ok(Json(detail))
}
