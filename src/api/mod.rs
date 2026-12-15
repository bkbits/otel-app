use axum::Json;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use sa_token_plugin_axum::SaTokenError;

pub mod agent;
pub mod auth;
pub mod delete;
pub mod logs;
pub mod providers;
pub mod records;
pub mod ws;

/// 统一 API 错误。
#[derive(Debug)]
pub enum ApiError {
    BadRequest(String),
    Unauthorized(String),
    Forbidden(String),
    NotFound(String),
    Unavailable(String),
    BadGateway(String),
    Internal(String),
}

impl ApiError {
    fn parts(&self) -> (StatusCode, &str) {
        match self {
            ApiError::BadRequest(message) => (StatusCode::BAD_REQUEST, message),
            ApiError::Unauthorized(message) => (StatusCode::UNAUTHORIZED, message),
            ApiError::Forbidden(message) => (StatusCode::FORBIDDEN, message),
            ApiError::NotFound(message) => (StatusCode::NOT_FOUND, message),
            ApiError::Unavailable(message) => (StatusCode::SERVICE_UNAVAILABLE, message),
            ApiError::BadGateway(message) => (StatusCode::BAD_GATEWAY, message),
            ApiError::Internal(message) => (StatusCode::INTERNAL_SERVER_ERROR, message),
        }
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (_, message) = self.parts();
        f.write_str(message)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, message) = self.parts();
        (status, Json(serde_json::json!({ "message": message }))).into_response()
    }
}

impl From<SaTokenError> for ApiError {
    fn from(err: SaTokenError) -> Self {
        use SaTokenError::*;
        let message = err.to_string();
        match err {
            NotLogin
            | TokenNotFound
            | TokenExpired
            | TokenEmpty
            | TokenTooShort
            | TokenInactive
            | InvalidToken(_)
            | SessionNotFound
            | LoginIdNotNumber
            | AccountBanned(_)
            | AccountKickedOut
            | AccountReplaced
            | NotSafe(_)
            | SameTokenInvalid
            | BasicAuthFailed { .. }
            | SignInvalid
            | SignTimestampExpired
            | TempTokenNotFound
            | TempTokenExpired => ApiError::Unauthorized(message),

            PermissionDenied
            | PermissionDeniedDetail(_)
            | RoleDenied(_)
            | TerminalDenied { .. }
            | DisableService { .. } => ApiError::Forbidden(message),

            StorageError(_) => ApiError::Unavailable(message),

            _ => ApiError::Internal(message),
        }
    }
}

impl From<anyhow::Error> for ApiError {
    fn from(err: anyhow::Error) -> Self {
        ApiError::Internal(format!("{err:#}"))
    }
}

impl From<rusqlite::Error> for ApiError {
    fn from(err: rusqlite::Error) -> Self {
        ApiError::Internal(err.to_string())
    }
}

impl From<r2d2::Error> for ApiError {
    fn from(err: r2d2::Error) -> Self {
        ApiError::Unavailable(err.to_string())
    }
}

/// 在阻塞线程池执行数据库操作。
pub async fn blocking<T, F>(task: F) -> Result<T, ApiError>
where
    F: FnOnce() -> anyhow::Result<T> + Send + 'static,
    T: Send + 'static,
{
    let joined = tokio::task::spawn_blocking(task)
        .await
        .map_err(|err| ApiError::Internal(format!("阻塞任务异常: {err}")))?;
    joined.map_err(ApiError::from)
}

/// 解析 Cookie 头。
pub fn read_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    raw.split(';').find_map(|part| {
        let (key, value) = part.trim().split_once('=')?;
        (key.trim() == name).then(|| value.trim().to_string())
    })
}

/// 轻量 query 解析（支持重复键）。
#[derive(Debug, Default)]
pub struct QueryParams {
    pairs: Vec<(String, String)>,
}

impl QueryParams {
    pub fn parse(raw: Option<&str>) -> Self {
        let pairs = raw
            .map(|raw| {
                url::form_urlencoded::parse(raw.as_bytes())
                    .into_owned()
                    .collect()
            })
            .unwrap_or_default();
        Self { pairs }
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.pairs
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    pub fn get_all(&self, key: &str) -> Vec<&str> {
        self.pairs
            .iter()
            .filter(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
            .collect()
    }

    pub fn get_string(&self, key: &str) -> Option<String> {
        self.get(key)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    }

    pub fn get_i64(&self, key: &str) -> Result<Option<i64>, ApiError> {
        match self.get(key).filter(|value| !value.is_empty()) {
            Some(raw) => raw
                .parse::<i64>()
                .map(Some)
                .map_err(|_| ApiError::BadRequest(format!("参数 {key} 不是合法数字: {raw}"))),
            None => Ok(None),
        }
    }
}

/// 解析重复的 attr 参数（`key:value`），同 key 合并为 OR。
pub fn parse_attributes(raw: Vec<&str>) -> Result<Vec<(String, Vec<String>)>, ApiError> {
    let mut grouped: Vec<(String, Vec<String>)> = Vec::new();
    for item in raw {
        let Some((key, value)) = item.split_once(':') else {
            return Err(ApiError::BadRequest(format!(
                "属性筛选格式应为 key:value，收到: {item}"
            )));
        };
        if key.is_empty() {
            return Err(ApiError::BadRequest("属性筛选的 key 不能为空".into()));
        }
        match grouped.iter_mut().find(|(existing, _)| existing == key) {
            Some((_, values)) => values.push(value.to_string()),
            None => grouped.push((key.to_string(), vec![value.to_string()])),
        }
    }
    Ok(grouped)
}
