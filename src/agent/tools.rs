//! 分析智能体的内置工具：把本系统的遥测数据查询能力暴露给模型。
//!
//! 每个工具都是 `rig::tool::Tool` 的手写实现，参数用 JSON Schema 描述（中文），
//! 返回值统一为紧凑 JSON（时间毫秒、耗时毫秒）。`Traced` 负责记录调用参数与结果，
//! 供前端展示与问题排查。

use std::sync::{Arc, Mutex};
use std::time::Instant;

use rig::tool::{Tool, ToolContext};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::db::{self, Pool};
use crate::stats::{self, Filter, OrderBy};

/// 单次工具调用记录。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallRecord {
    pub name: String,
    pub args: Value,
    pub ok: bool,
    /// 结果预览（JSON 文本，超长截断）
    pub result_preview: String,
    pub elapsed_ms: u64,
}

pub type ToolLog = Arc<Mutex<Vec<ToolCallRecord>>>;

/// 结果预览上限（字符）。
const PREVIEW_LIMIT: usize = 6000;

/// 工具错误。
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct ToolError(String);

/// 各工具的描述（工具实现与工具清单共用，避免两处不一致）。
const DESC_LIST_SERVICES: &str = "列出本系统采集到的全部服务名、各自记录条数与数据时间跨度。不确定有哪些服务或数据是否存在时，先调用它。";
const DESC_SERVICE_OVERVIEW: &str = "查看某个服务的整体性能概览：记录总数、span/event 构成、错误数、trace/模块/操作去重数、数据时间跨度，以及 span 耗时的 p50/p90/p95/p99/max。分析第一步通常调用它建立基线。";
const DESC_OPERATION_STATS: &str = "按操作名（operation）聚合 span 的耗时与错误率，按 p95 降序返回：count、errors、avgMs、p95Ms、maxMs、totalMs。定位性能热点与慢操作时使用。";
const DESC_ATTRIBUTE_STATS: &str = "按某个属性的取值分组统计 span 耗时（count、errors、avgMs、p95Ms、maxMs，按 p95 降序）。用于性能归因：判断是哪个属性取值（如 SQL 语句、接口路径、状态）导致了慢。";
const DESC_SLOWEST_SPANS: &str = "按耗时倒序返回最慢的 span 明细（含 traceId、spanId、parentId、模块、操作、耗时、状态与属性），可用 min_duration_ms 只看超过阈值的记录。用于长尾分析。";
const DESC_ERROR_SPANS: &str = "返回状态为 ERROR 的 span/event 明细（按时间倒序，含 statusMessage 与属性）。用于错误排查与失败率分析。";
const DESC_SEARCH_RECORDS: &str = "按条件检索记录明细：服务、模块（模糊）、操作名（模糊）、类型、属性精确值、最小耗时、时间范围；可按开始时间或耗时排序。用于验证假设、查看具体记录与统计口径核对。";
const DESC_TRACE_DETAIL: &str = "按 traceId 取出整条链路的全部 span/event（按开始时间升序，含父子关系），并给出链路的起止时间与总时长。用于分析单个慢请求的耗时构成。";
const DESC_ATTRIBUTE_KEYS: &str =
    "列出某个服务在时间范围内出现过的属性名（按出现次数降序）。用于了解有哪些可分析的维度。";
const DESC_ATTRIBUTE_VALUES: &str = "列出某个属性在时间范围内的取值及其出现次数（按次数降序）。用于确认属性取值分布，再决定用哪个取值做性能归因。";
const DESC_QUERY_LOGS: &str = "按起止时间查询日志（必须同时提供 start_ms 与 end_ms，Unix 毫秒）。可按服务（缺省表示所有服务）、级别、正文关键词、traceId、属性精确值筛选；单次最多返回 1024 条，超出时 truncated=true，并返回匹配条件下的日志总条数 total。用于排查错误日志、定位异常与关联 trace。";
const DESC_CURRENT_TIMESTAMP: &str =
    "获取当前时间戳（Unix 毫秒与秒）。用于计算 query_logs 等工具所需的 start_ms/end_ms。";

