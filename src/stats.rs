//! 供分析智能体使用的统计查询：概览、按操作/属性聚合的耗时分布、慢查询、错误与明细检索。
//!
//! 与前端 `/api/records` 的查询条件一致（同键取值为 OR、不同键为 AND），
//! 额外支持耗时区间与按 traceId 检索。

use rusqlite::params_from_iter;
use rusqlite::types::Value;

use crate::db::Pool;

/// 统计查询返回的记录（含数据库自增 id；字段按列名读取）。
#[derive(Debug, Clone)]
pub struct StatsRecord {
    pub id: i64,
    pub trace_id: String,
    pub span_id: String,
    pub parent_id: String,
    /// unix 纳秒
    pub start_ns: u64,
    pub end_ns: u64,
    pub kind: String,
    pub target: String,
    pub operation: String,
    pub duration_ns: u64,
    pub status_code: String,
    pub status_message: String,
    pub scope: String,
    pub attributes: std::collections::HashMap<String, String>,
}

/// 记录筛选条件（全部可选，条件之间为 AND）。
#[derive(Debug, Clone, Default)]
pub struct Filter {
    pub service: Option<String>,
    pub start_ms: Option<i64>,
    pub end_ms: Option<i64>,
    /// "span" | "event"
    pub kind: Option<String>,
    /// "UNSET" | "OK" | "ERROR"
    pub status_code: Option<String>,
    pub target: Option<String>,
    pub operation: Option<String>,
    pub trace_id: Option<String>,
    /// 属性筛选：key → 取值（同 key 多值为 OR）
    pub attributes: Vec<(String, Vec<String>)>,
    /// 耗时下界（毫秒，闭区间）
    pub min_duration_ms: Option<f64>,
    pub max_duration_ms: Option<f64>,
}

/// 排序字段。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderBy {
    Start,
    Duration,
}

const SELECT_COLUMNS: &str = "id, trace_id, span_id, parent_id, start_ns, end_ns, kind, target, \
     operation, duration_ns, status_code, status_message, scope, attributes";

/// 条件检索明细（按开始时间或耗时排序）。
pub fn search_records(
    pool: &Pool,
    filter: &Filter,
    ascending: bool,
    order_by: OrderBy,
    limit: i64,
) -> anyhow::Result<(Vec<StatsRecord>, bool)> {
    let mut sql = format!("SELECT {SELECT_COLUMNS} FROM records WHERE 1 = 1");
    let mut args: Vec<Value> = Vec::new();
    push_filter(&mut sql, &mut args, filter);
    let direction = if ascending { "ASC" } else { "DESC" };
    let column = match order_by {
        OrderBy::Start => "start_ns",
        OrderBy::Duration => "duration_ns",
    };
    sql.push_str(&format!(
        " ORDER BY {column} {direction}, id {direction} LIMIT ?"
    ));
    args.push(Value::Integer(limit + 1));

    let conn = pool.get()?;
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params_from_iter(args.iter()), row_to_record)?;
    let mut records = Vec::new();
    for row in rows {
        records.push(row?);
    }
    let truncated = records.len() as i64 > limit;
    if truncated {
        records.truncate(limit as usize);
    }
    Ok((records, truncated))
}

/// 服务的记录总数与时间跨度。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceInfo {
    pub service: String,
    pub count: i64,
    pub first_ms: Option<i64>,
    pub last_ms: Option<i64>,
}

/// 全部服务（按记录数降序）。
pub fn list_services(pool: &Pool) -> anyhow::Result<Vec<ServiceInfo>> {
    let conn = pool.get()?;
    let mut stmt = conn.prepare(
        "SELECT service, COUNT(*) AS c, MIN(start_ns), MAX(start_ns)
         FROM records GROUP BY service ORDER BY c DESC, service ASC",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok(ServiceInfo {
            service: row.get(0)?,
            count: row.get(1)?,
            first_ms: row.get::<_, Option<i64>>(2)?.map(|ns| ns / 1_000_000),
            last_ms: row.get::<_, Option<i64>>(3)?.map(|ns| ns / 1_000_000),
        })
    })?;
    let mut services = Vec::new();
    for row in rows {
        services.push(row?);
    }
    Ok(services)
}

/// 耗时分布（毫秒）。
#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DurationStats {
    pub count: i64,
    pub min_ms: Option<f64>,
    pub avg_ms: Option<f64>,
    pub p50_ms: Option<f64>,
    pub p90_ms: Option<f64>,
    pub p95_ms: Option<f64>,
    pub p99_ms: Option<f64>,
    pub max_ms: Option<f64>,
}

