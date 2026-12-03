use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// 服务端监听配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerConfig {
    /// 监听地址，默认 127.0.0.1
    pub host: String,
    /// 监听端口，默认 6799
    pub port: u16,
    /// 证书路径，为空则不启用 TLS
    pub cert: Option<String>,
    /// 证书私钥路径，为空则不启用 TLS
    pub key: Option<String>,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".to_string(),
            port: 6799,
            cert: None,
            key: None,
        }
    }
}

/// 账号与对接密钥配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UserConfig {
    pub username: String,
    pub password: String,
    /// OTLP 对接密钥
    pub appkey: String,
}

impl Default for UserConfig {
    fn default() -> Self {
        Self {
            username: "admin".to_string(),
            password: "admin@123".to_string(),
            appkey: "FZHrX67Q7TWRwOCIHbrtYHYt".to_string(),
        }
    }
}

/// 存储配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DatabaseConfig {
    /// SQLite 数据库文件路径
    pub path: String,
}

impl Default for DatabaseConfig {
    fn default() -> Self {
        Self {
            path: "./data/otel.db".to_string(),
        }
    }
}

/// 顶层配置。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AppConfig {
    pub server: ServerConfig,
    pub user: UserConfig,
    pub database: DatabaseConfig,
    /// 前端静态文件目录（存在时由服务端托管）
    pub static_dir: Option<String>,
}

impl AppConfig {
    /// 按 CLI 参数加载配置：`otel-app [config_path]`。
    ///
    /// 未指定路径时依次尝试 `config.yml`、`config.yaml`；均不存在则使用默认配置。
    pub fn load(cli_path: Option<&str>) -> anyhow::Result<(Self, Option<PathBuf>)> {
        let path = match cli_path {
            Some(p) => {
                let p = PathBuf::from(p);
                anyhow::ensure!(p.exists(), "配置文件不存在: {}", p.display());
                Some(p)
            }
            None => ["config.yml", "config.yaml"]
                .iter()
                .map(PathBuf::from)
                .find(|p| p.exists()),
        };

        let Some(path) = path else {
            return Ok((Self::default(), None));
        };

        let text = std::fs::read_to_string(&path)?;
        let config: AppConfig = serde_yaml::from_str(&text)?;
        Ok((config, Some(path)))
    }

    /// 数据库文件路径（相对路径以配置文件所在目录为基准）。
    pub fn database_path(&self, config_path: Option<&Path>) -> PathBuf {
        let raw = Path::new(&self.database.path);
        if raw.is_absolute() {
            return raw.to_path_buf();
        }
        match config_path.and_then(|p| p.parent()) {
            Some(dir) if !dir.as_os_str().is_empty() => dir.join(raw),
            _ => raw.to_path_buf(),
        }
    }

    /// 静态文件目录（相对路径以配置文件所在目录为基准）。
    pub fn static_path(&self, config_path: Option<&Path>) -> Option<PathBuf> {
        let raw = self.static_dir.as_deref()?;
        let path = Path::new(raw);
        if path.is_absolute() {
            return Some(path.to_path_buf());
        }
        match config_path.and_then(|p| p.parent()) {
            Some(dir) if !dir.as_os_str().is_empty() => Some(dir.join(path)),
            _ => Some(path.to_path_buf()),
        }
    }
}