impl ToolError {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

/// 包装工具：记录调用参数、结果预览与耗时。
pub struct Traced<T> {
    inner: T,
    log: ToolLog,
}

impl<T> Traced<T> {
    pub fn new(inner: T, log: ToolLog) -> Self {
        Self { inner, log }
    }
}

impl<T> Tool for Traced<T>
where
    T: Tool<Output = Value>,
    T::Args: serde::Serialize,
    T::Error: std::fmt::Display,
{
    const NAME: &'static str = T::NAME;
    type Args = T::Args;
    type Output = Value;
    type Error = ToolError;

    fn description(&self) -> String {
        self.inner.description()
    }

    fn parameters(&self) -> Value {
        self.inner.parameters()
    }

    async fn call(&self, context: &mut ToolContext, args: Self::Args) -> Result<Value, ToolError> {
        let started = Instant::now();
        let args_value = serde_json::to_value(&args).unwrap_or(Value::Null);
        let outcome = self.inner.call(context, args).await;
        let elapsed_ms = started.elapsed().as_millis() as u64;
        let (ok, preview) = match &outcome {
            Ok(value) => (true, preview(value)),
            Err(err) => (false, err.to_string()),
        };
        if let Ok(mut log) = self.log.lock() {
            log.push(ToolCallRecord {
                name: T::NAME.to_string(),
                args: args_value,
                ok,
                result_preview: preview,
                elapsed_ms,
            });
        }
        outcome.map_err(|err| ToolError::new(err.to_string()))
    }
}

fn preview(value: &Value) -> String {
    let text = serde_json::to_string(value).unwrap_or_else(|_| "null".to_string());
    if text.chars().count() <= PREVIEW_LIMIT {
        text
    } else {
        let head: String = text.chars().take(PREVIEW_LIMIT).collect();
        format!("{head}…(已截断)")
    }
}

/// 组装参数 schema：公共时间字段 + 本工具字段。
fn schema(fields: Vec<(&str, Value)>, required: &[&str]) -> Value {
    let mut properties = serde_json::Map::new();
    for (name, description) in time_fields() {
        properties.insert(
            name.to_string(),
            json!({ "type": "integer", "description": description }),
        );
    }
    for (name, value) in fields {
        properties.insert(name.to_string(), value);
    }
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
    })
}

fn time_fields() -> Vec<(&'static str, &'static str)> {
    vec![
        (
            "last_minutes",
            "统计最近多少分钟（默认 60）。与 start_ms/end_ms 同时给出时以前两者为准。",
        ),
        ("start_ms", "起始时间，Unix 毫秒（含）"),
        ("end_ms", "结束时间，Unix 毫秒（含）"),
    ]
}

/// 工具共用的时间范围参数。
#[derive(Debug, Clone, Default, Deserialize, serde::Serialize)]
pub struct TimeRange {
    #[serde(default)]
    pub last_minutes: Option<i64>,
    #[serde(default)]
    pub start_ms: Option<i64>,
    #[serde(default)]
    pub end_ms: Option<i64>,
}

impl TimeRange {
    /// 解析为 [start, end]：显式区间优先，否则用最近 N 分钟（默认 `default_minutes`）。
    fn resolve(&self, default_minutes: i64) -> (Option<i64>, Option<i64>) {
        if self.start_ms.is_some() || self.end_ms.is_some() {
            return (self.start_ms, self.end_ms);
        }
        let minutes = self
            .last_minutes
            .unwrap_or(default_minutes)
            .clamp(1, 60 * 24 * 400);
        let now = crate::model::now_ns() as i64 / 1_000_000;
        (Some(now - minutes * 60_000), Some(now))
    }

    fn filter(&self, service: Option<&str>) -> Filter {
        let (start_ms, end_ms) = self.resolve(60);
        Filter {
            service: service.map(str::to_string),
            start_ms,
            end_ms,
            ..Filter::default()
        }
    }
}

/// 属性筛选参数：键 → 取值（字符串或字符串数组）。
#[derive(Debug, Clone, Deserialize, serde::Serialize)]
#[serde(untagged)]
pub enum StringOrVec {
    One(String),
    Many(Vec<String>),
}

impl StringOrVec {
    fn into_values(self) -> Vec<String> {
        match self {
            StringOrVec::One(value) => vec![value],
            StringOrVec::Many(values) => values,
        }
    }
}

// ==================== 1. list_services ====================

/// 列出所有服务及其记录数与时间跨度。
pub struct ListServicesTool {
    pool: Pool,
}

impl ListServicesTool {
    pub fn new(pool: &Pool) -> Self {
        Self { pool: pool.clone() }
    }
}

impl Tool for ListServicesTool {
    const NAME: &'static str = "list_services";
    type Args = serde_json::Value;
    type Output = Value;
    type Error = ToolError;

    fn description(&self) -> String {
        DESC_LIST_SERVICES.to_string()
    }

    fn parameters(&self) -> Value {
        json!({ "type": "object", "properties": {} })
    }

