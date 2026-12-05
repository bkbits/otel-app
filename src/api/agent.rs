//! 分析智能体接口。
//!
//! - `GET /api/agent/status`：当前默认 provider / 模型与内置工具清单
//! - `POST /api/agent/chat`：一次问答（多轮，会话保存在服务端内存）
//! - `POST /api/agent/chat/stream`：同上的 SSE 流式版本（增量文本 + 工具进度）
//! - `POST /api/agent/reset`：清空某个会话
//! - `POST /api/agent/test`：按给定或已保存的 provider 做一次真实连通性测试

use std::convert::Infallible;
use std::time::Duration;

use axum::Json;
use axum::extract::State;
use axum::response::sse::{Event, KeepAlive, Sse};
use futures_util::{Stream, StreamExt};
use serde::Deserialize;

use super::{ApiError, blocking};
use crate::agent::{self, ChatError, Scope, tools};
use crate::settings::{self, ModelRow, ProviderRow};
use crate::state::AppState;

/// `GET /api/agent/status`
pub async fn status(State(state): State<AppState>) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = state.pool.clone();
    let default = blocking(move || settings::default_llm(&pool)).await?;
    let (provider, model) = match default {
        Some((provider, model)) => (Some(provider), Some(model)),
        None => (None, None),
    };
    let tool_count = tools::catalog().len();
    Ok(Json(serde_json::json!({
        "ready": provider.is_some() && model.is_some(),
        "providerId": provider.as_ref().map(|item| item.id),
        "providerName": provider.as_ref().map(|item| item.name.clone()),
        "providerKind": provider.as_ref().map(|item| item.kind.clone()),
        "modelId": model.as_ref().map(|item| item.id),
        "modelName": model.as_ref().map(|item| item.name.clone()),
        "modelDisplayName": model.as_ref().map(|item| display_name(item.clone())),
        "contextLength": model.as_ref().map(|item| item.context_length),
        "maxOutputTokens": model.as_ref().map(|item| item.max_output_tokens),
        "supportsImages": model.as_ref().map(|item| item.supports_images),
        "toolCount": tool_count,
        "tools": tools::catalog(),
        "systemPromptManaged": true,
        "readyReason": if provider.is_some() && model.is_some() {
            serde_json::Value::Null
        } else {
            serde_json::Value::from("尚未配置默认 provider / 模型，请先前往「模型设置」")
        },
    })))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatRequest {
    #[serde(default)]
    pub conversation_id: Option<String>,
    pub message: String,
    #[serde(default)]
    pub scope: Option<Scope>,
}

