use std::io::Read;

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use flate2::read::GzDecoder;
use opentelemetry_proto::tonic::collector::logs::v1::{
    ExportLogsServiceRequest, ExportLogsServiceResponse,
};
use opentelemetry_proto::tonic::collector::trace::v1::{
    ExportTraceServiceRequest, ExportTraceServiceResponse,
};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::model::{convert_logs_request, convert_request, now_ns};
use crate::state::AppState;

/// OTLP/HTTP 追踪数据接收：`POST /v1/traces`。
pub async fn traces(State(state): State<AppState>, headers: HeaderMap, body: Bytes) -> Response {
    if let Err(response) = authorize(&state, &headers) {
        return response;
    }

    let service_name = header_service(&headers);
    let payload = match decode_body(&headers, &body) {
        Ok(payload) => payload,
        Err(message) => return error_response(StatusCode::BAD_REQUEST, &message),
    };
    let is_json = is_json(&headers);
    let request: ExportTraceServiceRequest = match parse_request(is_json, &payload) {
        Ok(request) => request,
        Err(message) => return error_response(StatusCode::BAD_REQUEST, &message),
    };

    let records = convert_request(&request, service_name.as_deref(), now_ns());
    let count = records.len();
    state.submit(records).await;
    tracing::debug!(count, "接收 OTLP/HTTP 追踪数据");

    export_response(is_json, &ExportTraceServiceResponse::default())
}

/// OTLP/HTTP 日志数据接收：`POST /v1/logs`。
///
/// 与追踪一致：支持 protobuf 与 JSON 两种编码、gzip 压缩，`Authorization: Bearer [appkey]`
/// 授权，`service_name` 头用于分类。
pub async fn logs(State(state): State<AppState>, headers: HeaderMap, body: Bytes) -> Response {
    if let Err(response) = authorize(&state, &headers) {
        return response;
    }

    let service_name = header_service(&headers);
    let payload = match decode_body(&headers, &body) {
        Ok(payload) => payload,
        Err(message) => return error_response(StatusCode::BAD_REQUEST, &message),
    };
    let is_json = is_json(&headers);
    let request: ExportLogsServiceRequest = match parse_request(is_json, &payload) {
        Ok(request) => request,
        Err(message) => return error_response(StatusCode::BAD_REQUEST, &message),
    };

    let logs = convert_logs_request(&request, service_name.as_deref(), now_ns());
    let count = logs.len();
    state.submit_logs(logs).await;
    tracing::debug!(count, "接收 OTLP/HTTP 日志数据");

    export_response(is_json, &ExportLogsServiceResponse::default())
}

fn header_service(headers: &HeaderMap) -> Option<String> {
    headers
        .get("service_name")
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn is_json(headers: &HeaderMap) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.contains("json"))
}

fn parse_request<T>(is_json: bool, payload: &[u8]) -> Result<T, String>
where
    T: prost::Message + Default + DeserializeOwned,
{
    if is_json {
        serde_json::from_slice::<T>(payload).map_err(|err| format!("JSON 解析失败: {err}"))
    } else {
        T::decode(payload).map_err(|err| format!("Protobuf 解析失败: {err}"))
    }
}

fn export_response<T>(is_json: bool, response: &T) -> Response
where
    T: prost::Message + Serialize,
{
    if is_json {
        // 成功响应中未设置的字段（如 partial_success）按 OTLP 规范应省略而非输出 null
        let value = serde_json::to_value(response).unwrap_or_else(|_| serde_json::json!({}));
        let value = match value {
            serde_json::Value::Object(mut map) => {
                map.retain(|_, item| !item.is_null());
                serde_json::Value::Object(map)
            }
            other => other,
        };
        (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "application/json")],
            serde_json::to_vec(&value).unwrap_or_else(|_| b"{}".to_vec()),
        )
            .into_response()
    } else {
        (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "application/x-protobuf")],
            response.encode_to_vec(),
        )
            .into_response()
    }
}

fn authorize(state: &AppState, headers: &HeaderMap) -> Result<(), Response> {
    let header = headers
        .get(header::AUTHORIZATION)
        .or_else(|| headers.get("authorication"))
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let token = header
        .strip_prefix("Bearer ")
        .or_else(|| header.strip_prefix("bearer "))
        .unwrap_or(header);

    if token.is_empty() || token != state.config.user.appkey {
        return Err(error_response(StatusCode::UNAUTHORIZED, "无效的对接密钥"));
    }
    Ok(())
}

fn decode_body(headers: &HeaderMap, body: &Bytes) -> Result<Vec<u8>, String> {
    let encoding = headers
        .get(header::CONTENT_ENCODING)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();

    if encoding.contains("gzip") {
        let mut decoder = GzDecoder::new(body.as_ref());
        let mut output = Vec::with_capacity(body.len() * 4);
        decoder
            .read_to_end(&mut output)
            .map_err(|err| format!("gzip 解压失败: {err}"))?;
        Ok(output)
    } else {
        Ok(body.to_vec())
    }
}

fn error_response(status: StatusCode, message: &str) -> Response {
    (
        status,
        axum::Json(serde_json::json!({ "message": message })),
    )
        .into_response()
}