    async fn call(
        &self,
        _context: &mut ToolContext,
        _args: Self::Args,
    ) -> Result<Value, ToolError> {
        let services = stats::list_services(&self.pool).map_err(err)?;
        Ok(json!({ "services": services, "count": services.len() }))
    }
}

// ==================== 2. service_overview ====================

#[derive(Debug, Deserialize, serde::Serialize)]
pub struct OverviewArgs {
    pub service: String,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub target: Option<String>,
    #[serde(default)]
    pub operation: Option<String>,
    #[serde(flatten)]
    pub range: TimeRange,
}

/// 服务概览：数量、类型构成、错误数、时间跨度与 span 耗时分布。
pub struct ServiceOverviewTool {
    pool: Pool,
}

impl ServiceOverviewTool {
    pub fn new(pool: &Pool) -> Self {
        Self { pool: pool.clone() }
    }
}

impl Tool for ServiceOverviewTool {
    const NAME: &'static str = "service_overview";
    type Args = OverviewArgs;
    type Output = Value;
    type Error = ToolError;

    fn description(&self) -> String {
        DESC_SERVICE_OVERVIEW.to_string()
    }

    fn parameters(&self) -> Value {
        schema(
            vec![
                (
                    "service",
                    json!({ "type": "string", "description": "服务名（由 list_services 得到）" }),
                ),
                (
                    "kind",
                    json!({ "type": "string", "enum": ["span", "event"], "description": "只统计某类型，缺省为全部" }),
                ),
                (
                    "target",
                    json!({ "type": "string", "description": "模块名模糊匹配" }),
                ),
                (
                    "operation",
                    json!({ "type": "string", "description": "操作名模糊匹配" }),
                ),
            ],
            &["service"],
        )
    }

    async fn call(&self, _context: &mut ToolContext, args: Self::Args) -> Result<Value, ToolError> {
        let mut filter = args.range.filter(Some(&args.service));
        filter.kind = args.kind.clone();
        filter.target = args.target.clone();
        filter.operation = args.operation.clone();
        let overview = stats::overview(&self.pool, &filter).map_err(err)?;
        Ok(json!({
            "service": args.service,
            "rangeMs": { "start": filter.start_ms, "end": filter.end_ms },
            "overview": overview,
        }))
    }
}

// ==================== 3. operation_stats ====================

#[derive(Debug, Deserialize, serde::Serialize)]
pub struct OperationStatsArgs {
    pub service: String,
    #[serde(default)]
    pub target: Option<String>,
    #[serde(default)]
    pub limit: Option<i64>,
    #[serde(flatten)]
    pub range: TimeRange,
}

/// 按操作名聚合耗时与错误率。
pub struct OperationStatsTool {
    pool: Pool,
}

impl OperationStatsTool {
    pub fn new(pool: &Pool) -> Self {
        Self { pool: pool.clone() }
    }
}

impl Tool for OperationStatsTool {
    const NAME: &'static str = "operation_stats";
    type Args = OperationStatsArgs;
    type Output = Value;
    type Error = ToolError;

    fn description(&self) -> String {
        DESC_OPERATION_STATS.to_string()
    }

    fn parameters(&self) -> Value {
        schema(
            vec![
                (
                    "service",
                    json!({ "type": "string", "description": "服务名" }),
                ),
                (
                    "target",
                    json!({ "type": "string", "description": "模块名模糊匹配（可选）" }),
                ),
                (
                    "limit",
                    json!({ "type": "integer", "description": "返回条数，默认 20，最大 100" }),
                ),
            ],
            &["service"],
        )
    }

    async fn call(&self, _context: &mut ToolContext, args: Self::Args) -> Result<Value, ToolError> {
        let mut filter = args.range.filter(Some(&args.service));
        filter.target = args.target.clone();
        let limit = args.limit.unwrap_or(20).clamp(1, 100);
        let items = stats::operation_stats(&self.pool, &filter, limit).map_err(err)?;
        Ok(json!({
            "service": args.service,
            "rangeMs": { "start": filter.start_ms, "end": filter.end_ms },
            "operations": items,
        }))
    }
}

// ==================== 4. attribute_stats ====================

#[derive(Debug, Deserialize, serde::Serialize)]
pub struct AttributeStatsArgs {
    pub service: String,
    pub key: String,
    #[serde(default)]
    pub limit: Option<i64>,
    #[serde(flatten)]
    pub range: TimeRange,
}

/// 按属性取值聚合耗时（性能归因）。
pub struct AttributeStatsTool {
    pool: Pool,
}

impl AttributeStatsTool {
    pub fn new(pool: &Pool) -> Self {
        Self { pool: pool.clone() }
    }
}

