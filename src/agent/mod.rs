//! 分析智能体运行时：按默认 provider / 模型构建 rig Agent，管理多轮会话。
//!
//! - 系统提示词固定由后端拼装（[`prompt`]），前端不可覆盖；
//! - 内置工具见 [`tools`]，全部作用于本系统的遥测数据库；
//! - 会话历史保存在内存中（进程级），按条数上限裁剪且不破坏 tool-call 配对。

pub mod prompt;
pub mod tools;

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use futures_util::StreamExt;
use rig::Agent;
use rig::agent::MultiTurnStreamItem;
use rig::completion::{Effort, GenerationOptions, Message, OnUnsupported, Reasoning};
use rig::conversation::pairing;
use rig::driver::DynModel;
use rig::operation::Completion;
use rig::providers::anthropic::AnthropicConfig;
use rig::providers::anthropic::wire::ANTHROPIC;
use rig::providers::openai::OpenAIConfig;
use rig::providers::openai::wire::OPENAI;
use rig::streaming::{Item as StreamItem, StreamEvent};
use tokio::sync::mpsc;

use crate::db::Pool;
use crate::settings::{self, ModelRow, ProviderRow};
use tools::ToolLog;

/// 单次会话保留的历史消息上限（超出后从最早处裁剪，且不切断 tool 调用配对）。
const MAX_HISTORY: usize = 40;
/// 单次问答允许的最大工具调用轮数。
const MAX_TURNS: usize = 12;
/// 流式事件的通道容量（消费端为 SSE 连接，写满即反压）。
const STREAM_BUFFER: usize = 64;

/// 智能体调用错误。
#[derive(Debug, thiserror::Error)]
pub enum ChatError {
    /// 请求参数不合法
    #[error("{0}")]
    BadRequest(String),
    /// 尚未配置可用的 provider / 模型
    #[error("{0}")]
    NotConfigured(String),
    /// 模型服务商返回错误
    #[error("{0}")]
    Provider(String),
    #[error("{0}")]
    Internal(String),
}

/// 请求附带的数据范围（用户在页面上正在查看的服务与时间区间）。
#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Scope {
    pub service: Option<String>,
    pub start_ms: Option<i64>,
    pub end_ms: Option<i64>,
}

/// 一次问答的结果。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatOutcome {
    pub conversation_id: String,
    pub reply: String,
    pub provider: String,
    pub model: String,
    pub elapsed_ms: u64,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub total_tokens: Option<u64>,
    pub reasoning_tokens: Option<u64>,
    pub tool_calls: Vec<tools::ToolCallRecord>,
}

/// 流式问答的事件（SSE 载荷，`type` 字段区分）。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum AgentStreamEvent {
    /// 流开始：本次会话 id 与使用的 provider / 模型
    Start {
        conversation_id: String,
        provider: String,
        model: String,
    },
    /// 推理增量
    Reasoning { text: String },
    /// 正文增量
    Delta { text: String },
    /// 某个工具开始执行
    ToolStarted {
        name: String,
        args: serde_json::Value,
    },
    /// 一次工具调用执行完成
    Tool { record: tools::ToolCallRecord },
    /// 整轮完成：回复全文与用量
    Done {
        conversation_id: String,
        reply: String,
        provider: String,
        model: String,
        elapsed_ms: u64,
        input_tokens: Option<u64>,
        output_tokens: Option<u64>,
        total_tokens: Option<u64>,
        reasoning_tokens: Option<u64>,
        tool_calls: Vec<tools::ToolCallRecord>,
    },
    /// 失败，流随即结束
    Error { message: String },
}

/// 分析智能体运行时（放在 [`crate::state::AppState`] 中共享）。
pub struct AgentRuntime {
    pool: Pool,
    conversations: Arc<Mutex<HashMap<String, Vec<Message>>>>,
    seq: AtomicU64,
}

impl AgentRuntime {
    pub fn new(pool: Pool) -> Self {
        Self {
            pool,
            conversations: Arc::new(Mutex::new(HashMap::new())),
            seq: AtomicU64::new(1),
        }
    }

