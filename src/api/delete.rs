use axum::Json;
use axum::extract::State;
use serde::Deserialize;

use super::{ApiError, blocking};
use crate::db;
use crate::state::AppState;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteRequest {
    /// 为空表示所有服务
    pub service: Option<String>,
    /// "range" | "before"
    pub mode: String,
    pub start: Option<i64>,
    pub end: Option<i64>,
    pub before: Option<i64>,
}

/// `POST /api/delete`：按服务 + 时间条件删除数据。
pub async fn delete_data(
    State(state): State<AppState>,
    Json(body): Json<DeleteRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let mode = match body.mode.as_str() {
        "range" => {
            let start_ms = body
                .start
                .ok_or_else(|| ApiError::BadRequest("mode=range 需要 start".into()))?;
            let end_ms = body
                .end
                .ok_or_else(|| ApiError::BadRequest("mode=range 需要 end".into()))?;
            if start_ms > end_ms {
                return Err(ApiError::BadRequest("start 不能晚于 end".into()));
            }
            db::DeleteMode::Range { start_ms, end_ms }
        }
        "before" => {
            let before_ms = body
                .before
                .ok_or_else(|| ApiError::BadRequest("mode=before 需要 before".into()))?;
            db::DeleteMode::Before { before_ms }
        }
        other => {
            return Err(ApiError::BadRequest(format!(
                "mode 仅支持 range / before，收到: {other}"
            )));
        }
    };

    let params = db::DeleteParams {
        service: body.service.filter(|value| !value.is_empty()),
        mode,
    };
    let pool = state.pool.clone();
    let deleted = blocking(move || {
        let records = db::delete_records(&pool, &params)?;
        let logs = db::delete_logs(&pool, &params)?;
        Ok(records + logs)
    })
    .await?;
    tracing::info!(deleted, "删除遥测数据");

    Ok(Json(serde_json::json!({ "deleted": deleted })))
}
