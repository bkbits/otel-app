//! 模型服务商（provider）与模型配置的持久化：SQLite 存储、CRUD 与默认项解析。
//!
//! 一个 provider 支持多个模型；每个模型记录模型名、展示名、上下文长度、
//! 最大输出长度与是否支持图片。默认 provider / 默认模型通过 `is_default` 标记，
//! 全库各至多一个。

use anyhow::Context;
use rusqlite::types::Value;
use rusqlite::{Row, params, params_from_iter};

use crate::db::Pool;

/// provider / model 表结构（由 `db::init` 一并执行）。
pub const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS providers (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  name TEXT NOT NULL,
  kind TEXT NOT NULL DEFAULT 'openai',
  base_url TEXT NOT NULL DEFAULT '',
  api_key TEXT NOT NULL DEFAULT '',
  enabled INTEGER NOT NULL DEFAULT 1,
  is_default INTEGER NOT NULL DEFAULT 0,
  created_ms INTEGER NOT NULL DEFAULT 0,
  updated_ms INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS provider_models (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  provider_id INTEGER NOT NULL,
  name TEXT NOT NULL,
  display_name TEXT NOT NULL DEFAULT '',
  context_length INTEGER NOT NULL DEFAULT 0,
  max_output_tokens INTEGER NOT NULL DEFAULT 0,
  supports_images INTEGER NOT NULL DEFAULT 0,
  is_default INTEGER NOT NULL DEFAULT 0,
  sort_order INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_provider_models_provider ON provider_models(provider_id);
"#;

/// 模型配置（返回给前端时不含密钥）。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelRow {
    pub id: i64,
    pub name: String,
    pub display_name: String,
    pub context_length: i64,
    pub max_output_tokens: i64,
    pub supports_images: bool,
    pub is_default: bool,
}

/// provider 配置；`api_key` 不参与序列化，仅供服务端建模使用。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderRow {
    pub id: i64,
    pub name: String,
    /// "openai" | "anthropic"
    pub kind: String,
    pub base_url: String,
    pub enabled: bool,
    pub is_default: bool,
    /// 是否已配置密钥
    pub has_key: bool,
    /// 密钥提示（如 `sk-a…cdef`），为空表示未配置
    pub key_hint: String,
    #[serde(skip_serializing)]
    pub api_key: String,
    pub models: Vec<ModelRow>,
}

/// 前端提交的模型配置；`id` 为空表示新增。
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInput {
    #[serde(default)]
    pub id: Option<i64>,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub context_length: i64,
    #[serde(default)]
    pub max_output_tokens: i64,
    #[serde(default)]
    pub supports_images: bool,
    #[serde(default)]
    pub is_default: bool,
}

/// 前端提交的 provider 配置。
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderInput {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub base_url: String,
    /// 为空表示保持原密钥不变
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    #[serde(default)]
    pub models: Vec<ModelInput>,
}

fn default_enabled() -> bool {
    true
}

/// 模型服务商类型；未知值按 openai 兼容处理。
pub fn normalize_kind(kind: &str) -> &'static str {
    match kind.trim().to_lowercase().as_str() {
        "anthropic" | "claude" | "anthropic-compatible" => "anthropic",
        _ => "openai",
    }
}

/// 全部 provider（含模型），默认项优先。
pub fn list_providers(pool: &Pool) -> anyhow::Result<Vec<ProviderRow>> {
    let conn = pool.get()?;
    let mut stmt = conn.prepare(
        "SELECT id, name, kind, base_url, api_key, enabled, is_default
         FROM providers ORDER BY is_default DESC, id ASC",
    )?;
    let rows = stmt.query_map([], row_to_provider)?;
    let mut providers = Vec::new();
    for row in rows {
        providers.push(row?);
    }

    let mut models_stmt = conn.prepare(
        "SELECT id, name, display_name, context_length, max_output_tokens, supports_images, is_default
         FROM provider_models WHERE provider_id = ? ORDER BY is_default DESC, sort_order ASC, id ASC",
    )?;
    for provider in &mut providers {
        let rows = models_stmt.query_map([provider.id], row_to_model)?;
        for row in rows {
            provider.models.push(row?);
        }
    }
    Ok(providers)
}