    /// 一次问答：加载历史 → 运行 Agent → 回写历史。
    pub async fn chat(
        &self,
        conversation_id: Option<String>,
        message: String,
        scope: Option<Scope>,
    ) -> Result<ChatOutcome, ChatError> {
        let message = message.trim().to_string();
        if message.is_empty() {
            return Err(ChatError::BadRequest("消息不能为空".into()));
        }
        let started = std::time::Instant::now();

        let (provider, model) = settings::default_llm(&self.pool)
            .map_err(|err| ChatError::Internal(format!("{err:#}")))?
            .ok_or_else(|| {
                ChatError::NotConfigured(
                    "尚未配置模型：请先在「模型设置」中添加并启用 provider，并设置默认 provider 与默认模型"
                        .into(),
                )
            })?;

        let conversation_id = conversation_id
            .filter(|id| !id.trim().is_empty())
            .unwrap_or_else(|| self.next_id());
        let mut history = self
            .conversations
            .lock()
            .map(|store| store.get(&conversation_id).cloned().unwrap_or_default())
            .unwrap_or_default();

        let log: ToolLog = Arc::new(Mutex::new(Vec::new()));
        let agent =
            build_agent(&self.pool, &provider, &model, log.clone()).map_err(ChatError::Internal)?;

        let prompt = with_scope(&message, scope.as_ref());
        let response = agent
            .chat(Message::user(prompt), &mut history)
            .await
            .map_err(|err| ChatError::Provider(format!("模型调用失败: {err}")))?;

        trim_history(&mut history);
        if let Ok(mut store) = self.conversations.lock() {
            store.insert(conversation_id.clone(), history);
        }

        let tool_calls = log.lock().map(|log| log.clone()).unwrap_or_default();
        let reply = response.output();
        let usage = response.usage;
        Ok(ChatOutcome {
            conversation_id,
            reply,
            provider: provider.name,
            model: display_name(&model),
            elapsed_ms: started.elapsed().as_millis() as u64,
            input_tokens: usage.input_tokens,
            output_tokens: usage.output_tokens,
            total_tokens: usage.total_tokens,
            reasoning_tokens: usage.reasoning_tokens,
            tool_calls,
        })
    }

    /// 流式问答：校验与配置加载失败直接返回错误；开始后的事件（含失败）全部走流。
    pub async fn chat_stream(
        &self,
        conversation_id: Option<String>,
        message: String,
        scope: Option<Scope>,
        reasoning_effort: Option<String>,
    ) -> Result<impl futures_util::Stream<Item = AgentStreamEvent> + Send + use<>, ChatError> {
        let message = message.trim().to_string();
        if message.is_empty() {
            return Err(ChatError::BadRequest("消息不能为空".into()));
        }
        let effort = match reasoning_effort.as_deref().map(str::trim) {
            None | Some("") => None,
            Some(level) => Some(parse_effort(level).ok_or_else(|| {
                ChatError::BadRequest(format!(
                    "不支持的思考等级: {level}（可选 minimal/low/medium/high/xhigh/max）"
                ))
            })?),
        };

        let (provider, model) = settings::default_llm(&self.pool)
            .map_err(|err| ChatError::Internal(format!("{err:#}")))?
            .ok_or_else(|| {
                ChatError::NotConfigured(
                    "尚未配置模型：请先在「模型设置」中添加并启用 provider，并设置默认 provider 与默认模型"
                        .into(),
                )
            })?;

        let conversation_id = conversation_id
            .filter(|id| !id.trim().is_empty())
            .unwrap_or_else(|| self.next_id());
        let history = self
            .conversations
            .lock()
            .map(|store| store.get(&conversation_id).cloned().unwrap_or_default())
            .unwrap_or_default();

        let (tx, rx) = mpsc::channel(STREAM_BUFFER);
        let task = StreamTask {
            pool: self.pool.clone(),
            conversations: self.conversations.clone(),
            conversation_id,
            history,
            prompt: with_scope(&message, scope.as_ref()),
            provider,
            model,
            effort,
            log: Arc::new(Mutex::new(Vec::new())),
            started: std::time::Instant::now(),
            tx,
        };
        tokio::spawn(task.run());
        Ok(receiver_stream(rx))
    }

    /// 清空某个会话的历史（不存在时返回 false）。
    pub fn reset(&self, conversation_id: &str) -> bool {
        self.conversations
            .lock()
            .map(|mut store| store.remove(conversation_id).is_some())
            .unwrap_or(false)
    }

    fn next_id(&self) -> String {
        let seq = self.seq.fetch_add(1, Ordering::Relaxed);
        format!("{:x}{:04x}", crate::model::now_ns(), seq & 0xffff)
    }
}

/// 流式问答后台任务的状态（构建后交给 `tokio::spawn`）。
struct StreamTask {
    pool: Pool,
    conversations: Arc<Mutex<HashMap<String, Vec<Message>>>>,
    conversation_id: String,
    history: Vec<Message>,
    prompt: String,
    provider: ProviderRow,
    model: ModelRow,
    effort: Option<Effort>,
    log: ToolLog,
    started: std::time::Instant,
    tx: mpsc::Sender<AgentStreamEvent>,
}

