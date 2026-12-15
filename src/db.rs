use std::collections::HashMap;
use std::path::Path;

use anyhow::Context;
use r2d2_sqlite::SqliteConnectionManager;
use rusqlite::params_from_iter;
use rusqlite::types::Value;

use crate::model::{LogDto, LogRecord, Record, RecordDto};

pub type Pool = r2d2::Pool<SqliteConnectionManager>;

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS records (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  service TEXT NOT NULL,
  kind TEXT NOT NULL,
  target TEXT NOT NULL DEFAULT '',
  operation TEXT NOT NULL DEFAULT '',
  trace_id TEXT NOT NULL DEFAULT '',
  span_id TEXT NOT NULL DEFAULT '',
  parent_id TEXT NOT NULL DEFAULT '',
  start_ns INTEGER NOT NULL,
  end_ns INTEGER NOT NULL,
  duration_ns INTEGER NOT NULL DEFAULT 0,
  status_code TEXT NOT NULL DEFAULT 'UNSET',
  status_message TEXT NOT NULL DEFAULT '',
  attributes TEXT NOT NULL DEFAULT '{}',
  scope TEXT NOT NULL DEFAULT '',
  received_ns INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_records_service_start ON records(service, start_ns);
CREATE INDEX IF NOT EXISTS idx_records_start ON records(start_ns);
CREATE INDEX IF NOT EXISTS idx_records_trace ON records(trace_id);
CREATE TABLE IF NOT EXISTS logs (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  service TEXT NOT NULL,
  timestamp_ns INTEGER NOT NULL,
  observed_ns INTEGER NOT NULL DEFAULT 0,
  severity TEXT NOT NULL DEFAULT 'UNSPECIFIED',
  severity_number INTEGER NOT NULL DEFAULT 0,
  severity_text TEXT NOT NULL DEFAULT '',
  body TEXT NOT NULL DEFAULT '',
  trace_id TEXT NOT NULL DEFAULT '',
  span_id TEXT NOT NULL DEFAULT '',
  scope TEXT NOT NULL DEFAULT '',
  attributes TEXT NOT NULL DEFAULT '{}',
  received_ns INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_logs_service_time ON logs(service, timestamp_ns);
CREATE INDEX IF NOT EXISTS idx_logs_time ON logs(timestamp_ns);
CREATE INDEX IF NOT EXISTS idx_logs_trace ON logs(trace_id);
"#;

const INSERT_SQL: &str = "INSERT INTO records (
  service, kind, target, operation, trace_id, span_id, parent_id,
  start_ns, end_ns, duration_ns, status_code, status_message, attributes, scope, received_ns
) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)";

const INSERT_LOG_SQL: &str = "INSERT INTO logs (
  service, timestamp_ns, observed_ns, severity, severity_number, severity_text,
  body, trace_id, span_id, scope, attributes, received_ns
) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)";

/// 初始化连接池：WAL 模式、忙等超时、建表与索引。
pub fn init(path: &Path) -> anyhow::Result<Pool> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("创建数据目录失败: {}", parent.display()))?;
        }
    }

    let manager = SqliteConnectionManager::file(path).with_init(|conn| {
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA busy_timeout = 10000;
             PRAGMA temp_store = MEMORY;
             PRAGMA cache_size = -8000;",
        )
    });

    let pool = r2d2::Pool::builder()
        .max_size(16)
        .build(manager)
        .with_context(|| format!("打开数据库失败: {}", path.display()))?;

    let conn = pool.get()?;
    conn.execute_batch(SCHEMA)?;
    conn.execute_batch(crate::settings::SCHEMA)?;
    Ok(pool)
}