/// 单个 provider（含模型）。
pub fn get_provider(pool: &Pool, id: i64) -> anyhow::Result<Option<ProviderRow>> {
    Ok(list_providers(pool)?.into_iter().find(|item| item.id == id))
}

/// 新建 provider，随后写入其模型；首个 provider 自动成为默认。
pub fn create_provider(pool: &Pool, input: &ProviderInput) -> anyhow::Result<i64> {
    let name = input.name.trim();
    anyhow::ensure!(!name.is_empty(), "provider 名称不能为空");
    let enabled = input.enabled;
    let mut conn = pool.get()?;
    let tx = conn.transaction()?;
    let now = now_ms();
    tx.execute(
        "INSERT INTO providers (name, kind, base_url, api_key, enabled, is_default, created_ms, updated_ms)
         VALUES (?, ?, ?, ?, ?, 0, ?, ?)",
        params![
            name,
            normalize_kind(&input.kind),
            input.base_url.trim(),
            input.api_key.clone().unwrap_or_default(),
            enabled as i64,
            now,
            now
        ],
    )?;
    let id = tx.last_insert_rowid();
    write_models(&tx, id, &input.models)?;
    let count: i64 = tx.query_row("SELECT COUNT(*) FROM providers", [], |row| row.get(0))?;
    if count == 1 {
        tx.execute(
            "UPDATE providers SET is_default = 1 WHERE id = ?",
            params![id],
        )?;
        tx.execute(
            "UPDATE provider_models SET is_default = 1 WHERE provider_id = ? AND id = (
                SELECT id FROM provider_models WHERE provider_id = ? ORDER BY sort_order ASC, id ASC LIMIT 1)",
            params![id, id],
        )?;
    }
    tx.commit()?;
    Ok(id)
}

/// 更新 provider 与其模型列表（列表内模型全量同步：有 id 更新、无 id 新增、缺失删除）。
pub fn update_provider(pool: &Pool, id: i64, input: &ProviderInput) -> anyhow::Result<()> {
    let name = input.name.trim();
    anyhow::ensure!(!name.is_empty(), "provider 名称不能为空");
    let mut conn = pool.get()?;
    let tx = conn.transaction()?;
    let exists: i64 = tx.query_row(
        "SELECT COUNT(*) FROM providers WHERE id = ?",
        params![id],
        |row| row.get(0),
    )?;
    anyhow::ensure!(exists > 0, "provider 不存在: {id}");

    tx.execute(
        "UPDATE providers SET name = ?, kind = ?, base_url = ?, enabled = ?, updated_ms = ? WHERE id = ?",
        params![
            name,
            normalize_kind(&input.kind),
            input.base_url.trim(),
            input.enabled as i64,
            now_ms(),
            id
        ],
    )?;
    if let Some(key) = input
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|key| !key.is_empty())
    {
        tx.execute(
            "UPDATE providers SET api_key = ? WHERE id = ?",
            params![key, id],
        )?;
    }

    write_models(&tx, id, &input.models)?;
    tx.commit()?;
    Ok(())
}