impl Tool for AttributeStatsTool {
    const NAME: &'static str = "attribute_stats";
    type Args = AttributeStatsArgs;
    type Output = Value;
    type Error = ToolError;

    fn description(&self) -> String {
        DESC_ATTRIBUTE_STATS.to_string()
    }

    fn parameters(&self) -> Value {
        schema(
            vec![
                (
                    "service",
                    json!({ "type": "string", "description": "服务名" }),
                ),
                (
                    "key",
                    json!({ "type": "string", "description": "属性名（可用 attribute_keys 查询有哪些）" }),
                ),
                (
                    "limit",
                    json!({ "type": "integer", "description": "返回条数，默认 20，最大 100" }),
                ),
            ],
            &["service", "key"],
        )
    }

    async fn call(&self, _context: &mut ToolContext, args: Self::Args) -> Result<Value, ToolError> {
        let filter = args.range.filter(Some(&args.service));
        let limit = args.limit.unwrap_or(20).clamp(1, 100);
        let items = stats::attribute_stats(&self.pool, &filter, &args.key, limit).map_err(err)?;
        Ok(json!({
            "service": args.service,
            "key": args.key,
            "rangeMs": { "start": filter.start_ms, "end": filter.end_ms },
            "values": items,
        }))
    }
}

// ==================== 5. slowest_spans ====================

#[derive(Debug, Deserialize, serde::Serialize)]
pub struct SlowestArgs {
    pub service: String,
    #[serde(default)]
    pub min_duration_ms: Option<f64>,
    #[serde(default)]
    pub operation: Option<String>,
    #[serde(default)]
    pub target: Option<String>,
    #[serde(default)]
    pub limit: Option<i64>,
    #[serde(flatten)]
    pub range: TimeRange,
}

/// 最慢的 span 排行。
pub struct SlowestSpansTool {
    pool: Pool,
}

impl SlowestSpansTool {
    pub fn new(pool: &Pool) -> Self {
        Self { pool: pool.clone() }
    }
}

impl Tool for SlowestSpansTool {
    const NAME: &'static str = "slowest_spans";
    type Args = SlowestArgs;
    type Output = Value;
    type Error = ToolError;

    fn description(&self) -> String {
        DESC_SLOWEST_SPANS.to_string()
    }

    fn parameters(&self) -> Value {
        schema(
            vec![
                (
                    "service",
                    json!({ "type": "string", "description": "服务名" }),
                ),
                (
                    "min_duration_ms",
                    json!({ "type": "number", "description": "只返回耗时不低于该值的 span（毫秒）" }),
                ),
                (
                    "operation",
                    json!({ "type": "string", "description": "操作名模糊匹配（可选）" }),
                ),
                (
                    "target",
                    json!({ "type": "string", "description": "模块名模糊匹配（可选）" }),
                ),
                (
                    "limit",
                    json!({ "type": "integer", "description": "返回条数，默认 20，最大 100" }),
                ),
            ],
            &["service"],
        )
    }

    async fn call(&self, _context: &mut ToolContext, args: Self::Args) -> Result<Value, ToolError> {
        let mut filter = args.range.filter(Some(&args.service));
        filter.kind = Some("span".to_string());
        filter.min_duration_ms = args.min_duration_ms;
        filter.operation = args.operation.clone();
        filter.target = args.target.clone();
        let limit = args.limit.unwrap_or(20).clamp(1, 100);
        let (records, truncated) =
            stats::search_records(&self.pool, &filter, false, OrderBy::Duration, limit)
                .map_err(err)?;
        Ok(json!({
            "service": args.service,
            "rangeMs": { "start": filter.start_ms, "end": filter.end_ms },
            "truncated": truncated,
            "spans": stats::records_to_tool_rows(&records),
        }))
    }
}

// ==================== 6. error_spans ====================

#[derive(Debug, Deserialize, serde::Serialize)]
pub struct ErrorSpansArgs {
    pub service: String,
    #[serde(default)]
    pub operation: Option<String>,
    #[serde(default)]
    pub limit: Option<i64>,
    #[serde(flatten)]
    pub range: TimeRange,
}

/// 错误记录。
pub struct ErrorSpansTool {
    pool: Pool,
}

impl ErrorSpansTool {
    pub fn new(pool: &Pool) -> Self {
        Self { pool: pool.clone() }
    }
}

impl Tool for ErrorSpansTool {
    const NAME: &'static str = "error_spans";
    type Args = ErrorSpansArgs;
    type Output = Value;
    type Error = ToolError;

    fn description(&self) -> String {
        DESC_ERROR_SPANS.to_string()
    }

