use std::sync::Arc;
use std::time::Duration;

use sa_token_plugin_axum::SaTokenState;
use tokio::sync::{broadcast, mpsc};

use crate::agent::AgentRuntime;
use crate::config::AppConfig;
use crate::db::{self, Pool};
use crate::model::{LogDto, LogRecord, Record, RecordDto};

/// WebSocket 推送事件。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum WsEvent {
    Records {
        service: String,
        records: Vec<RecordDto>,
    },
    Logs {
        service: String,
        logs: Vec<LogDto>,
    },
    Ping,
}

/// 写入缓冲上限（批次条数）。
const WRITE_BATCH_LIMIT: usize = 2000;
/// 日志写入缓冲上限（批次条数）。
const LOG_WRITE_BATCH_LIMIT: usize = 2000;
/// 写入缓冲聚合窗口。
const WRITE_FLUSH_INTERVAL: Duration = Duration::from_millis(250);

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<AppConfig>,
    pub pool: Pool,
    pub sa_token: SaTokenState,
    pub events: broadcast::Sender<WsEvent>,
    /// 接收缓冲区（满则拒绍，交由调用方提示）
    pub ingests: mpsc::Sender<Vec<Record>>,
    /// 日志接收缓冲区
    pub log_ingests: mpsc::Sender<Vec<LogRecord>>,
    /// 丢弃计数（写入通道饱和时累加）
    pub dropped: Arc<std::sync::atomic::AtomicU64>,
    /// 分析智能体运行时
    pub agent: Arc<AgentRuntime>,
}

impl AppState {
    pub fn new(config: Arc<AppConfig>, pool: Pool, sa_token: SaTokenState) -> Self {
        let (ingests, ingest_rx) = mpsc::channel::<Vec<Record>>(8192);
        let (log_ingests, log_ingest_rx) = mpsc::channel::<Vec<LogRecord>>(8192);
        let (events, _) = broadcast::channel::<WsEvent>(2048);
        let dropped = Arc::new(std::sync::atomic::AtomicU64::new(0));

        tokio::spawn(writer_loop(
            pool.clone(),
            events.clone(),
            ingest_rx,
            dropped.clone(),
        ));
        tokio::spawn(log_writer_loop(
            pool.clone(),
            events.clone(),
            log_ingest_rx,
            dropped.clone(),
        ));

        Self {
            config,
            pool: pool.clone(),
            sa_token,
            events,
            ingests,
            log_ingests,
            dropped,
            agent: Arc::new(AgentRuntime::new(pool)),
        }
    }

    /// 提交一批记录进入写入缓冲。
    pub async fn submit(&self, records: Vec<Record>) {
        if records.is_empty() {
            return;
        }
        if let Err(err) = self.ingests.try_send(records) {
            let total = self
                .dropped
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                + 1;
            tracing::warn!(
                dropped_total = total,
                "写入缓冲区已满，丢弃一批遥测数据: {err}"
            );
        }
    }

    /// 提交一批日志进入写入缓冲。
    pub async fn submit_logs(&self, logs: Vec<LogRecord>) {
        if logs.is_empty() {
            return;
        }
        if let Err(err) = self.log_ingests.try_send(logs) {
            let total = self
                .dropped
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                + 1;
            tracing::warn!(
                dropped_total = total,
                "日志缓冲区已满，丢弃一批日志数据: {err}"
            );
        }
    }
}

/// 后台写入：聚合小批次后落库，并按服务广播新记录。
async fn writer_loop(
    pool: Pool,
    events: broadcast::Sender<WsEvent>,
    mut rx: mpsc::Receiver<Vec<Record>>,
    _dropped: Arc<std::sync::atomic::AtomicU64>,
) {
    let mut buffer: Vec<Record> = Vec::new();

    loop {
        let Some(first) = rx.recv().await else {
            break;
        };
        buffer.extend(first);

        let deadline = tokio::time::Instant::now() + WRITE_FLUSH_INTERVAL;
        while buffer.len() < WRITE_BATCH_LIMIT {
            match tokio::time::timeout_at(deadline, rx.recv()).await {
                Ok(Some(more)) => buffer.extend(more),
                Ok(None) => break,
                Err(_) => break,
            }
        }

        let batch = std::mem::take(&mut buffer);
        let flush = {
            let pool = pool.clone();
            tokio::task::spawn_blocking(move || {
                let ids = db::insert_records(&pool, &batch)?;
                Ok::<_, anyhow::Error>((batch, ids))
            })
            .await
        };

        match flush {
            Ok(Ok((records, ids))) => {
                let grouped = db::records_to_dtos(&records, &ids);
                for (service, records) in grouped {
                    let _ = events.send(WsEvent::Records { service, records });
                }
            }
            Ok(Err(err)) => tracing::error!("写入遥测数据失败: {err:#}"),
            Err(join_err) => tracing::error!("写入任务异常退出: {join_err}"),
        }
    }
}

/// 后台写入日志：聚合小批次后落库，并按服务广播新日志。
async fn log_writer_loop(
    pool: Pool,
    events: broadcast::Sender<WsEvent>,
    mut rx: mpsc::Receiver<Vec<LogRecord>>,
    dropped: Arc<std::sync::atomic::AtomicU64>,
) {
    let mut buffer: Vec<LogRecord> = Vec::new();

    loop {
        let Some(first) = rx.recv().await else {
            break;
        };
        buffer.extend(first);

        let deadline = tokio::time::Instant::now() + WRITE_FLUSH_INTERVAL;
        while buffer.len() < LOG_WRITE_BATCH_LIMIT {
            match tokio::time::timeout_at(deadline, rx.recv()).await {
                Ok(Some(more)) => buffer.extend(more),
                Ok(None) => break,
                Err(_) => break,
            }
        }

        let batch = std::mem::take(&mut buffer);
        let flush = {
            let pool = pool.clone();
            tokio::task::spawn_blocking(move || {
                let ids = db::insert_logs(&pool, &batch)?;
                Ok::<_, anyhow::Error>((batch, ids))
            })
            .await
        };

        match flush {
            Ok(Ok((logs, ids))) => {
                let grouped = db::logs_to_dtos(&logs, &ids);
                for (service, logs) in grouped {
                    let _ = events.send(WsEvent::Logs { service, logs });
                }
            }
            Ok(Err(err)) => {
                let total = dropped.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                tracing::error!(dropped_total = total, "写入日志失败: {err:#}");
            }
            Err(join_err) => tracing::error!("日志写入任务异常退出: {join_err}"),
        }
    }
}

/// 周期性 WAL 检查点（防止 WAL 文件膨胀）。
pub fn spawn_checkpoint_task(pool: Pool) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(3600));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        ticker.tick().await;
        loop {
            ticker.tick().await;
            let pool = pool.clone();
            let result = tokio::task::spawn_blocking(move || db::checkpoint(&pool)).await;
            match result {
                Ok(Ok(())) => tracing::debug!("WAL 检查点完成"),
                Ok(Err(err)) => tracing::warn!("WAL 检查点失败: {err:#}"),
                Err(join_err) => tracing::warn!("WAL 检查点任务异常: {join_err}"),
            }
        }
    });
}