/// 删除 provider 及其模型；若删除的是默认项，则顺延给下一个 provider。
pub fn delete_provider(pool: &Pool, id: i64) -> anyhow::Result<()> {
    let mut conn = pool.get()?;
    let tx = conn.transaction()?;
    let was_default: i64 = tx.query_row(
        "SELECT is_default FROM providers WHERE id = ?",
        params![id],
        |row| row.get(0),
    )?;
    tx.execute(
        "DELETE FROM provider_models WHERE provider_id = ?",
        params![id],
    )?;
    tx.execute("DELETE FROM providers WHERE id = ?", params![id])?;
    if was_default == 1 {
        let next: Option<i64> = tx
            .query_row(
                "SELECT id FROM providers WHERE enabled = 1 ORDER BY id ASC LIMIT 1",
                [],
                |row| row.get(0),
            )
            .ok();
        if let Some(next) = next {
            tx.execute(
                "UPDATE providers SET is_default = 1 WHERE id = ?",
                params![next],
            )?;
            tx.execute(
                "UPDATE provider_models SET is_default = 1 WHERE provider_id = ? AND id = (
                    SELECT id FROM provider_models WHERE provider_id = ? ORDER BY sort_order ASC, id ASC LIMIT 1)",
                params![next, next],
            )?;
        }
    }
    tx.commit()?;
    Ok(())
}

/// 设置默认 provider 与默认模型（两者必须匹配）。
pub fn set_defaults(pool: &Pool, provider_id: i64, model_id: Option<i64>) -> anyhow::Result<()> {
    let mut conn = pool.get()?;
    let tx = conn.transaction()?;
    let exists: i64 = tx.query_row(
        "SELECT COUNT(*) FROM providers WHERE id = ?",
        params![provider_id],
        |row| row.get(0),
    )?;
    anyhow::ensure!(exists > 0, "provider 不存在: {provider_id}");
    if let Some(model_id) = model_id {
        let matched: i64 = tx.query_row(
            "SELECT COUNT(*) FROM provider_models WHERE id = ? AND provider_id = ?",
            params![model_id, provider_id],
            |row| row.get(0),
        )?;
        anyhow::ensure!(matched > 0, "模型不属于该 provider: {model_id}");
    }

    tx.execute(
        "UPDATE providers SET is_default = (id = ?)",
        params![provider_id],
    )?;
    tx.execute(
        "UPDATE provider_models SET is_default = 0 WHERE provider_id != ?",
        params![provider_id],
    )?;
    match model_id {
        Some(model_id) => {
            tx.execute(
                "UPDATE provider_models SET is_default = (id = ?) WHERE provider_id = ?",
                params![model_id, provider_id],
            )?;
        }
        None => {
            tx.execute(
                "UPDATE provider_models SET is_default = 0 WHERE provider_id = ?",
                params![provider_id],
            )?;
        }
    }
    tx.commit()?;
    Ok(())
}

/// 解析默认 provider 与默认模型：默认标记优先，其次取第一个启用项。
pub fn default_llm(pool: &Pool) -> anyhow::Result<Option<(ProviderRow, ModelRow)>> {
    let providers = list_providers(pool)?;
    let Some(provider) = providers
        .into_iter()
        .filter(|item| item.enabled)
        .max_by_key(|item| (item.is_default, std::cmp::Reverse(item.id)))
    else {
        return Ok(None);
    };
    let model = provider
        .models
        .iter()
        .find(|model| model.is_default)
        .or_else(|| provider.models.first())
        .cloned();
    Ok(model.map(|model| (provider, model)))
}

/// 密钥提示：保留头尾少量字符，避免明文回显。
pub fn key_hint(api_key: &str) -> String {
    let chars: Vec<char> = api_key.chars().collect();
    if chars.len() <= 8 {
        return if chars.is_empty() {
            String::new()
        } else {
            "••••".to_string()
        };
    }
    let head: String = chars.iter().take(4).collect();
    let tail: String = chars.iter().skip(chars.len() - 4).collect();
    format!("{head}…{tail}")
}

fn row_to_provider(row: &Row<'_>) -> rusqlite::Result<ProviderRow> {
    let api_key: String = row.get(4)?;
    Ok(ProviderRow {
        id: row.get(0)?,
        name: row.get(1)?,
        kind: row.get(2)?,
        base_url: row.get(3)?,
        enabled: row.get::<_, i64>(5)? == 1,
        is_default: row.get::<_, i64>(6)? == 1,
        has_key: !api_key.is_empty(),
        key_hint: key_hint(&api_key),
        api_key,
        models: Vec::new(),
    })
}