    fn parameters(&self) -> Value {
        schema(
            vec![
                (
                    "service",
                    json!({ "type": "string", "description": "服务名" }),
                ),
                (
                    "operation",
                    json!({ "type": "string", "description": "操作名模糊匹配（可选）" }),
                ),
                (
                    "limit",
                    json!({ "type": "integer", "description": "返回条数，默认 20，最大 100" }),
                ),
            ],
            &["service"],
        )
    }

    async fn call(&self, _context: &mut ToolContext, args: Self::Args) -> Result<Value, ToolError> {
        let mut filter = args.range.filter(Some(&args.service));
        filter.status_code = Some("ERROR".to_string());
        filter.operation = args.operation.clone();
        let limit = args.limit.unwrap_or(20).clamp(1, 100);
        let (records, truncated) =
            stats::search_records(&self.pool, &filter, false, OrderBy::Start, limit)
                .map_err(err)?;
        Ok(json!({
            "service": args.service,
            "rangeMs": { "start": filter.start_ms, "end": filter.end_ms },
            "truncated": truncated,
            "errors": stats::records_to_tool_rows(&records),
        }))
    }
}

// ==================== 7. search_records ====================

#[derive(Debug, Deserialize, serde::Serialize)]
pub struct SearchArgs {
    #[serde(default)]
    pub service: Option<String>,
    #[serde(default)]
    pub target: Option<String>,
    #[serde(default)]
    pub operation: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub attributes: Option<std::collections::HashMap<String, StringOrVec>>,
    #[serde(default)]
    pub min_duration_ms: Option<f64>,
    #[serde(default)]
    pub order: Option<String>,
    #[serde(default)]
    pub ascending: Option<bool>,
    #[serde(default)]
    pub limit: Option<i64>,
    #[serde(flatten)]
    pub range: TimeRange,
}

/// 条件检索记录明细。
pub struct SearchRecordsTool {
    pool: Pool,
}

impl SearchRecordsTool {
    pub fn new(pool: &Pool) -> Self {
        Self { pool: pool.clone() }
    }
}

impl Tool for SearchRecordsTool {
    const NAME: &'static str = "search_records";
    type Args = SearchArgs;
    type Output = Value;
    type Error = ToolError;

    fn description(&self) -> String {
        DESC_SEARCH_RECORDS.to_string()
    }

    fn parameters(&self) -> Value {
        schema(
            vec![
                (
                    "service",
                    json!({ "type": "string", "description": "服务名（缺省表示所有服务）" }),
                ),
                (
                    "target",
                    json!({ "type": "string", "description": "模块名模糊匹配" }),
                ),
                (
                    "operation",
                    json!({ "type": "string", "description": "操作名模糊匹配" }),
                ),
                (
                    "kind",
                    json!({ "type": "string", "enum": ["span", "event"], "description": "记录类型" }),
                ),
                (
                    "attributes",
                    json!({
                        "type": "object",
                        "description": "属性精确筛选：键 → 取值（字符串，或字符串数组表示同键 OR）",
                        "additionalProperties": { "type": ["string", "array"], "items": { "type": "string" } },
                    }),
                ),
                (
                    "min_duration_ms",
                    json!({ "type": "number", "description": "只返回耗时不低于该值的记录（毫秒，仅对 span 有效）" }),
                ),
                (
                    "order",
                    json!({ "type": "string", "enum": ["start", "duration"], "description": "排序字段，默认 start" }),
                ),
                (
                    "ascending",
                    json!({ "type": "boolean", "description": "是否升序，默认 false（最新/最慢在前）" }),
                ),
                (
                    "limit",
                    json!({ "type": "integer", "description": "返回条数，默认 50，最大 200" }),
                ),
            ],
            &[],
        )
    }

    async fn call(&self, _context: &mut ToolContext, args: Self::Args) -> Result<Value, ToolError> {
        let mut filter = args.range.filter(args.service.as_deref());
        filter.target = args.target.clone();
        filter.operation = args.operation.clone();
        filter.kind = args.kind.clone();
        filter.min_duration_ms = args.min_duration_ms;
        if let Some(attributes) = args.attributes {
            filter.attributes = attributes
                .into_iter()
                .map(|(key, value)| (key, value.into_values()))
                .collect();
        }
        let order_by = match args.order.as_deref() {
            Some("duration") => OrderBy::Duration,
            _ => OrderBy::Start,
        };
        let limit = args.limit.unwrap_or(50).clamp(1, 200);
        let (records, truncated) = stats::search_records(
            &self.pool,
            &filter,
            args.ascending.unwrap_or(false),
            order_by,
            limit,
        )
        .map_err(err)?;
        Ok(json!({
            "rangeMs": { "start": filter.start_ms, "end": filter.end_ms },
            "returned": records.len(),
            "truncated": truncated,
            "records": stats::records_to_tool_rows(&records),
        }))
    }
}

