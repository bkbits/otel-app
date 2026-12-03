use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, header};
use axum::response::{IntoResponse, Response};
use sa_token_plugin_axum::{StpUtil, TokenValue};
use serde::Deserialize;

use super::{ApiError, read_cookie};
use crate::state::AppState;

/// 前端会话 cookie 名（与 sa-token 的 token_name 一致）。
pub const COOKIE_NAME: &str = "otel_token";
const COOKIE_MAX_AGE: i64 = 86_400;

#[derive(Deserialize)]
pub struct LoginRequest {
    username: String,
    password: String,
}

/// 登录：校验用户名密码，签发 sa-token 并写入 HttpOnly Cookie。
pub async fn login(
    State(state): State<AppState>,
    Json(body): Json<LoginRequest>,
) -> Result<Response, ApiError> {
    let username = body.username.trim();
    if username.is_empty() || username != state.config.user.username {
        return Err(ApiError::Unauthorized("用户名或密码错误".into()));
    }
    if body.password != state.config.user.password {
        return Err(ApiError::Unauthorized("用户名或密码错误".into()));
    }

    let token = StpUtil::login(username).await?;
    let cookie = format!(
        "{COOKIE_NAME}={}; Path=/; HttpOnly; SameSite=Lax; Max-Age={COOKIE_MAX_AGE}",
        token.as_str()
    );
    Ok((
        [(header::SET_COOKIE, cookie)],
        Json(serde_json::json!({ "username": username })),
    )
        .into_response())
}

/// 登出：失效 token 并清除 Cookie。
pub async fn logout(headers: HeaderMap) -> Response {
    if let Some(token) = read_cookie(&headers, COOKIE_NAME) {
        let token = TokenValue::from(token.as_str());
        if let Err(err) = StpUtil::logout(&token).await {
            tracing::debug!("登出失败（可能已过期）: {err}");
        }
    }
    let cookie = format!("{COOKIE_NAME}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0");
    ([(header::SET_COOKIE, cookie)], Json(serde_json::json!({}))).into_response()
}

/// 当前会话。
pub async fn session(headers: HeaderMap) -> Result<Json<serde_json::Value>, ApiError> {
    let Some(token) = read_cookie(&headers, COOKIE_NAME) else {
        return Err(ApiError::Unauthorized("未登录".into()));
    };
    let username = StpUtil::get_login_id(&TokenValue::from(token.as_str()))
        .await
        .map_err(|_| ApiError::Unauthorized("未登录或登录已过期".into()))?;
    Ok(Json(serde_json::json!({ "username": username })))
}
