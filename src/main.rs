use std::sync::Arc;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::routing::{get, post, put};
use opentelemetry_proto::tonic::collector::logs::v1::logs_service_server::LogsServiceServer;
use opentelemetry_proto::tonic::collector::trace::v1::trace_service_server::TraceServiceServer;
use sa_token_plugin_axum::*;
use tower_http::services::{ServeDir, ServeFile};

use crate::api::auth::COOKIE_NAME;
use crate::config::AppConfig;
use crate::otlp::grpc::{OtlpLogsService, OtlpTraceService};
use crate::state::AppState;

mod agent;
mod api;
mod config;
mod db;
mod model;
mod otlp;
mod settings;
mod state;
mod stats;

/// 请求体上限（OTLP 建议 64 MiB）。
const MAX_BODY_BYTES: usize = 64 * 1024 * 1024;
const MAX_GRPC_MESSAGE_BYTES: usize = 64 * 1024 * 1024;
const TOKEN_TIMEOUT_SECS: i64 = 86_400;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "oltp_app=info,tower_http=warn".into()),
        )
        .init();

    // rustls 使用 aws-lc-rs 加密后端
    if rustls::crypto::aws_lc_rs::default_provider()
        .install_default()
        .is_ok()
    {
        tracing::debug!("rustls 加密后端: aws-lc-rs");
    }

    let cli_path = std::env::args().nth(1);
    let (config, config_path) = AppConfig::load(cli_path.as_deref())?;
    let config = Arc::new(config);
    match &config_path {
        Some(path) => tracing::info!("配置文件: {}", path.display()),
        None => tracing::info!("未找到配置文件，使用默认配置"),
    }

    // 授权：Cookie 方式（token_name 与前端 cookie 名一致）
    let sa_token = SaTokenState::builder()
        .storage(Arc::new(MemoryStorage::new()))
        .token_name(COOKIE_NAME)
        .is_read_cookie(true)
        .is_read_header(true)
        .is_write_cookie(false)
        .timeout(TOKEN_TIMEOUT_SECS)
        .build();

    // 存储：SQLite(WAL) + 自建时序索引
    let db_path = config.database_path(config_path.as_deref());
    let pool = db::init(&db_path)?;
    tracing::info!("数据库: {}", db_path.display());

    let state = AppState::new(config.clone(), pool.clone(), sa_token);
    state::spawn_checkpoint_task(pool);

    // 公开路由
    let public = Router::new()
        .route("/api/login", post(api::auth::login))
        .route("/api/logout", post(api::auth::logout))
        .route("/api/session", get(api::auth::session));

    // 受保护路由（会话鉴权）
    let protected = Router::new()
        .route("/api/services", get(api::records::services))
        .route("/api/records", get(api::records::records))
        .route("/api/attribute-keys", get(api::records::attribute_keys))
        .route("/api/attribute-values", get(api::records::attribute_values))
        .route("/api/suggest", get(api::records::suggest))
        .route("/api/logs", get(api::logs::logs))
        .route("/api/log-services", get(api::logs::services))
        .route("/api/delete", post(api::delete::delete_data))
        .route("/api/ws", get(api::ws::ws_handler))
        // 模型服务商与模型配置
        .route(
            "/api/providers",
            get(api::providers::list).post(api::providers::create),
        )
        .route(
            "/api/providers/{id}",
            put(api::providers::update).delete(api::providers::remove),
        )
        .route("/api/settings/defaults", post(api::providers::set_defaults))
        // 分析智能体
        .route("/api/agent/status", get(api::agent::status))
        .route("/api/agent/chat", post(api::agent::chat))
        .route("/api/agent/chat/stream", post(api::agent::chat_stream))
        .route("/api/agent/reset", post(api::agent::reset))
        .route("/api/agent/test", post(api::agent::test))
        .layer(SaTokenLayer::with_path_auth(
            state.sa_token.clone(),
            PathAuthConfig::new().include(vec!["/**".into()]),
        ));

    // OTLP/HTTP 接收
    let otlp_http = Router::new()
        .route("/v1/traces", post(otlp::http::traces))
        .route("/v1/logs", post(otlp::http::logs));

    // OTLP/gRPC 接收（与 HTTP 共用端口）
    let grpc = tonic::service::Routes::new(
        TraceServiceServer::new(OtlpTraceService {
            state: state.clone(),
        })
        .max_decoding_message_size(MAX_GRPC_MESSAGE_BYTES)
        .max_encoding_message_size(MAX_GRPC_MESSAGE_BYTES),
    )
    .add_service(
        LogsServiceServer::new(OtlpLogsService {
            state: state.clone(),
        })
        .max_decoding_message_size(MAX_GRPC_MESSAGE_BYTES)
        .max_encoding_message_size(MAX_GRPC_MESSAGE_BYTES),
    )
    .into_axum_router();

    let mut app: Router = public
        .merge(protected)
        .merge(otlp_http)
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .with_state(state)
        .merge(grpc);

    // 前端静态文件（存在时托管，SPA 回退到 index.html）
    let static_dir = config
        .static_path(config_path.as_deref())
        .filter(|path| path.is_dir())
        .or_else(|| {
            let fallback = std::path::PathBuf::from("vue/dist");
            fallback.is_dir().then_some(fallback)
        });
    if let Some(dir) = static_dir {
        let index = dir.join("index.html");
        app = app.fallback_service(ServeDir::new(&dir).fallback(ServeFile::new(index)));
        tracing::info!("前端静态目录: {}", dir.display());
    }

    let addr: std::net::SocketAddr =
        format!("{}:{}", config.server.host, config.server.port).parse()?;
    let cert = config
        .server
        .cert
        .as_deref()
        .filter(|path| !path.is_empty());
    let key = config.server.key.as_deref().filter(|path| !path.is_empty());

    match (cert, key) {
        (Some(cert), Some(key)) => {
            let tls = axum_server::tls_rustls::RustlsConfig::from_pem_file(cert, key).await?;
            tracing::info!("HTTPS / gRPC(TLS) 监听 https://{addr}");
            axum_server::bind_rustls(addr, tls)
                .serve(app.into_make_service())
                .await?;
        }
        _ => {
            tracing::info!("HTTP / gRPC 监听 http://{addr}");
            axum_server::bind(addr)
                .serve(app.into_make_service())
                .await?;
        }
    }

    Ok(())
}