/// 批量写入，返回每条记录的自增 id。
pub fn insert_records(pool: &Pool, records: &[Record]) -> anyhow::Result<Vec<i64>> {
    if records.is_empty() {
        return Ok(Vec::new());
    }
    let mut conn = pool.get()?;
    let tx = conn.transaction()?;
    let mut ids = Vec::with_capacity(records.len());
    {
        let mut stmt = tx.prepare_cached(INSERT_SQL)?;
        for record in records {
            let attributes = serde_json::to_string(&record.attributes)?;
            stmt.execute(rusqlite::params![
                record.service,
                record.kind,
                record.target,
                record.operation,
                record.trace_id,
                record.span_id,
                record.parent_id,
                record.start_ns as i64,
                record.end_ns as i64,
                record.duration_ns as i64,
                record.status_code,
                record.status_message,
                attributes,
                record.scope,
                record.received_ns as i64,
            ])?;
            ids.push(tx.last_insert_rowid());
        }
    }
    tx.commit()?;
    Ok(ids)
}

/// 批量写入日志，返回每条日志的自增 id。
pub fn insert_logs(pool: &Pool, logs: &[LogRecord]) -> anyhow::Result<Vec<i64>> {
    if logs.is_empty() {
        return Ok(Vec::new());
    }
    let mut conn = pool.get()?;
    let tx = conn.transaction()?;
    let mut ids = Vec::with_capacity(logs.len());
    {
        let mut stmt = tx.prepare_cached(INSERT_LOG_SQL)?;
        for log in logs {
            let attributes = serde_json::to_string(&log.attributes)?;
            stmt.execute(rusqlite::params![
                log.service,
                log.timestamp_ns as i64,
                log.observed_ns as i64,
                log.severity,
                log.severity_number,
                log.severity_text,
                log.body,
                log.trace_id,
                log.span_id,
                log.scope,
                attributes,
                log.received_ns as i64,
            ])?;
            ids.push(tx.last_insert_rowid());
        }
    }
    tx.commit()?;
    Ok(ids)
}

#[derive(Debug, Clone, Default)]
pub struct LogQueryParams {
    pub service: Option<String>,
    pub start_ms: Option<i64>,
    pub end_ms: Option<i64>,
    /// 归一化级别（TRACE/DEBUG/INFO/WARN/ERROR/FATAL），多值为 OR
    pub severity: Vec<String>,
    /// 正文模糊匹配
    pub query: Option<String>,
    /// 精确匹配的 traceId
    pub trace_id: Option<String>,
    /// 属性筛选：key → 可选值（同 key 多值为 OR，不同 key 为 AND）
    pub attributes: Vec<(String, Vec<String>)>,
    pub ascending: bool,
    pub limit: i64,
}

const SELECT_LOG_COLUMNS: &str = "id, service, timestamp_ns, observed_ns, severity, severity_number, \
     severity_text, body, trace_id, span_id, scope, attributes";

/// 构建日志查询的 WHERE 子句与参数。
fn log_filter_sql(params: &LogQueryParams) -> (String, Vec<Value>) {
    let mut sql = String::new();
    let mut args: Vec<Value> = Vec::new();

    if let Some(service) = non_empty(&params.service) {
        sql.push_str(" AND service = ?");
        args.push(Value::Text(service.to_string()));
    }
    if let Some(start) = params.start_ms {
        sql.push_str(" AND timestamp_ns >= ?");
        args.push(Value::Integer(start * 1_000_000));
    }
    if let Some(end) = params.end_ms {
        sql.push_str(" AND timestamp_ns <= ?");
        args.push(Value::Integer(end * 1_000_000));
    }
    if !params.severity.is_empty() {
        sql.push_str(" AND severity IN (");
        for (index, severity) in params.severity.iter().enumerate() {
            if index > 0 {
                sql.push(',');
            }
            sql.push('?');
            args.push(Value::Text(severity.clone()));
        }
        sql.push(')');
    }
    if let Some(query) = non_empty(&params.query) {
        sql.push_str(" AND body LIKE ? ESCAPE '\\'");
        args.push(Value::Text(format!("%{}%", escape_like(query))));
    }
    if let Some(trace_id) = non_empty(&params.trace_id) {
        sql.push_str(" AND trace_id = ?");
        args.push(Value::Text(trace_id.to_string()));
    }
    for (key, values) in &params.attributes {
        if values.is_empty() {
            continue;
        }
        sql.push_str(" AND json_extract(attributes, ?) IN (");
        args.push(Value::Text(json_path(key)));
        for (index, value) in values.iter().enumerate() {
            if index > 0 {
                sql.push(',');
            }
            sql.push('?');
            args.push(Value::Text(value.clone()));
        }
        sql.push(')');
    }
    (sql, args)
}

