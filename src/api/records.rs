use axum::Json;
use axum::extract::{RawQuery, State};

use super::{ApiError, QueryParams, blocking, parse_attributes};
use crate::db;
use crate::state::AppState;

const ATTRIBUTE_LIMIT: i64 = 200;
const DEFAULT_RECORD_LIMIT: i64 = 1000;
const MAX_RECORD_LIMIT: i64 = 5000;

/// `GET /api/services`
pub async fn services(State(state): State<AppState>) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = state.pool.clone();
    let services = blocking(move || db::list_services(&pool)).await?;
    Ok(Json(serde_json::json!({ "services": services })))
}

/// `GET /api/records`
pub async fn records(
    State(state): State<AppState>,
    RawQuery(raw): RawQuery,
) -> Result<Json<serde_json::Value>, ApiError> {
    let params = QueryParams::parse(raw.as_deref());
    let service = params
        .get_string("service")
        .ok_or_else(|| ApiError::BadRequest("缺少 service 参数".into()))?;

    let query = db::QueryParams {
        service,
        start_ms: params.get_i64("start")?,
        end_ms: params.get_i64("end")?,
        target: params.get_string("target"),
        operation: params.get_string("operation"),
        kind: params.get_string("type"),
        attributes: parse_attributes(params.get_all("attr"))?,
        ascending: params.get("order") == Some("asc"),
        limit: params
            .get_i64("limit")?
            .unwrap_or(DEFAULT_RECORD_LIMIT)
            .clamp(1, MAX_RECORD_LIMIT),
    };

    let pool = state.pool.clone();
    let (records, truncated) = blocking(move || db::query_records(&pool, &query)).await?;
    Ok(Json(serde_json::json!({
        "records": records,
        "truncated": truncated,
    })))
}

/// `GET /api/attribute-keys`
pub async fn attribute_keys(
    State(state): State<AppState>,
    RawQuery(raw): RawQuery,
) -> Result<Json<serde_json::Value>, ApiError> {
    let params = QueryParams::parse(raw.as_deref());
    let service = params
        .get_string("service")
        .ok_or_else(|| ApiError::BadRequest("缺少 service 参数".into()))?;
    let range = db::TimeRange {
        start_ms: params.get_i64("start")?,
        end_ms: params.get_i64("end")?,
    };

    let pool = state.pool.clone();
    let keys =
        blocking(move || db::attribute_keys(&pool, &service, &range, ATTRIBUTE_LIMIT)).await?;
    Ok(Json(serde_json::json!({ "keys": keys })))
}

/// `GET /api/attribute-values`
pub async fn attribute_values(
    State(state): State<AppState>,
    RawQuery(raw): RawQuery,
) -> Result<Json<serde_json::Value>, ApiError> {
    let params = QueryParams::parse(raw.as_deref());
    let service = params
        .get_string("service")
        .ok_or_else(|| ApiError::BadRequest("缺少 service 参数".into()))?;
    let key = params
        .get_string("key")
        .ok_or_else(|| ApiError::BadRequest("缺少 key 参数".into()))?;
    let range = db::TimeRange {
        start_ms: params.get_i64("start")?,
        end_ms: params.get_i64("end")?,
    };

    let pool = state.pool.clone();
    let values =
        blocking(move || db::attribute_values(&pool, &service, &key, &range, ATTRIBUTE_LIMIT))
            .await?;
    Ok(Json(serde_json::json!({ "values": values })))
}

/// `GET /api/suggest`
pub async fn suggest(
    State(state): State<AppState>,
    RawQuery(raw): RawQuery,
) -> Result<Json<serde_json::Value>, ApiError> {
    let params = QueryParams::parse(raw.as_deref());
    let service = params
        .get_string("service")
        .ok_or_else(|| ApiError::BadRequest("缺少 service 参数".into()))?;
    let field = params
        .get_string("field")
        .ok_or_else(|| ApiError::BadRequest("缺少 field 参数".into()))?;
    if field != "target" && field != "operation" {
        return Err(ApiError::BadRequest(format!(
            "field 仅支持 target / operation，收到: {field}"
        )));
    }
    let query = params.get_string("q");
    let limit = params.get_i64("limit")?.unwrap_or(20).clamp(1, 100);

    let pool = state.pool.clone();
    let values =
        blocking(move || db::suggest_values(&pool, &service, &field, query.as_deref(), limit))
            .await?;
    Ok(Json(serde_json::json!({ "values": values })))
}
