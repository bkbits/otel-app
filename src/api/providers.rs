//! 模型服务商（provider）与模型的配置接口。
//!
//! - `GET /api/providers`：全部 provider（含模型）、默认 provider / 默认模型
//! - `POST /api/providers`：新增
//! - `PUT /api/providers/{id}`：更新（模型列表全量同步；`apiKey` 省略表示不改密钥）
//! - `DELETE /api/providers/{id}`：删除
//! - `POST /api/settings/defaults`：设置默认 provider 与默认模型

use axum::Json;
use axum::extract::{Path, State};
use serde::Deserialize;

use super::{ApiError, blocking};
use crate::settings::{self, ProviderInput};
use crate::state::AppState;

/// `GET /api/providers`
pub async fn list(State(state): State<AppState>) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = state.pool.clone();
    let providers = blocking(move || settings::list_providers(&pool)).await?;
    let default_provider_id = providers
        .iter()
        .find(|provider| provider.is_default)
        .map(|provider| provider.id);
    let default_model_id = providers
        .iter()
        .find(|provider| provider.is_default)
        .and_then(|provider| provider.models.iter().find(|model| model.is_default))
        .map(|model| model.id);
    Ok(Json(serde_json::json!({
        "providers": providers,
        "defaultProviderId": default_provider_id,
        "defaultModelId": default_model_id,
    })))
}

/// `POST /api/providers`
pub async fn create(
    State(state): State<AppState>,
    Json(body): Json<ProviderInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    validate(&body)?;
    let pool = state.pool.clone();
    let id = blocking(move || settings::create_provider(&pool, &body)).await?;
    tracing::info!(provider_id = id, "新增 provider");
    Ok(Json(serde_json::json!({ "id": id })))
}

/// `PUT /api/providers/{id}`
pub async fn update(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(body): Json<ProviderInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    validate(&body)?;
    let pool = state.pool.clone();
    let found = blocking(move || settings::get_provider(&pool, id)).await?;
    if found.is_none() {
        return Err(ApiError::NotFound(format!("provider 不存在: {id}")));
    }
    let pool = state.pool.clone();
    blocking(move || settings::update_provider(&pool, id, &body)).await?;
    Ok(Json(serde_json::json!({ "id": id })))
}

/// `DELETE /api/providers/{id}`
pub async fn remove(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = state.pool.clone();
    let found = blocking(move || settings::get_provider(&pool, id)).await?;
    if found.is_none() {
        return Err(ApiError::NotFound(format!("provider 不存在: {id}")));
    }
    let pool = state.pool.clone();
    blocking(move || settings::delete_provider(&pool, id)).await?;
    tracing::info!(provider_id = id, "删除 provider");
    Ok(Json(serde_json::json!({})))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DefaultsRequest {
    pub provider_id: i64,
    #[serde(default)]
    pub model_id: Option<i64>,
}

/// `POST /api/settings/defaults`：设置默认 provider 与默认模型。
pub async fn set_defaults(
    State(state): State<AppState>,
    Json(body): Json<DefaultsRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = state.pool.clone();
    let provider_id = body.provider_id;
    let model_id = body.model_id;
    blocking(move || settings::set_defaults(&pool, provider_id, model_id)).await?;
    Ok(Json(serde_json::json!({})))
}

fn validate(body: &ProviderInput) -> Result<(), ApiError> {
    if body.name.trim().is_empty() {
        return Err(ApiError::BadRequest("名称不能为空".into()));
    }
    if body.models.iter().any(|model| model.name.trim().is_empty()) {
        return Err(ApiError::BadRequest("模型名不能为空".into()));
    }
    Ok(())
}