// ==================== 8. trace_detail ====================

#[derive(Debug, Deserialize, serde::Serialize)]
pub struct TraceDetailArgs {
    pub trace_id: String,
    #[serde(default)]
    pub limit: Option<i64>,
}

/// 单条链路的全部记录。
pub struct TraceDetailTool {
    pool: Pool,
}

impl TraceDetailTool {
    pub fn new(pool: &Pool) -> Self {
        Self { pool: pool.clone() }
    }
}

impl Tool for TraceDetailTool {
    const NAME: &'static str = "trace_detail";
    type Args = TraceDetailArgs;
    type Output = Value;
    type Error = ToolError;

    fn description(&self) -> String {
        DESC_TRACE_DETAIL.to_string()
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "trace_id": { "type": "string", "description": "链路 ID（由 slowest_spans / search_records 得到）" },
                "limit": { "type": "integer", "description": "最多返回记录数，默认 200，最大 500" },
            },
            "required": ["trace_id"],
        })
    }

    async fn call(&self, _context: &mut ToolContext, args: Self::Args) -> Result<Value, ToolError> {
        let limit = args.limit.unwrap_or(200).clamp(1, 500);
        let filter = Filter {
            trace_id: Some(args.trace_id.clone()),
            ..Filter::default()
        };
        let (records, truncated) =
            stats::search_records(&self.pool, &filter, true, OrderBy::Start, limit).map_err(err)?;
        let start = records.iter().map(|record| record.start_ns).min();
        let end = records.iter().map(|record| record.end_ns).max();
        let root = records
            .iter()
            .find(|record| record.parent_id.is_empty())
            .map(|record| {
                json!({
                    "operation": record.operation,
                    "target": record.target,
                    "durationMs": (record.duration_ns as f64 / 1e6 * 1000.0).round() / 1000.0,
                    "statusCode": record.status_code,
                })
            });
        Ok(json!({
            "traceId": args.trace_id,
            "returned": records.len(),
            "truncated": truncated,
            "startMs": start.map(|ns| ns as i64 / 1_000_000),
            "endMs": end.map(|ns| ns as i64 / 1_000_000),
            "totalDurationMs": start
                .zip(end)
                .map(|(start, end)| ((end.saturating_sub(start)) as f64 / 1e6 * 1000.0).round() / 1000.0),
            "root": root,
            "records": stats::records_to_tool_rows(&records),
        }))
    }
}

// ==================== 9. attribute_keys ====================

#[derive(Debug, Deserialize, serde::Serialize)]
pub struct AttributeKeysArgs {
    pub service: String,
    #[serde(default)]
    pub limit: Option<i64>,
    #[serde(flatten)]
    pub range: TimeRange,
}

/// 属性键分布。
pub struct AttributeKeysTool {
    pool: Pool,
}

impl AttributeKeysTool {
    pub fn new(pool: &Pool) -> Self {
        Self { pool: pool.clone() }
    }
}

impl Tool for AttributeKeysTool {
    const NAME: &'static str = "attribute_keys";
    type Args = AttributeKeysArgs;
    type Output = Value;
    type Error = ToolError;

    fn description(&self) -> String {
        DESC_ATTRIBUTE_KEYS.to_string()
    }

    fn parameters(&self) -> Value {
        schema(
            vec![
                (
                    "service",
                    json!({ "type": "string", "description": "服务名" }),
                ),
                (
                    "limit",
                    json!({ "type": "integer", "description": "返回条数，默认 50，最大 200" }),
                ),
            ],
            &["service"],
        )
    }

    async fn call(&self, _context: &mut ToolContext, args: Self::Args) -> Result<Value, ToolError> {
        let (start_ms, end_ms) = args.range.resolve(60);
        let range = crate::db::TimeRange { start_ms, end_ms };
        let limit = args.limit.unwrap_or(50).clamp(1, 200);
        let keys =
            crate::db::attribute_keys(&self.pool, &args.service, &range, limit).map_err(err)?;
        Ok(json!({
            "service": args.service,
            "rangeMs": { "start": start_ms, "end": end_ms },
            "keys": keys,
        }))
    }
}

// ==================== 10. attribute_values ====================

#[derive(Debug, Deserialize, serde::Serialize)]
pub struct AttributeValuesArgs {
    pub service: String,
    pub key: String,
    #[serde(default)]
    pub limit: Option<i64>,
    #[serde(flatten)]
    pub range: TimeRange,
}