impl StreamTask {
    async fn run(self) {
        let Self {
            pool,
            conversations,
            conversation_id,
            mut history,
            prompt,
            provider,
            model,
            effort,
            log,
            started,
            tx,
        } = self;
        let model_label = display_name(&model);
        if tx
            .send(AgentStreamEvent::Start {
                conversation_id: conversation_id.clone(),
                provider: provider.name.clone(),
                model: model_label.clone(),
            })
            .await
            .is_err()
        {
            return;
        }

        let agent = match build_agent(&pool, &provider, &model, log.clone()) {
            Ok(agent) => agent,
            Err(err) => return send_error(&tx, err).await,
        };
        let mut runner = agent.prompt(Message::user(prompt)).history(history.clone());
        if let Some(effort) = effort {
            runner = runner.options(
                GenerationOptions::new()
                    .reasoning(Reasoning::Effort(effort))
                    // 模型/网关不支持该等级时跳过，而不是整个请求失败
                    .on_unsupported(OnUnsupported::Ignore),
            );
        }

        let mut stream = runner.stream();
        let mut emitted = 0usize;
        let mut response = None;
        while let Some(item) = stream.next().await {
            let result = match item {
                Ok(MultiTurnStreamItem::StreamAssistantItem(StreamItem::Event(
                    StreamEvent::Text { text, .. },
                ))) => tx.send(AgentStreamEvent::Delta { text }).await,
                Ok(MultiTurnStreamItem::StreamAssistantItem(StreamItem::Event(
                    StreamEvent::Reasoning { text, .. },
                ))) => tx.send(AgentStreamEvent::Reasoning { text }).await,
                Ok(MultiTurnStreamItem::ToolExecutionStarted { tool_call }) => {
                    tx.send(AgentStreamEvent::ToolStarted {
                        name: tool_call.function.name.to_string(),
                        args: serde_json::Value::Object(tool_call.function.arguments.clone()),
                    })
                    .await
                }
                Ok(MultiTurnStreamItem::ToolResultItem { .. })
                | Ok(MultiTurnStreamItem::ToolResult { .. })
                | Ok(MultiTurnStreamItem::ToolExecutionCommitted { .. }) => {
                    send_new_tools(&tx, &log, &mut emitted).await
                }
                Ok(MultiTurnStreamItem::FinalResponse(item)) => {
                    response = Some(item);
                    Ok(())
                }
                Ok(_) => Ok(()),
                Err(err) => return send_error(&tx, format!("模型调用失败: {err}")).await,
            };
            if result.is_err() {
                return; // 客户端已断开
            }
        }

        if send_new_tools(&tx, &log, &mut emitted).await.is_err() {
            return;
        }
        let Some(response) = response else {
            return send_error(&tx, "模型未返回最终结果".into()).await;
        };

        history.extend(response.messages().iter().cloned());
        trim_history(&mut history);
        if let Ok(mut store) = conversations.lock() {
            store.insert(conversation_id.clone(), history);
        }
        let usage = response.usage;
        let tool_calls = log.lock().map(|log| log.clone()).unwrap_or_default();
        let _ = tx
            .send(AgentStreamEvent::Done {
                conversation_id,
                reply: response.output(),
                provider: provider.name,
                model: model_label,
                elapsed_ms: started.elapsed().as_millis() as u64,
                input_tokens: usage.input_tokens,
                output_tokens: usage.output_tokens,
                total_tokens: usage.total_tokens,
                reasoning_tokens: usage.reasoning_tokens,
                tool_calls,
            })
            .await;
    }
}

/// 把事件通道包装成流（消费端断开后通道关闭，流随之结束）。
fn receiver_stream(
    receiver: mpsc::Receiver<AgentStreamEvent>,
) -> impl futures_util::Stream<Item = AgentStreamEvent> + Send + 'static {
    futures_util::stream::unfold(receiver, |mut receiver| async move {
        receiver.recv().await.map(|event| (event, receiver))
    })
}

/// 取出发送工具日志中尚未推送的记录（日志只追加，故用下标作游标）。
async fn send_new_tools(
    tx: &mpsc::Sender<AgentStreamEvent>,
    log: &ToolLog,
    emitted: &mut usize,
) -> Result<(), mpsc::error::SendError<AgentStreamEvent>> {
    let mut pending = Vec::new();
    if let Ok(records) = log.lock() {
        while *emitted < records.len() {
            pending.push(records[*emitted].clone());
            *emitted += 1;
        }
    }
    for record in pending {
        tx.send(AgentStreamEvent::Tool { record }).await?;
    }
    Ok(())
}