/// 按服务、时间、级别、正文/追踪 ID、属性查询日志。
pub fn query_logs(pool: &Pool, params: &LogQueryParams) -> anyhow::Result<(Vec<LogDto>, bool)> {
    let (filter_sql, mut args) = log_filter_sql(params);
    let mut sql = format!("SELECT {SELECT_LOG_COLUMNS} FROM logs WHERE 1 = 1{filter_sql}");

    let direction = if params.ascending { "ASC" } else { "DESC" };
    sql.push_str(&format!(
        " ORDER BY timestamp_ns {direction}, id {direction} LIMIT ?"
    ));
    args.push(Value::Integer(params.limit + 1));

    let conn = pool.get()?;
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params_from_iter(args.iter()), row_to_log_dto)?;

    let mut logs = Vec::new();
    for row in rows {
        logs.push(row?);
    }
    let truncated = logs.len() as i64 > params.limit;
    if truncated {
        logs.truncate(params.limit as usize);
    }
    Ok((logs, truncated))
}

/// 统计满足条件的日志总条数。
pub fn count_logs(pool: &Pool, params: &LogQueryParams) -> anyhow::Result<i64> {
    let (filter_sql, args) = log_filter_sql(params);
    let sql = format!("SELECT COUNT(*) FROM logs WHERE 1 = 1{filter_sql}");
    let conn = pool.get()?;
    let total = conn.query_row(&sql, params_from_iter(args.iter()), |row| row.get(0))?;
    Ok(total)
}

fn row_to_log_dto(row: &rusqlite::Row<'_>) -> rusqlite::Result<LogDto> {
    let attributes: String = row.get(11)?;
    let timestamp_ns: i64 = row.get(2)?;
    let observed_ns: i64 = row.get(3)?;
    Ok(LogDto {
        id: row.get(0)?,
        service: row.get(1)?,
        timestamp: timestamp_ns / 1_000_000,
        observed_timestamp: observed_ns / 1_000_000,
        severity: row.get(4)?,
        severity_number: row.get(5)?,
        severity_text: row.get(6)?,
        body: row.get(7)?,
        trace_id: row.get(8)?,
        span_id: row.get(9)?,
        scope: row.get(10)?,
        attributes: serde_json::from_str(&attributes).unwrap_or_default(),
    })
}

/// 日志中的所有服务名。
pub fn list_log_services(pool: &Pool) -> anyhow::Result<Vec<String>> {
    let conn = pool.get()?;
    let mut stmt = conn.prepare("SELECT DISTINCT service FROM logs ORDER BY service ASC")?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
    let mut services = Vec::new();
    for row in rows {
        services.push(row?);
    }
    Ok(services)
}

/// 删除日志（与记录使用相同的服务/时间条件），返回删除行数。
pub fn delete_logs(pool: &Pool, params: &DeleteParams) -> anyhow::Result<usize> {
    let mut sql = String::from("DELETE FROM logs WHERE 1 = 1");
    let mut args: Vec<Value> = Vec::new();

    if let Some(service) = non_empty(&params.service) {
        sql.push_str(" AND service = ?");
        args.push(Value::Text(service.to_string()));
    }
    match &params.mode {
        DeleteMode::Range { start_ms, end_ms } => {
            sql.push_str(" AND timestamp_ns >= ? AND timestamp_ns <= ?");
            args.push(Value::Integer(start_ms * 1_000_000));
            args.push(Value::Integer(end_ms * 1_000_000));
        }
        DeleteMode::Before { before_ms } => {
            sql.push_str(" AND timestamp_ns < ?");
            args.push(Value::Integer(before_ms * 1_000_000));
        }
    }

    let conn = pool.get()?;
    let deleted = conn.execute(&sql, params_from_iter(args.iter()))?;
    Ok(deleted)
}