/// span 耗时分位数（最近邻法，基于窗口函数一次扫描）。
pub fn duration_stats(pool: &Pool, filter: &Filter) -> anyhow::Result<DurationStats> {
    let mut clause = String::new();
    let mut args: Vec<Value> = Vec::new();
    push_filter(&mut clause, &mut args, filter);
    let sql = format!(
        "WITH base AS (
            SELECT duration_ns AS d FROM records WHERE kind = 'span'{clause}
         ), ranked AS (
            SELECT d, ROW_NUMBER() OVER (ORDER BY d) AS rn, COUNT(*) OVER () AS n FROM base
         )
         SELECT COUNT(*), MIN(d), AVG(d), MAX(d),
            MAX(CASE WHEN rn = (n * 50 + 99) / 100 THEN d END),
            MAX(CASE WHEN rn = (n * 90 + 99) / 100 THEN d END),
            MAX(CASE WHEN rn = (n * 95 + 99) / 100 THEN d END),
            MAX(CASE WHEN rn = (n * 99 + 99) / 100 THEN d END)
         FROM ranked"
    );

    let conn = pool.get()?;
    let mut stmt = conn.prepare(&sql)?;
    let stats = stmt.query_row(params_from_iter(args.iter()), |row| {
        Ok(DurationStats {
            count: row.get(0)?,
            min_ms: ns_to_ms(row.get(1)?),
            avg_ms: row.get::<_, Option<f64>>(2)?.map(|ns| ns / 1e6),
            max_ms: ns_to_ms(row.get(3)?),
            p50_ms: ns_to_ms(row.get(4)?),
            p90_ms: ns_to_ms(row.get(5)?),
            p95_ms: ns_to_ms(row.get(6)?),
            p99_ms: ns_to_ms(row.get(7)?),
        })
    })?;
    Ok(stats)
}

/// 服务概览。
#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    pub total: i64,
    pub spans: i64,
    pub events: i64,
    pub errors: i64,
    pub traces: i64,
    pub targets: i64,
    pub operations: i64,
    pub first_ms: Option<i64>,
    pub last_ms: Option<i64>,
    pub span_duration: DurationStats,
}

/// 概览统计：总量、类型构成、错误数、trace/target/operation 去重数、时间跨度与耗时分布。
pub fn overview(pool: &Pool, filter: &Filter) -> anyhow::Result<Overview> {
    let mut clause = String::new();
    let mut args: Vec<Value> = Vec::new();
    push_filter(&mut clause, &mut args, filter);
    let sql = format!(
        "SELECT COUNT(*),
            SUM(CASE WHEN kind = 'span' THEN 1 ELSE 0 END),
            SUM(CASE WHEN kind = 'event' THEN 1 ELSE 0 END),
            SUM(CASE WHEN status_code = 'ERROR' THEN 1 ELSE 0 END),
            COUNT(DISTINCT trace_id), COUNT(DISTINCT target), COUNT(DISTINCT operation),
            MIN(start_ns), MAX(start_ns)
         FROM records WHERE 1 = 1{clause}"
    );

    let mut overview = {
        let conn = pool.get()?;
        let mut stmt = conn.prepare(&sql)?;
        stmt.query_row(params_from_iter(args.iter()), |row| {
            Ok(Overview {
                total: row.get(0)?,
                spans: row.get::<_, Option<i64>>(1)?.unwrap_or(0),
                events: row.get::<_, Option<i64>>(2)?.unwrap_or(0),
                errors: row.get::<_, Option<i64>>(3)?.unwrap_or(0),
                traces: row.get(4)?,
                targets: row.get(5)?,
                operations: row.get(6)?,
                first_ms: row.get::<_, Option<i64>>(7)?.map(|ns| ns / 1_000_000),
                last_ms: row.get::<_, Option<i64>>(8)?.map(|ns| ns / 1_000_000),
                span_duration: DurationStats::default(),
            })
        })?
    };
    overview.span_duration = duration_stats(pool, filter)?;
    Ok(overview)
}

/// 单个操作的聚合结果。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationStat {
    pub operation: String,
    pub target: String,
    pub count: i64,
    pub errors: i64,
    pub avg_ms: f64,
    pub p95_ms: f64,
    pub max_ms: f64,
    pub total_ms: f64,
}