/// 属性取值分布。
pub struct AttributeValuesTool {
    pool: Pool,
}

impl AttributeValuesTool {
    pub fn new(pool: &Pool) -> Self {
        Self { pool: pool.clone() }
    }
}

impl Tool for AttributeValuesTool {
    const NAME: &'static str = "attribute_values";
    type Args = AttributeValuesArgs;
    type Output = Value;
    type Error = ToolError;

    fn description(&self) -> String {
        DESC_ATTRIBUTE_VALUES.to_string()
    }

    fn parameters(&self) -> Value {
        schema(
            vec![
                (
                    "service",
                    json!({ "type": "string", "description": "服务名" }),
                ),
                ("key", json!({ "type": "string", "description": "属性名" })),
                (
                    "limit",
                    json!({ "type": "integer", "description": "返回条数，默认 50，最大 200" }),
                ),
            ],
            &["service", "key"],
        )
    }

    async fn call(&self, _context: &mut ToolContext, args: Self::Args) -> Result<Value, ToolError> {
        let filter = args.range.filter(Some(&args.service));
        let limit = args.limit.unwrap_or(50).clamp(1, 200);
        let values =
            stats::attribute_value_counts(&self.pool, &filter, &args.key, limit).map_err(err)?;
        Ok(json!({
            "service": args.service,
            "key": args.key,
            "rangeMs": { "start": filter.start_ms, "end": filter.end_ms },
            "values": values,
        }))
    }
}

// ==================== 11. query_logs ====================

const MAX_QUERY_LOGS_LIMIT: i64 = 1024;

#[derive(Debug, Deserialize, serde::Serialize)]
pub struct QueryLogsArgs {
    pub start_ms: i64,
    pub end_ms: i64,
    #[serde(default)]
    pub service: Option<String>,
    #[serde(default)]
    pub severity: Option<StringOrVec>,
    #[serde(default)]
    pub query: Option<String>,
    #[serde(default)]
    pub trace_id: Option<String>,
    #[serde(default)]
    pub attributes: Option<std::collections::HashMap<String, StringOrVec>>,
    #[serde(default)]
    pub ascending: Option<bool>,
    #[serde(default)]
    pub limit: Option<i64>,
}

/// 日志查询。
pub struct QueryLogsTool {
    pool: Pool,
}

impl QueryLogsTool {
    pub fn new(pool: &Pool) -> Self {
        Self { pool: pool.clone() }
    }
}

impl Tool for QueryLogsTool {
    const NAME: &'static str = "query_logs";
    type Args = QueryLogsArgs;
    type Output = Value;
    type Error = ToolError;

    fn description(&self) -> String {
        DESC_QUERY_LOGS.to_string()
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "start_ms": { "type": "integer", "description": "起始时间，Unix 毫秒（含，必填）" },
                "end_ms": { "type": "integer", "description": "结束时间，Unix 毫秒（含，必填）" },
                "service": { "type": "string", "description": "服务名（缺省表示所有服务）" },
                "severity": {
                    "type": ["string", "array"],
                    "items": { "type": "string" },
                    "description": "日志级别筛选（TRACE/DEBUG/INFO/WARN/ERROR/FATAL），可传字符串或数组（同级别多值为 OR）",
                },
                "query": { "type": "string", "description": "日志正文关键词模糊匹配" },
                "trace_id": { "type": "string", "description": "精确匹配的 traceId" },
                "attributes": {
                    "type": "object",
                    "description": "属性精确筛选：键 → 取值（字符串，或字符串数组表示同键 OR）",
                    "additionalProperties": { "type": ["string", "array"], "items": { "type": "string" } },
                },
                "ascending": { "type": "boolean", "description": "是否按时间升序，默认 false（最新在前）" },
                "limit": { "type": "integer", "description": "返回条数，默认 200，最大 1024（超出按 1024 截断）" },
            },
            "required": ["start_ms", "end_ms"],
        })
    }

    async fn call(&self, _context: &mut ToolContext, args: Self::Args) -> Result<Value, ToolError> {
        if args.end_ms < args.start_ms {
            return Err(ToolError::new("end_ms 必须大于或等于 start_ms"));
        }
        let severity = args
            .severity
            .map(StringOrVec::into_values)
            .unwrap_or_default()
            .into_iter()
            .map(|value| value.trim().to_ascii_uppercase())
            .filter(|value| !value.is_empty())
            .collect();
        let attributes = args
            .attributes
            .unwrap_or_default()
            .into_iter()
            .map(|(key, value)| (key, value.into_values()))
            .collect();
        let limit = args.limit.unwrap_or(200).clamp(1, MAX_QUERY_LOGS_LIMIT);
        let params = db::LogQueryParams {
            service: args.service.filter(|service| !service.is_empty()),
            start_ms: Some(args.start_ms),
            end_ms: Some(args.end_ms),
            severity,
            query: args.query,
            trace_id: args.trace_id.filter(|trace_id| !trace_id.is_empty()),
            attributes,
            ascending: args.ascending.unwrap_or(false),
            limit,
        };
        let total = db::count_logs(&self.pool, &params).map_err(err)?;
        let (logs, truncated) = db::query_logs(&self.pool, &params).map_err(err)?;
        Ok(json!({
            "rangeMs": { "start": args.start_ms, "end": args.end_ms },
            "returned": logs.len(),
            "total": total,
            "truncated": truncated,
            "logs": logs,
        }))
    }
}