#[derive(Debug, Clone, Default)]
pub struct QueryParams {
    pub service: String,
    pub start_ms: Option<i64>,
    pub end_ms: Option<i64>,
    pub target: Option<String>,
    pub operation: Option<String>,
    pub kind: Option<String>,
    /// 属性筛选：key → 可选值（同 key 多值为 OR，不同 key 为 AND）
    pub attributes: Vec<(String, Vec<String>)>,
    pub ascending: bool,
    pub limit: i64,
}

const SELECT_COLUMNS: &str = "id, trace_id, span_id, parent_id, start_ns, kind, target, operation, \
     duration_ns, status_code, attributes";

/// 时间区间 + 筛选条件（服务、时间、target/operation、类型、属性）查询。
pub fn query_records(pool: &Pool, params: &QueryParams) -> anyhow::Result<(Vec<RecordDto>, bool)> {
    let mut sql = format!("SELECT {SELECT_COLUMNS} FROM records WHERE service = ?");
    let mut args: Vec<Value> = vec![Value::Text(params.service.clone())];

    if let Some(start) = params.start_ms {
        sql.push_str(" AND start_ns >= ?");
        args.push(Value::Integer(start * 1_000_000));
    }
    if let Some(end) = params.end_ms {
        sql.push_str(" AND start_ns <= ?");
        args.push(Value::Integer(end * 1_000_000));
    }
    if let Some(target) = non_empty(&params.target) {
        sql.push_str(" AND target LIKE ? ESCAPE '\\'");
        args.push(Value::Text(format!("%{}%", escape_like(target))));
    }
    if let Some(operation) = non_empty(&params.operation) {
        sql.push_str(" AND operation LIKE ? ESCAPE '\\'");
        args.push(Value::Text(format!("%{}%", escape_like(operation))));
    }
    if let Some(kind) = non_empty(&params.kind) {
        sql.push_str(" AND kind = ?");
        args.push(Value::Text(kind.to_string()));
    }
    for (key, values) in &params.attributes {
        if values.is_empty() {
            continue;
        }
        sql.push_str(" AND json_extract(attributes, ?) IN (");
        args.push(Value::Text(json_path(key)));
        for (index, value) in values.iter().enumerate() {
            if index > 0 {
                sql.push(',');
            }
            sql.push('?');
            args.push(Value::Text(value.clone()));
        }
        sql.push(')');
    }

    let direction = if params.ascending { "ASC" } else { "DESC" };
    sql.push_str(&format!(
        " ORDER BY start_ns {direction}, id {direction} LIMIT ?"
    ));
    args.push(Value::Integer(params.limit + 1));

    let conn = pool.get()?;
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params_from_iter(args.iter()), row_to_dto)?;

    let mut records = Vec::new();
    for row in rows {
        records.push(row?);
    }
    let truncated = records.len() as i64 > params.limit;
    if truncated {
        records.truncate(params.limit as usize);
    }
    Ok((records, truncated))
}

fn row_to_dto(row: &rusqlite::Row<'_>) -> rusqlite::Result<RecordDto> {
    let kind: String = row.get(5)?;
    let start_ns: i64 = row.get(4)?;
    let duration_ns: i64 = row.get(8)?;
    let attributes: String = row.get(10)?;
    Ok(RecordDto {
        id: row.get(0)?,
        trace_id: row.get(1)?,
        span_id: row.get(2)?,
        parent_id: row.get(3)?,
        timestamp: RecordDto::timestamp_ms(start_ns),
        kind: kind.clone(),
        target: row.get(6)?,
        operation: row.get(7)?,
        duration: RecordDto::duration_ms(&kind, duration_ns),
        status_code: row.get(9)?,
        attributes: serde_json::from_str(&attributes).unwrap_or_default(),
    })
}

#[derive(Debug, Clone)]
pub enum DeleteMode {
    /// 删除 [start, end] 区间
    Range { start_ms: i64, end_ms: i64 },
    /// 删除 before 之前的全部数据
    Before { before_ms: i64 },
}

