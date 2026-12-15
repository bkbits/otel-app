//! 日志查询接口。
//!
//! - `GET /api/logs`：按服务、时间、级别、正文/追踪 ID、属性查询日志
//! - `GET /api/log-services`：日志中出现过的全部服务名

use axum::Json;
use axum::extract::{RawQuery, State};

use super::{ApiError, QueryParams, blocking, parse_attributes};
use crate::db;
use crate::state::AppState;

const DEFAULT_LOG_LIMIT: i64 = 1000;
const MAX_LOG_LIMIT: i64 = 5000;

/// `GET /api/log-services`
pub async fn services(State(state): State<AppState>) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = state.pool.clone();
    let services = blocking(move || db::list_log_services(&pool)).await?;
    Ok(Json(serde_json::json!({ "services": services })))
}

/// `GET /api/logs`
pub async fn logs(
    State(state): State<AppState>,
    RawQuery(raw): RawQuery,
) -> Result<Json<serde_json::Value>, ApiError> {
    let params = QueryParams::parse(raw.as_deref());
    let service = params
        .get_string("service")
        .ok_or_else(|| ApiError::BadRequest("缺少 service 参数".into()))?;

    let severity = params
        .get_all("severity")
        .into_iter()
        .map(|value| value.trim().to_ascii_uppercase())
        .filter(|value| !value.is_empty())
        .collect();

    let query = db::LogQueryParams {
        service: Some(service),
        start_ms: params.get_i64("start")?,
        end_ms: params.get_i64("end")?,
        severity,
        query: params.get_string("q"),
        trace_id: params.get_string("traceId"),
        attributes: parse_attributes(params.get_all("attr"))?,
        ascending: params.get("order") == Some("asc"),
        limit: params
            .get_i64("limit")?
            .unwrap_or(DEFAULT_LOG_LIMIT)
            .clamp(1, MAX_LOG_LIMIT),
    };

    let pool = state.pool.clone();
    let (logs, truncated) = blocking(move || db::query_logs(&pool, &query)).await?;
    Ok(Json(serde_json::json!({
        "logs": logs,
        "truncated": truncated,
    })))
}