// ==================== 12. current_timestamp ====================

#[derive(Debug, Default, Deserialize, serde::Serialize)]
pub struct CurrentTimestampArgs {}

/// 获取当前时间戳。
pub struct CurrentTimestampTool;

impl Tool for CurrentTimestampTool {
    const NAME: &'static str = "current_timestamp";
    type Args = CurrentTimestampArgs;
    type Output = Value;
    type Error = ToolError;

    fn description(&self) -> String {
        DESC_CURRENT_TIMESTAMP.to_string()
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {},
            "required": [],
        })
    }

    async fn call(
        &self,
        _context: &mut ToolContext,
        _args: Self::Args,
    ) -> Result<Value, ToolError> {
        let now_ns = crate::model::now_ns();
        Ok(json!({
            "nowMs": (now_ns / 1_000_000) as i64,
            "nowSec": (now_ns / 1_000_000_000) as i64,
        }))
    }
}

/// 工具清单（名称 + 描述），用于前端展示与状态接口。
pub fn catalog() -> Vec<Value> {
    vec![
        json!({ "name": ListServicesTool::NAME, "description": DESC_LIST_SERVICES }),
        json!({ "name": ServiceOverviewTool::NAME, "description": DESC_SERVICE_OVERVIEW }),
        json!({ "name": OperationStatsTool::NAME, "description": DESC_OPERATION_STATS }),
        json!({ "name": AttributeStatsTool::NAME, "description": DESC_ATTRIBUTE_STATS }),
        json!({ "name": SlowestSpansTool::NAME, "description": DESC_SLOWEST_SPANS }),
        json!({ "name": ErrorSpansTool::NAME, "description": DESC_ERROR_SPANS }),
        json!({ "name": SearchRecordsTool::NAME, "description": DESC_SEARCH_RECORDS }),
        json!({ "name": TraceDetailTool::NAME, "description": DESC_TRACE_DETAIL }),
        json!({ "name": AttributeKeysTool::NAME, "description": DESC_ATTRIBUTE_KEYS }),
        json!({ "name": AttributeValuesTool::NAME, "description": DESC_ATTRIBUTE_VALUES }),
        json!({ "name": QueryLogsTool::NAME, "description": DESC_QUERY_LOGS }),
        json!({ "name": CurrentTimestampTool::NAME, "description": DESC_CURRENT_TIMESTAMP }),
    ]
}

/// 把工具注册到 Agent 构建器（每个工具都带调用日志）。
pub fn register(builder: rig::AgentBuilder, pool: &Pool, log: ToolLog) -> rig::AgentBuilder {
    builder
        .tool(Traced::new(ListServicesTool::new(pool), log.clone()))
        .tool(Traced::new(ServiceOverviewTool::new(pool), log.clone()))
        .tool(Traced::new(OperationStatsTool::new(pool), log.clone()))
        .tool(Traced::new(AttributeStatsTool::new(pool), log.clone()))
        .tool(Traced::new(SlowestSpansTool::new(pool), log.clone()))
        .tool(Traced::new(ErrorSpansTool::new(pool), log.clone()))
        .tool(Traced::new(SearchRecordsTool::new(pool), log.clone()))
        .tool(Traced::new(TraceDetailTool::new(pool), log.clone()))
        .tool(Traced::new(AttributeKeysTool::new(pool), log.clone()))
        .tool(Traced::new(AttributeValuesTool::new(pool), log.clone()))
        .tool(Traced::new(QueryLogsTool::new(pool), log.clone()))
        .tool(Traced::new(CurrentTimestampTool, log))
}

fn err(error: anyhow::Error) -> ToolError {
    ToolError::new(format!("{error:#}"))
}