#[derive(Debug, Clone)]
pub struct DeleteParams {
    pub service: Option<String>,
    pub mode: DeleteMode,
}

/// 删除数据（span 与 event 同表），返回删除行数。
pub fn delete_records(pool: &Pool, params: &DeleteParams) -> anyhow::Result<usize> {
    let mut sql = String::from("DELETE FROM records WHERE 1 = 1");
    let mut args: Vec<Value> = Vec::new();

    if let Some(service) = non_empty(&params.service) {
        sql.push_str(" AND service = ?");
        args.push(Value::Text(service.to_string()));
    }
    match &params.mode {
        DeleteMode::Range { start_ms, end_ms } => {
            sql.push_str(" AND start_ns >= ? AND start_ns <= ?");
            args.push(Value::Integer(start_ms * 1_000_000));
            args.push(Value::Integer(end_ms * 1_000_000));
        }
        DeleteMode::Before { before_ms } => {
            sql.push_str(" AND start_ns < ?");
            args.push(Value::Integer(before_ms * 1_000_000));
        }
    }

    let conn = pool.get()?;
    let deleted = conn.execute(&sql, params_from_iter(args.iter()))?;
    Ok(deleted)
}

/// 所有服务名。
pub fn list_services(pool: &Pool) -> anyhow::Result<Vec<String>> {
    let conn = pool.get()?;
    let mut stmt = conn.prepare("SELECT DISTINCT service FROM records ORDER BY service ASC")?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
    let mut services = Vec::new();
    for row in rows {
        services.push(row?);
    }
    Ok(services)
}

#[derive(Debug, Clone, Default)]
pub struct TimeRange {
    pub start_ms: Option<i64>,
    pub end_ms: Option<i64>,
}

/// 属性键（按出现次数降序）。
pub fn attribute_keys(
    pool: &Pool,
    service: &str,
    range: &TimeRange,
    limit: i64,
) -> anyhow::Result<Vec<String>> {
    let mut sql = String::from(
        "SELECT je.key AS k, COUNT(*) AS c FROM records r, json_each(r.attributes) AS je
         WHERE r.service = ?",
    );
    let mut args: Vec<Value> = vec![Value::Text(service.to_string())];
    push_time_range(&mut sql, &mut args, range, "r.start_ns");
    sql.push_str(" GROUP BY je.key ORDER BY c DESC, k ASC LIMIT ?");
    args.push(Value::Integer(limit));

    let conn = pool.get()?;
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params_from_iter(args.iter()), |row| row.get::<_, String>(0))?;
    let mut keys = Vec::new();
    for row in rows {
        keys.push(row?);
    }
    Ok(keys)
}

/// 某属性的可选值（按出现次数降序）。
pub fn attribute_values(
    pool: &Pool,
    service: &str,
    key: &str,
    range: &TimeRange,
    limit: i64,
) -> anyhow::Result<Vec<String>> {
    let mut sql = String::from(
        "SELECT je.value AS v, COUNT(*) AS c FROM records r, json_each(r.attributes) AS je
         WHERE r.service = ? AND je.key = ?",
    );
    let mut args: Vec<Value> = vec![
        Value::Text(service.to_string()),
        Value::Text(key.to_string()),
    ];
    push_time_range(&mut sql, &mut args, range, "r.start_ns");
    sql.push_str(" GROUP BY je.value ORDER BY c DESC, v ASC LIMIT ?");
    args.push(Value::Integer(limit));

    let conn = pool.get()?;
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params_from_iter(args.iter()), |row| {
        Ok(value_to_string(row.get::<_, Value>(0)?))
    })?;
    let mut values = Vec::new();
    for row in rows {
        values.push(row?);
    }
    Ok(values)
}