/// 按操作名聚合 span 耗时与错误率（按 p95 降序）。
pub fn operation_stats(
    pool: &Pool,
    filter: &Filter,
    limit: i64,
) -> anyhow::Result<Vec<OperationStat>> {
    let mut clause = String::new();
    let mut args: Vec<Value> = Vec::new();
    push_filter(&mut clause, &mut args, filter);
    let sql = format!(
        "WITH base AS (
            SELECT operation, target, duration_ns AS d, (status_code = 'ERROR') AS err
            FROM records WHERE kind = 'span'{clause}
         ), ranked AS (
            SELECT operation, target, d, err,
                ROW_NUMBER() OVER (PARTITION BY operation ORDER BY d) AS rn,
                COUNT(*) OVER (PARTITION BY operation) AS n
            FROM base
         )
         SELECT operation, MIN(target), COUNT(*), SUM(err), AVG(d),
            MAX(CASE WHEN rn = (n * 95 + 99) / 100 THEN d END), MAX(d), SUM(d)
         FROM ranked GROUP BY operation ORDER BY 6 DESC, 3 DESC LIMIT ?"
    );
    args.push(Value::Integer(limit));

    let conn = pool.get()?;
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params_from_iter(args.iter()), |row| {
        Ok(OperationStat {
            operation: row.get(0)?,
            target: row.get(1)?,
            count: row.get(2)?,
            errors: row.get::<_, Option<i64>>(3)?.unwrap_or(0),
            avg_ms: row.get::<_, Option<f64>>(4)?.unwrap_or(0.0) / 1e6,
            p95_ms: row.get::<_, Option<f64>>(5)?.unwrap_or(0.0) / 1e6,
            max_ms: row.get::<_, Option<f64>>(6)?.unwrap_or(0.0) / 1e6,
            total_ms: row.get::<_, Option<f64>>(7)?.unwrap_or(0.0) / 1e6,
        })
    })?;
    let mut stats = Vec::new();
    for row in rows {
        stats.push(row?);
    }
    Ok(stats)
}

/// 属性取值及其出现次数。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AttributeValueCount {
    pub value: String,
    pub count: i64,
}

/// 某属性的取值分布（按出现次数降序）。
pub fn attribute_value_counts(
    pool: &Pool,
    filter: &Filter,
    key: &str,
    limit: i64,
) -> anyhow::Result<Vec<AttributeValueCount>> {
    let path = json_path(key);
    let mut clause = String::new();
    let mut args: Vec<Value> = vec![Value::Text(path)];
    push_filter(&mut clause, &mut args, filter);
    let sql = format!(
        "SELECT je.value AS v, COUNT(*) AS c FROM records r, json_each(r.attributes) AS je
         WHERE je.key = ?{clause} GROUP BY je.value ORDER BY c DESC, v ASC LIMIT ?"
    );
    args.push(Value::Integer(limit));

    let conn = pool.get()?;
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params_from_iter(args.iter()), |row| {
        Ok(AttributeValueCount {
            value: crate::db::value_to_string(row.get::<_, Value>(0)?),
            count: row.get(1)?,
        })
    })?;
    let mut values = Vec::new();
    for row in rows {
        values.push(row?);
    }
    Ok(values)
}

/// 按某属性的取值聚合的耗时结果。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AttributeStat {
    pub value: String,
    pub count: i64,
    pub errors: i64,
    pub avg_ms: f64,
    pub p95_ms: f64,
    pub max_ms: f64,
}

/// 按属性取值分组统计 span 耗时（性能归因：哪个取值更慢）。
pub fn attribute_stats(
    pool: &Pool,
    filter: &Filter,
    key: &str,
    limit: i64,
) -> anyhow::Result<Vec<AttributeStat>> {
    let path = json_path(key);
    let mut clause = String::new();
    let mut args: Vec<Value> = Vec::new();
    args.push(Value::Text(path.clone()));
    push_filter(&mut clause, &mut args, filter);
    let sql = format!(
        "WITH base AS (
            SELECT json_extract(attributes, ?1) AS v, duration_ns AS d, (status_code = 'ERROR') AS err
            FROM records WHERE kind = 'span' AND json_extract(attributes, ?1) IS NOT NULL{clause}
         ), ranked AS (
            SELECT v, d, err,
                ROW_NUMBER() OVER (PARTITION BY v ORDER BY d) AS rn,
                COUNT(*) OVER (PARTITION BY v) AS n
            FROM base
         )
         SELECT v, COUNT(*), SUM(err), AVG(d),
            MAX(CASE WHEN rn = (n * 95 + 99) / 100 THEN d END), MAX(d)
         FROM ranked GROUP BY v ORDER BY 5 DESC, 2 DESC LIMIT ?"
    );
    args.push(Value::Integer(limit));

    let conn = pool.get()?;
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params_from_iter(args.iter()), |row| {
        Ok(AttributeStat {
            value: crate::db::value_to_string(row.get::<_, Value>(0)?),
            count: row.get(1)?,
            errors: row.get::<_, Option<i64>>(2)?.unwrap_or(0),
            avg_ms: row.get::<_, Option<f64>>(3)?.unwrap_or(0.0) / 1e6,
            p95_ms: row.get::<_, Option<f64>>(4)?.unwrap_or(0.0) / 1e6,
            max_ms: row.get::<_, Option<f64>>(5)?.unwrap_or(0.0) / 1e6,
        })
    })?;
    let mut stats = Vec::new();
    for row in rows {
        stats.push(row?);
    }
    Ok(stats)
}