/// 以错误事件结束流。
async fn send_error(tx: &mpsc::Sender<AgentStreamEvent>, message: String) {
    let _ = tx.send(AgentStreamEvent::Error { message }).await;
}

/// 解析思考等级（白名单，与 rig 的 `Effort` 一致）。
fn parse_effort(value: &str) -> Option<Effort> {
    match value.trim().to_ascii_lowercase().as_str() {
        "minimal" => Some(Effort::Minimal),
        "low" => Some(Effort::Low),
        "medium" => Some(Effort::Medium),
        "high" => Some(Effort::High),
        "xhigh" => Some(Effort::XHigh),
        "max" => Some(Effort::Max),
        _ => None,
    }
}

fn display_name(model: &ModelRow) -> String {
    if model.display_name.trim().is_empty() {
        model.name.clone()
    } else {
        model.display_name.clone()
    }
}

/// 按 provider / 模型做一次真实的最小问答，用于连通性与工具支持自检。
pub async fn test_connection(
    pool: &Pool,
    provider: &ProviderRow,
    model: &ModelRow,
    log: ToolLog,
) -> Result<String, ChatError> {
    let agent = build_agent(pool, provider, model, log).map_err(ChatError::Internal)?;
    let response = agent
        .prompt("连通性测试：请只回复 pong，不要调用任何工具。")
        .await
        .map_err(|err| ChatError::Provider(format!("模型调用失败: {err}")))?;
    Ok(response.output())
}

/// 按 provider / 模型构建 Agent：固定系统提示词 + 内置工具。
fn build_agent(
    pool: &Pool,
    provider: &ProviderRow,
    model: &ModelRow,
    log: ToolLog,
) -> Result<Agent, String> {
    let dyn_model = build_model(provider, model)?;
    let mut builder = rig::AgentBuilder::new(dyn_model)
        .name(format!("{} 性能分析", provider.name))
        .preamble(prompt::system_prompt())
        .default_max_turns(MAX_TURNS);
    if model.max_output_tokens > 0 {
        builder = builder.max_tokens(model.max_output_tokens as u64);
    }
    Ok(tools::register(builder, pool, log).build())
}

/// 构建底层模型：openai 兼容走 chat completions，anthropic 兼容走 messages。
fn build_model(provider: &ProviderRow, model: &ModelRow) -> Result<DynModel<Completion>, String> {
    let base_url = provider.base_url.trim();
    let model_name = model.name.trim();
    if model_name.is_empty() {
        return Err("模型名不能为空".into());
    }
    let api_key = provider.api_key.clone();
    match provider.kind.as_str() {
        "anthropic" => {
            let mut config = AnthropicConfig::with_key(&ANTHROPIC, api_key);
            if !base_url.is_empty() {
                config = config.with_base_url(base_url);
            }
            Ok(config.client().completion(model_name).into())
        }
        "openai" => {
            let mut config = OpenAIConfig::with_key(&OPENAI, api_key);
            if !base_url.is_empty() {
                config = config.with_base_url(base_url);
            }
            Ok(config.client().chat(model_name).into())
        }
        other => Err(format!("不支持的 provider 类型: {other}")),
    }
}

/// 把页面当前范围作为数据附加在用户消息末尾（不是提示词，只提供上下文）。
fn with_scope(message: &str, scope: Option<&Scope>) -> String {
    let Some(scope) = scope else {
        return message.to_string();
    };
    let mut parts = Vec::new();
    if let Some(service) = scope.service.as_deref().filter(|value| !value.is_empty()) {
        parts.push(format!("服务={service}"));
    }
    match (scope.start_ms, scope.end_ms) {
        (Some(start), Some(end)) => {
            parts.push(format!("时间范围={start}~{end}（Unix 毫秒）"));
        }
        (Some(start), None) => parts.push(format!("起始时间={start}（Unix 毫秒）")),
        (None, Some(end)) => parts.push(format!("结束时间={end}（Unix 毫秒）")),
        (None, None) => {}
    }
    if parts.is_empty() {
        return message.to_string();
    }
    format!("{message}\n\n（当前页面查看范围：{}）", parts.join("；"))
}

/// 历史超限时从最早处裁剪，保证 tool 调用与其结果不被拆散。
fn trim_history(history: &mut Vec<Message>) {
    if history.len() <= MAX_HISTORY {
        return;
    }
    let at = history.len() - MAX_HISTORY;
    let start = pairing::safe_start(history.as_slice(), at);
    if start > 0 {
        history.drain(..start);
    }
}
