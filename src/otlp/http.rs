use std::io::Read;

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use flate2::read::GzDecoder;
use opentelemetry_proto::tonic::collector::trace::v1::{
    ExportTraceServiceRequest, ExportTraceServiceResponse,
};
use prost::Message as _;

use crate::model::{convert_request, now_ns};
use crate::state::AppState;

/// OTLP/HTTP 追踪数据接收：`POST /v1/traces`。
///
/// 支持 protobuf 与 JSON 两种编码、gzip 压缩，`Authorization: Bearer [appkey]` 授权，
/// `service_name` 头用于分类。
pub async fn traces(State(state): State<AppState>, headers: HeaderMap, body: Bytes) -> Response {
    if let Err(response) = authorize(&state, &headers) {
        return response;
    }

    let service_name = headers
        .get("service_name")
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty())
        .map(str::to_string);

    let payload = match decode_body(&headers, &body) {
        Ok(payload) => payload,
        Err(message) => return error_response(StatusCode::BAD_REQUEST, &message),
    };

    let is_json = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.contains("json"));

    let request = if is_json {
        match serde_json::from_slice::<ExportTraceServiceRequest>(&payload) {
            Ok(request) => request,
            Err(err) => {
                return error_response(StatusCode::BAD_REQUEST, &format!("JSON 解析失败: {err}"));
            }
        }
    } else {
        match ExportTraceServiceRequest::decode(payload.as_slice()) {
            Ok(request) => request,
            Err(err) => {
                return error_response(
                    StatusCode::BAD_REQUEST,
                    &format!("Protobuf 解析失败: {err}"),
                );
            }
        }
    };

    let records = convert_request(&request, service_name.as_deref(), now_ns());
    let count = records.len();
    state.submit(records).await;

    tracing::debug!(count, "接收 OTLP/HTTP 追踪数据");

    let response = ExportTraceServiceResponse::default();
    if is_json {
        (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "application/json")],
            serde_json::to_vec(&response).unwrap_or_else(|_| b"{}".to_vec()),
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