fn push_filter(sql: &mut String, args: &mut Vec<Value>, filter: &Filter) {
    if let Some(service) = non_empty(&filter.service) {
        sql.push_str(" AND service = ?");
        args.push(Value::Text(service.to_string()));
    }
    if let Some(start) = filter.start_ms {
        sql.push_str(" AND start_ns >= ?");
        args.push(Value::Integer(start * 1_000_000));
    }
    if let Some(end) = filter.end_ms {
        sql.push_str(" AND start_ns <= ?");
        args.push(Value::Integer(end * 1_000_000));
    }
    if let Some(kind) = non_empty(&filter.kind) {
        sql.push_str(" AND kind = ?");
        args.push(Value::Text(kind.to_string()));
    }
    if let Some(status) = non_empty(&filter.status_code) {
        sql.push_str(" AND status_code = ?");
        args.push(Value::Text(status.to_string()));
    }
    if let Some(target) = non_empty(&filter.target) {
        sql.push_str(" AND target LIKE ? ESCAPE '\\'");
        args.push(Value::Text(format!("%{}%", escape_like(target))));
    }
    if let Some(operation) = non_empty(&filter.operation) {
        sql.push_str(" AND operation LIKE ? ESCAPE '\\'");
        args.push(Value::Text(format!("%{}%", escape_like(operation))));
    }
    if let Some(trace_id) = non_empty(&filter.trace_id) {
        sql.push_str(" AND trace_id = ?");
        args.push(Value::Text(trace_id.to_string()));
    }
    if let Some(min) = filter.min_duration_ms {
        sql.push_str(" AND duration_ns >= ?");
        args.push(Value::Integer((min * 1e6) as i64));
    }
    if let Some(max) = filter.max_duration_ms {
        sql.push_str(" AND duration_ns <= ?");
        args.push(Value::Integer((max * 1e6) as i64));
    }
    for (key, values) in &filter.attributes {
        let values: Vec<&String> = values.iter().filter(|value| !value.is_empty()).collect();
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
            args.push(Value::Text((*value).clone()));
        }
        sql.push(')');
    }
}

fn row_to_record(row: &rusqlite::Row<'_>) -> rusqlite::Result<StatsRecord> {
    Ok(StatsRecord {
        id: row.get("id")?,
        trace_id: row.get("trace_id")?,
        span_id: row.get("span_id")?,
        parent_id: row.get("parent_id")?,
        start_ns: row.get::<_, i64>("start_ns")?.max(0) as u64,
        end_ns: row.get::<_, i64>("end_ns")?.max(0) as u64,
        kind: row.get("kind")?,
        target: row.get("target")?,
        operation: row.get("operation")?,
        duration_ns: row.get::<_, i64>("duration_ns")?.max(0) as u64,
        status_code: row.get("status_code")?,
        status_message: row.get("status_message")?,
        scope: row.get("scope")?,
        attributes: serde_json::from_str(&row.get::<_, String>("attributes")?).unwrap_or_default(),
    })
}

/// 记录 → 工具输出用的紧凑结构（时间为毫秒、耗时保留 3 位小数）。
pub fn records_to_tool_rows(records: &[StatsRecord]) -> Vec<serde_json::Value> {
    records
        .iter()
        .map(|record| {
            serde_json::json!({
                "id": record.id,
                "traceId": record.trace_id,
                "spanId": record.span_id,
                "parentId": record.parent_id,
                "timestampMs": record.start_ns as i64 / 1_000_000,
                "type": record.kind,
                "target": record.target,
                "operation": record.operation,
                "durationMs": if record.kind == "span" {
                    serde_json::Value::from((record.duration_ns as f64 / 1e6 * 1000.0).round() / 1000.0)
                } else {
                    serde_json::Value::Null
                },
                "statusCode": record.status_code,
                "statusMessage": record.status_message,
                "scope": record.scope,
                "attributes": record.attributes,
            })
        })
        .collect()
}

/// 与前端 `/api/records` 相同的 DTO 转换由 [`crate::db`] 提供；此处仅输出工具用的紧凑结构。
fn ns_to_ms(value: Option<i64>) -> Option<f64> {
    value.map(|ns| (ns as f64 / 1e6 * 1000.0).round() / 1000.0)
}

fn non_empty(value: &Option<String>) -> Option<&str> {
    value
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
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