fn row_to_model(row: &Row<'_>) -> rusqlite::Result<ModelRow> {
    Ok(ModelRow {
        id: row.get(0)?,
        name: row.get(1)?,
        display_name: row.get(2)?,
        context_length: row.get(3)?,
        max_output_tokens: row.get(4)?,
        supports_images: row.get::<_, i64>(5)? == 1,
        is_default: row.get::<_, i64>(6)? == 1,
    })
}

/// 全量同步某个 provider 的模型列表。
fn write_models(
    tx: &rusqlite::Transaction<'_>,
    provider_id: i64,
    models: &[ModelInput],
) -> anyhow::Result<()> {
    let mut seen: Vec<i64> = Vec::new();
    let mut default_id: Option<i64> = None;
    for (index, model) in models.iter().enumerate() {
        let name = model.name.trim();
        anyhow::ensure!(!name.is_empty(), "模型名不能为空");
        let display_name = if model.display_name.trim().is_empty() {
            name
        } else {
            model.display_name.trim()
        };
        let id = match model.id {
            Some(id) => {
                let matched: i64 = tx.query_row(
                    "SELECT COUNT(*) FROM provider_models WHERE id = ? AND provider_id = ?",
                    params![id, provider_id],
                    |row| row.get(0),
                )?;
                if matched > 0 {
                    tx.execute(
                        "UPDATE provider_models SET name = ?, display_name = ?, context_length = ?,
                            max_output_tokens = ?, supports_images = ?, sort_order = ?, is_default = 0
                         WHERE id = ?",
                        params![
                            name,
                            display_name,
                            model.context_length.max(0),
                            model.max_output_tokens.max(0),
                            model.supports_images as i64,
                            index as i64,
                            id
                        ],
                    )?;
                    id
                } else {
                    insert_model(tx, provider_id, model, name, display_name, index)?
                }
            }
            None => insert_model(tx, provider_id, model, name, display_name, index)?,
        };
        seen.push(id);
        if model.is_default && default_id.is_none() {
            default_id = Some(id);
        }
    }

    if seen.is_empty() {
        tx.execute(
            "DELETE FROM provider_models WHERE provider_id = ?",
            params![provider_id],
        )?;
        return Ok(());
    }
    let placeholders = seen.iter().map(|_| "?").collect::<Vec<_>>().join(",");
    let mut args: Vec<Value> = vec![Value::Integer(provider_id)];
    args.extend(seen.iter().copied().map(Value::Integer));
    tx.execute(
        &format!(
            "DELETE FROM provider_models WHERE provider_id = ? AND id NOT IN ({placeholders})"
        ),
        params_from_iter(args.iter()),
    )?;
    tx.execute(
        "UPDATE provider_models SET is_default = (id = ?) WHERE provider_id = ?",
        params![default_id.unwrap_or(-1), provider_id],
    )?;
    Ok(())
}

fn insert_model(
    tx: &rusqlite::Transaction<'_>,
    provider_id: i64,
    model: &ModelInput,
    name: &str,
    display_name: &str,
    index: usize,
) -> anyhow::Result<i64> {
    tx.execute(
        "INSERT INTO provider_models (provider_id, name, display_name, context_length, max_output_tokens,
            supports_images, is_default, sort_order)
         VALUES (?, ?, ?, ?, ?, ?, 0, ?)",
        params![
            provider_id,
            name,
            display_name,
            model.context_length.max(0),
            model.max_output_tokens.max(0),
            model.supports_images as i64,
            index as i64
        ],
    )
    .context("写入模型失败")?;
    Ok(tx.last_insert_rowid())
}

fn now_ms() -> i64 {
    (crate::model::now_ns() / 1_000_000) as i64
}
