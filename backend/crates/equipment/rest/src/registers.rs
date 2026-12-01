// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

#[derive(Deserialize)]
pub(super) struct RegisterPage {
    offset: Option<u32>,
    limit: Option<u16>,
    q: Option<String>,
    #[serde(default)]
    visible_only: bool,
}
impl RegisterPage {
    fn observation_scope(
        &self,
        p: &Principal,
    ) -> Result<console_kernel_core::BranchAudience, RestError> {
        if self.visible_only {
            return console_platform_authz::rental_observation_scope(p).map_err(RestError::kernel);
        }
        console_platform_authz::permit_organization(p, Feature::Equipment3rObserve)
            .map_err(RestError::kernel)?;
        Ok(p.session_branches())
    }

    fn bounds(&self) -> Result<(i64, i64), RestError> {
        if self.q.as_ref().is_some_and(|q| q.chars().count() > 160) {
            return Err(RestError::kernel(KernelError::validation(
                "search must be at most 160 characters",
            )));
        }
        let limit = self.limit.unwrap_or(200);
        if !(1..=200).contains(&limit) {
            return Err(RestError::kernel(KernelError::validation(
                "limit must be between 1 and 200",
            )));
        }
        Ok((i64::from(self.offset.unwrap_or(0)), i64::from(limit)))
    }
}

pub(super) async fn list_units(
    State(s): State<EquipmentRestState>,
    h: HeaderMap,
    Query(page): Query<RegisterPage>,
) -> Result<Json<Value>, RestError> {
    let (offset, limit) = page.bounds()?;
    let p = principal(&s, &h).await?;
    let scope = page.observation_scope(&p)?;
    Ok(Json(
        s.store
            .list_units(offset, limit, page.q.unwrap_or_default(), scope)
            .await
            .map_err(RestError::store)?,
    ))
}

pub(super) async fn unit_history(
    State(s): State<EquipmentRestState>,
    h: HeaderMap,
    Query(page): Query<RegisterPage>,
    Path(unit_id): Path<Uuid>,
) -> Result<Json<Value>, RestError> {
    let (offset, limit) = page.bounds()?;
    let p = principal(&s, &h).await?;
    let (view, branch) = s
        .store
        .unit_history(unit_id, offset, limit)
        .await
        .map_err(RestError::store)?;
    allow(&p, Feature::Equipment3rObserve, branch)?;
    Ok(Json(view))
}

pub(super) async fn list_cases(
    State(s): State<EquipmentRestState>,
    h: HeaderMap,
    Query(page): Query<RegisterPage>,
) -> Result<Json<Value>, RestError> {
    let (offset, limit) = page.bounds()?;
    let p = principal(&s, &h).await?;
    let scope = page.observation_scope(&p)?;
    Ok(Json(
        s.store
            .list_cases(offset, limit, page.q.unwrap_or_default(), scope)
            .await
            .map_err(RestError::store)?,
    ))
}