/// target / operation 候选值（模糊匹配）。
pub fn suggest_values(
    pool: &Pool,
    service: &str,
    field: &str,
    query: Option<&str>,
    limit: i64,
) -> anyhow::Result<Vec<String>> {
    let column = match field {
        "target" => "target",
        "operation" => "operation",
        _ => anyhow::bail!("不支持的字段: {field}"),
    };

    let mut sql = format!(
        "SELECT {column} AS v, COUNT(*) AS c FROM records WHERE service = ? AND {column} != ''"
    );
    let mut args: Vec<Value> = vec![Value::Text(service.to_string())];
    if let Some(query) = non_empty(&query.map(str::to_string)) {
        sql.push_str(&format!(" AND {column} LIKE ? ESCAPE '\\'"));
        args.push(Value::Text(format!("%{}%", escape_like(query))));
    }
    sql.push_str(" GROUP BY v ORDER BY c DESC, v ASC LIMIT ?");
    args.push(Value::Integer(limit));

    let conn = pool.get()?;
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params_from_iter(args.iter()), |row| row.get::<_, String>(0))?;
    let mut values = Vec::new();
    for row in rows {
        values.push(row?);
    }
    Ok(values)
}

/// WAL 检查点，避免 WAL 文件无限增长。
pub fn checkpoint(pool: &Pool) -> anyhow::Result<()> {
    let conn = pool.get()?;
    conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
    Ok(())
}

fn push_time_range(sql: &mut String, args: &mut Vec<Value>, range: &TimeRange, column: &str) {
    if let Some(start) = range.start_ms {
        sql.push_str(&format!(" AND {column} >= ?"));
        args.push(Value::Integer(start * 1_000_000));
    }
    if let Some(end) = range.end_ms {
        sql.push_str(&format!(" AND {column} <= ?"));
        args.push(Value::Integer(end * 1_000_000));
    }
}

pub(crate) fn value_to_string(value: Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::Integer(i) => i.to_string(),
        Value::Real(f) => f.to_string(),
        Value::Text(t) => t,
        Value::Blob(b) => crate::model::to_hex(&b),
    }
}

fn non_empty(value: &Option<String>) -> Option<&str> {
    value.as_deref().filter(|v| !v.is_empty())
}

fn escape_like(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

/// 生成 json_extract 的路径，如 `$."http.method"`。
fn json_path(key: &str) -> String {
    let escaped = key.replace('\\', "\\\\").replace('"', "\\\"");
    format!("$.\"{escaped}\"")
}

/// 广播用：把日志转为 DTO（id 由调用方填充）。
pub fn logs_to_dtos(logs: &[LogRecord], ids: &[i64]) -> HashMap<String, Vec<LogDto>> {
    let mut grouped: HashMap<String, Vec<LogDto>> = HashMap::new();
    for (log, id) in logs.iter().zip(ids.iter()) {
        grouped
            .entry(log.service.clone())
            .or_default()
            .push(LogDto {
                id: *id,
                service: log.service.clone(),
                timestamp: (log.timestamp_ns / 1_000_000) as i64,
                observed_timestamp: (log.observed_ns / 1_000_000) as i64,
                severity: log.severity.clone(),
                severity_number: log.severity_number,
                severity_text: log.severity_text.clone(),
                body: log.body.clone(),
                trace_id: log.trace_id.clone(),
                span_id: log.span_id.clone(),
                scope: log.scope.clone(),
                attributes: log.attributes.clone(),
            });
    }
    grouped
}

/// 广播用：把记录转为 DTO（id 由调用方填充）。
pub fn records_to_dtos(records: &[Record], ids: &[i64]) -> HashMap<String, Vec<RecordDto>> {
    let mut grouped: HashMap<String, Vec<RecordDto>> = HashMap::new();
    for (record, id) in records.iter().zip(ids.iter()) {
        grouped
            .entry(record.service.clone())
            .or_default()
            .push(RecordDto {
                id: *id,
                trace_id: record.trace_id.clone(),
                span_id: record.span_id.clone(),
                parent_id: record.parent_id.clone(),
                timestamp: RecordDto::timestamp_ms(record.start_ns as i64),
                kind: record.kind.clone(),
                target: record.target.clone(),
                operation: record.operation.clone(),
                duration: RecordDto::duration_ms(&record.kind, record.duration_ns as i64),
                status_code: record.status_code.clone(),
                attributes: record.attributes.clone(),
            });
    }
    grouped
}
