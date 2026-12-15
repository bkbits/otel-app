use opentelemetry_proto::tonic::collector::logs::v1::logs_service_server::LogsService;
use opentelemetry_proto::tonic::collector::logs::v1::{
    ExportLogsServiceRequest, ExportLogsServiceResponse,
};
use opentelemetry_proto::tonic::collector::trace::v1::trace_service_server::TraceService;
use opentelemetry_proto::tonic::collector::trace::v1::{
    ExportTraceServiceRequest, ExportTraceServiceResponse,
};
use tonic::metadata::MetadataMap;
use tonic::{Request, Response, Status};

use crate::model::{convert_logs_request, convert_request, now_ns};
use crate::state::AppState;

/// OTLP/gRPC 追踪数据接收服务。
pub struct OtlpTraceService {
    pub state: AppState,
}

#[tonic::async_trait]
impl TraceService for OtlpTraceService {
    async fn export(
        &self,
        request: Request<ExportTraceServiceRequest>,
    ) -> Result<Response<ExportTraceServiceResponse>, Status> {
        authorize(request.metadata(), self.state.config.user.appkey.as_str())?;
        let service_name = service_name(request.metadata());

        let request = request.into_inner();
        let records = convert_request(&request, service_name.as_deref(), now_ns());
        let count = records.len();
        self.state.submit(records).await;
        tracing::debug!(count, "接收 OTLP/gRPC 追踪数据");

        Ok(Response::new(ExportTraceServiceResponse::default()))
    }
}

/// OTLP/gRPC 日志数据接收服务。
pub struct OtlpLogsService {
    pub state: AppState,
}

#[tonic::async_trait]
impl LogsService for OtlpLogsService {
    async fn export(
        &self,
        request: Request<ExportLogsServiceRequest>,
    ) -> Result<Response<ExportLogsServiceResponse>, Status> {
        authorize(request.metadata(), self.state.config.user.appkey.as_str())?;
        let service_name = service_name(request.metadata());

        let request = request.into_inner();
        let logs = convert_logs_request(&request, service_name.as_deref(), now_ns());
        let count = logs.len();
        self.state.submit_logs(logs).await;
        tracing::debug!(count, "接收 OTLP/gRPC 日志数据");

        Ok(Response::new(ExportLogsServiceResponse::default()))
    }
}

fn authorize(metadata: &MetadataMap, appkey: &str) -> Result<(), Status> {
    let header = metadata
        .get("authorization")
        .or_else(|| metadata.get("authorication"))
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let token = header
        .strip_prefix("Bearer ")
        .or_else(|| header.strip_prefix("bearer "))
        .unwrap_or(header);
    if token.is_empty() || token != appkey {
        return Err(Status::unauthenticated("无效的对接密钥"));
    }
    Ok(())
}

fn service_name(metadata: &MetadataMap) -> Option<String> {
    metadata
        .get("service_name")
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}
