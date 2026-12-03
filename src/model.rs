use std::collections::HashMap;
use std::fmt::Write as _;

use opentelemetry_proto::tonic::collector::trace::v1::ExportTraceServiceRequest;
use opentelemetry_proto::tonic::common::v1::{AnyValue, KeyValue, any_value::Value};
use opentelemetry_proto::tonic::trace::v1::Span;

/// 归一化后的遥测记录（span 或 event）。
#[derive(Debug, Clone)]
pub struct Record {
    pub service: String,
    /// "span" | "event"
    pub kind: String,
    pub target: String,
    pub operation: String,
    pub trace_id: String,
    pub span_id: String,
    pub parent_id: String,
    /// unix 纳秒
    pub start_ns: u64,
    pub end_ns: u64,
    pub duration_ns: u64,
    /// UNSET | OK | ERROR
    pub status_code: String,
    pub status_message: String,
    pub attributes: HashMap<String, String>,
    pub scope: String,
    pub received_ns: u64,
}

/// 返回给前端的记录。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordDto {
    pub id: i64,
    pub trace_id: String,
    pub span_id: String,
    pub parent_id: String,
    pub timestamp: i64,
    #[serde(rename = "type")]
    pub kind: String,
    pub target: String,
    pub operation: String,
    pub duration: Option<f64>,
    pub status_code: String,
    pub attributes: HashMap<String, String>,
}

impl RecordDto {
    /// 时间：纳秒 → 毫秒；耗时：纳秒 → 毫秒（3 位小数），event 无耗时。
    pub fn timestamp_ms(start_ns: i64) -> i64 {
        start_ns / 1_000_000
    }

    pub fn duration_ms(kind: &str, duration_ns: i64) -> Option<f64> {
        if kind == "span" {
            Some((duration_ns as f64 / 1_000_000.0 * 1000.0).round() / 1000.0)
        } else {
            None
        }
    }
}

/// 将 OTLP 请求转换为内部记录列表。
///
/// `header_service` 来自 HTTP header / gRPC metadata 的 `service_name`，
/// 缺省时回退到 resource 的 `service.name`。
pub fn convert_request(
    request: &ExportTraceServiceRequest,
    header_service: Option<&str>,
    received_ns: u64,
) -> Vec<Record> {
    let mut records = Vec::new();

    for resource_spans in &request.resource_spans {
        let resource_attributes = resource_spans
            .resource
            .as_ref()
            .map(|resource| key_values_to_map(&resource.attributes))
            .unwrap_or_default();

        let service = header_service
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| {
                resource_attributes
                    .get("service.name")
                    .filter(|s| !s.is_empty())
                    .cloned()
            })
            .unwrap_or_else(|| "unknown_service".to_string());

        for scope_spans in &resource_spans.scope_spans {
            let scope = scope_spans
                .scope
                .as_ref()
                .map(|scope| scope.name.clone())
                .unwrap_or_default();

            for span in &scope_spans.spans {
                convert_span(
                    span,
                    &service,
                    &scope,
                    &resource_attributes,
                    received_ns,
                    &mut records,
                );
            }
        }
    }

    records
}

fn convert_span(
    span: &Span,
    service: &str,
    scope: &str,
    resource_attributes: &HashMap<String, String>,
    received_ns: u64,
    out: &mut Vec<Record>,
) {
    let mut attributes = resource_attributes.clone();
    attributes.remove("service.name");
    attributes.extend(key_values_to_map(&span.attributes));

    let target = extract_target(&attributes, scope);
    let span_id = to_hex(&span.span_id);
    let parent_id = to_hex(&span.parent_span_id);
    let trace_id = to_hex(&span.trace_id);
    let (status_code, status_message) = span_status(span);

    out.push(Record {
        service: service.to_string(),
        kind: "span".to_string(),
        target: target.clone(),
        operation: span.name.clone(),
        trace_id: trace_id.clone(),
        span_id: span_id.clone(),
        parent_id,
        start_ns: span.start_time_unix_nano,
        end_ns: span.end_time_unix_nano,
        duration_ns: span
            .end_time_unix_nano
            .saturating_sub(span.start_time_unix_nano),
        status_code: status_code.clone(),
        status_message: status_message.clone(),
        attributes: attributes.clone(),
        scope: scope.to_string(),
        received_ns,
    });

    for event in &span.events {
        let mut event_attributes = resource_attributes.clone();
        event_attributes.remove("service.name");
        event_attributes.extend(key_values_to_map(&event.attributes));

        let event_target = extract_target(&event_attributes, &target);
        out.push(Record {
            service: service.to_string(),
            kind: "event".to_string(),
            target: event_target,
            operation: event.name.clone(),
            trace_id: trace_id.clone(),
            span_id: span_id.clone(),
            // event 挂在所属 span 下
            parent_id: span_id.clone(),
            start_ns: event.time_unix_nano,
            end_ns: event.time_unix_nano,
            duration_ns: 0,
            status_code: status_code.clone(),
            status_message: status_message.clone(),
            attributes: event_attributes,
            scope: scope.to_string(),
            received_ns,
        });
    }
}

/// target 提取优先级：`target` 属性 → `code.namespace` → fallback。
fn extract_target(attributes: &HashMap<String, String>, fallback: &str) -> String {
    attributes
        .get("target")
        .filter(|s| !s.is_empty())
        .or_else(|| attributes.get("code.namespace").filter(|s| !s.is_empty()))
        .cloned()
        .unwrap_or_else(|| fallback.to_string())
}

fn span_status(span: &Span) -> (String, String) {
    let (code, message) = span
        .status
        .as_ref()
        .map(|status| (status.code, status.message.clone()))
        .unwrap_or((0, String::new()));
    let code = match code {
        1 => "OK",
        2 => "ERROR",
        _ => "UNSET",
    };
    (code.to_string(), message)
}

pub fn key_values_to_map(values: &[KeyValue]) -> HashMap<String, String> {
    values
        .iter()
        .map(|kv| (kv.key.clone(), any_value_to_string(kv.value.as_ref())))
        .collect()
}

fn any_value_to_string(value: Option<&AnyValue>) -> String {
    let Some(value) = value.and_then(|v| v.value.as_ref()) else {
        return String::new();
    };
    match value {
        Value::StringValue(s) => s.clone(),
        Value::BoolValue(b) => b.to_string(),
        Value::IntValue(i) => i.to_string(),
        Value::DoubleValue(d) => format_float(*d),
        Value::BytesValue(b) => to_hex(b),
        Value::ArrayValue(array) => {
            let items: Vec<serde_json::Value> = array
                .values
                .iter()
                .map(|v| serde_json::Value::String(any_value_to_string(Some(v))))
                .collect();
            serde_json::Value::Array(items).to_string()
        }
        Value::KvlistValue(list) => {
            let map: serde_json::Map<String, serde_json::Value> = list
                .values
                .iter()
                .map(|kv| {
                    (
                        kv.key.clone(),
                        serde_json::Value::String(any_value_to_string(kv.value.as_ref())),
                    )
                })
                .collect();
            serde_json::Value::Object(map).to_string()
        }
        // 新版本新增的 string-interning 变体，当前不做还原
        _ => String::new(),
    }
}

fn format_float(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        value.to_string()
    }
}

/// 当前时间（unix 纳秒）。
pub fn now_ns() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or_default()
}

pub fn to_hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}