/// `POST /api/agent/chat`
pub async fn chat(
    State(state): State<AppState>,
    Json(body): Json<ChatRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let outcome = state
        .agent
        .chat(body.conversation_id, body.message, body.scope)
        .await
        .map_err(map_error)?;
    tracing::info!(
        conversation = %outcome.conversation_id,
        tools = outcome.tool_calls.len(),
        elapsed_ms = outcome.elapsed_ms,
        "分析智能体问答完成"
    );
    serde_json::to_value(outcome)
        .map(Json)
        .map_err(|err| ApiError::Internal(err.to_string()))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamRequest {
    #[serde(default)]
    pub conversation_id: Option<String>,
    pub message: String,
    #[serde(default)]
    pub scope: Option<Scope>,
    /// 思考等级：minimal/low/medium/high/xhigh/max，省略时由服务端默认
    #[serde(default)]
    pub reasoning_effort: Option<String>,
}

/// `POST /api/agent/chat/stream`：SSE 流式问答。
///
/// 事件为 `AgentStreamEvent` 的 JSON（`data:` 行），首个事件是 `start`，
/// 最后一个事件是 `done` 或 `error`。
pub async fn chat_stream(
    State(state): State<AppState>,
    Json(body): Json<StreamRequest>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ApiError> {
    let events = state
        .agent
        .chat_stream(
            body.conversation_id,
            body.message,
            body.scope,
            body.reasoning_effort,
        )
        .await
        .map_err(map_error)?;
    let stream = events.map(|event| {
        Ok::<_, Infallible>(match Event::default().json_data(&event) {
            Ok(payload) => payload,
            Err(err) => Event::default().event("error").data(format!(
                "{{\"type\":\"error\",\"message\":\"事件序列化失败: {err}\"}}"
            )),
        })
    });
    Ok(Sse::new(stream).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("keep-alive"),
    ))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResetRequest {
    pub conversation_id: String,
}

/// `POST /api/agent/reset`
pub async fn reset(
    State(state): State<AppState>,
    Json(body): Json<ResetRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let cleared = state.agent.reset(&body.conversation_id);
    Ok(Json(serde_json::json!({ "cleared": cleared })))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TestRequest {
    /// 已保存的 provider（可用其它字段覆盖）
    #[serde(default)]
    pub provider_id: Option<i64>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub base_url: Option<String>,
    /// 省略时使用已保存的密钥
    #[serde(default)]
    pub api_key: Option<String>,
    /// 省略时使用该 provider 的默认/首个模型
    #[serde(default)]
    pub model: Option<String>,
}

/// `POST /api/agent/test`：真实发起一次最小问答，验证模型可用性与工具支持。
pub async fn test(
    State(state): State<AppState>,
    Json(body): Json<TestRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = state.pool.clone();
    let provider_id = body.provider_id;
    let (saved, saved_model) = blocking(move || match provider_id {
        Some(id) => {
            let provider = settings::get_provider(&pool, id)?;
            anyhow::ensure!(provider.is_some(), "provider 不存在: {id}");
            let model = provider
                .as_ref()
                .and_then(|provider| provider.models.first())
                .cloned();
            Ok((provider, model))
        }
        None => Ok((None, None)),
    })
    .await?;

    let provider = merge_provider(saved, &body)?;
    let model = merge_model(saved_model, &body)?;
    let started = std::time::Instant::now();
    let log: tools::ToolLog = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let reply = agent::test_connection(&state.pool, &provider, &model, log)
        .await
        .map_err(map_error)?;
    Ok(Json(serde_json::json!({
        "ok": true,
        "reply": reply,
        "provider": provider.name,
        "model": model.name,
        "elapsedMs": started.elapsed().as_millis() as u64,
    })))
}

fn merge_provider(saved: Option<ProviderRow>, body: &TestRequest) -> Result<ProviderRow, ApiError> {
    let base = ProviderRow {
        id: saved.as_ref().map(|item| item.id).unwrap_or(0),
        name: saved
            .as_ref()
            .map(|item| item.name.clone())
            .unwrap_or_else(|| "未命名 provider".to_string()),
        kind: saved
            .as_ref()
            .map(|item| item.kind.clone())
            .unwrap_or_else(|| "openai".to_string()),
        base_url: saved
            .as_ref()
            .map(|item| item.base_url.clone())
            .unwrap_or_default(),
        enabled: true,
        is_default: false,
        has_key: false,
        key_hint: String::new(),
        api_key: saved
            .as_ref()
            .map(|item| item.api_key.clone())
            .unwrap_or_default(),
        models: Vec::new(),
    };
    let kind = body
        .kind
        .clone()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| base.kind.clone());
    let base_url = body
        .base_url
        .clone()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| base.base_url.clone());
    let api_key = body
        .api_key
        .clone()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| base.api_key.clone());
    if api_key.trim().is_empty() {
        return Err(ApiError::BadRequest("缺少 apiKey".into()));
    }
    Ok(ProviderRow {
        kind: settings::normalize_kind(&kind).to_string(),
        base_url,
        api_key,
        has_key: true,
        ..base
    })
}

fn merge_model(saved: Option<ModelRow>, body: &TestRequest) -> Result<ModelRow, ApiError> {
    let name = body
        .model
        .clone()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .or_else(|| saved.as_ref().map(|item| item.name.clone()))
        .ok_or_else(|| ApiError::BadRequest("缺少模型名".into()))?;
    Ok(ModelRow {
        id: saved.as_ref().map(|item| item.id).unwrap_or(0),
        display_name: name.clone(),
        context_length: saved.as_ref().map(|item| item.context_length).unwrap_or(0),
        max_output_tokens: saved
            .as_ref()
            .map(|item| item.max_output_tokens)
            .unwrap_or(0),
        supports_images: saved
            .as_ref()
            .map(|item| item.supports_images)
            .unwrap_or(false),
        is_default: false,
        name,
    })
}

fn display_name(model: ModelRow) -> String {
    if model.display_name.trim().is_empty() {
        model.name
    } else {
        model.display_name
    }
}

fn map_error(err: ChatError) -> ApiError {
    match err {
        ChatError::BadRequest(message) => ApiError::BadRequest(message),
        ChatError::NotConfigured(message) => ApiError::BadRequest(message),
        ChatError::Provider(message) => ApiError::BadGateway(message),
        ChatError::Internal(message) => ApiError::Internal(message),
    }
}
