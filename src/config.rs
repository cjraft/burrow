//! 隧道配置的持久化：读写 `~/Library/Application Support/tunnel-manager/tunnels.toml`
//! （macOS 下 `directories` 解析到该目录；找不到时回退到 `~/.config/tunnel-manager`）。

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

/// 一条隧道的静态配置（可被用户在 TUI 里增删改）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TunnelConfig {
    /// 唯一标识，如 "cz-mongo"
    pub name: String,
    /// `~/.ssh/config` 里的 Host 别名，如 "cz"
    pub ssh_host: String,
    /// 本机监听端口，如 27017
    pub local_port: u16,
    /// 目标侧地址，默认 "127.0.0.1"（相对 ssh_host 而言的 loopback）
    #[serde(default = "default_remote_host")]
    pub remote_host: String,
    /// 目标侧端口，如 27017
    pub remote_port: u16,
    /// 掉线是否自动重连（保活）
    #[serde(default = "default_true")]
    pub keepalive: bool,
    /// 启动 TUI 时是否自动拉起
    #[serde(default)]
    pub autostart: bool,
}

fn default_remote_host() -> String {
    "127.0.0.1".to_string()
}

fn default_true() -> bool {
    true
}

impl TunnelConfig {
    /// 供 TUI 展示的 `local → remote` 摘要，如 `27017 → 127.0.0.1:27017`。
    pub fn route_summary(&self) -> String {
        format!(
            "{} → {}:{}",
            self.local_port, self.remote_host, self.remote_port
        )
    }

    /// 校验字段是否可用于建隧道；返回第一条错误信息。
    pub fn validate(&self) -> std::result::Result<(), String> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err("name 不能为空".into());
        }
        // name 会作为 ssh 进程标记 TM_MANAGED=<name> 写进命令行，供 daemon 重启后
        // 扫描认领。为保证标记可被无歧义解析，限定为字母/数字/-/_（不含空格等）。
        if !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err("name 只能包含字母、数字、- 和 _".into());
        }
        if self.ssh_host.trim().is_empty() {
            return Err("ssh_host 不能为空".into());
        }
        if self.local_port == 0 {
            return Err("local_port 必须为 1-65535".into());
        }
        if self.remote_port == 0 {
            return Err("remote_port 必须为 1-65535".into());
        }
        if self.remote_host.trim().is_empty() {
            return Err("remote_host 不能为空".into());
        }
        Ok(())
    }
}

/// 磁盘上的顶层配置文件结构：`[[tunnel]]` 数组。
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct ConfigFile {
    #[serde(default, rename = "tunnel")]
    pub tunnels: Vec<TunnelConfig>,
}

/// 返回配置目录（不存在则创建）。
pub fn config_dir() -> Result<PathBuf> {
    let dir = ProjectDirs::from("", "", "tunnel-manager")
        .map(|p| p.config_dir().to_path_buf())
        .unwrap_or_else(|| {
            // 极端情况下的回退：~/.config/tunnel-manager
            let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
            Path::new(&home).join(".config").join("tunnel-manager")
        });
    fs::create_dir_all(&dir)
        .with_context(|| format!("创建配置目录失败: {}", dir.display()))?;
    Ok(dir)
}

/// 配置文件路径 `<config_dir>/tunnels.toml`。
pub fn config_path() -> Result<PathBuf> {
    Ok(config_dir()?.join("tunnels.toml"))
}

/// 读取隧道配置；文件不存在时写入一份带 cz-mongo 示例（注释）的空配置并返回空列表。
pub fn load() -> Result<Vec<TunnelConfig>> {
    let path = config_path()?;
    if !path.exists() {
        write_starter_file(&path)?;
        return Ok(Vec::new());
    }
    let text = fs::read_to_string(&path)
        .with_context(|| format!("读取配置失败: {}", path.display()))?;
    let cfg: ConfigFile = toml::from_str(&text)
        .with_context(|| format!("解析配置失败: {}", path.display()))?;
    Ok(cfg.tunnels)
}

/// 将隧道列表写回磁盘（覆盖）。
pub fn save(tunnels: &[TunnelConfig]) -> Result<()> {
    let path = config_path()?;
    let cfg = ConfigFile {
        tunnels: tunnels.to_vec(),
    };
    let text = toml::to_string_pretty(&cfg).context("序列化配置失败")?;
    let header = "# tunnel-manager 隧道配置\n# 由 TUI 自动管理，也可手动编辑后重启生效。\n\n";
    fs::write(&path, format!("{header}{text}"))
        .with_context(|| format!("写入配置失败: {}", path.display()))?;
    Ok(())
}

/// 首次运行时写一份带示例注释的空配置，方便用户照抄。
fn write_starter_file(path: &Path) -> Result<()> {
    let starter = r#"# tunnel-manager 隧道配置
# 由 TUI 自动管理，也可手动编辑后重启生效。
#
# 每条隧道形如（在 TUI 里按 a 新增，无需手写）：
#
# [[tunnel]]
# name = "cz-mongo"          # 唯一名字
# ssh_host = "cz"            # ~/.ssh/config 里的 Host 别名
# local_port = 27017         # 本机监听端口
# remote_host = "127.0.0.1"  # 目标机上的地址（默认 loopback）
# remote_port = 27017        # 目标机上的端口
# keepalive = true           # 掉线自动重连
# autostart = false          # 启动 TUI 时自动拉起
"#;
    fs::write(path, starter)
        .with_context(|| format!("初始化配置失败: {}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> TunnelConfig {
        TunnelConfig {
            name: "cz-mongo".into(),
            ssh_host: "cz".into(),
            local_port: 27017,
            remote_host: "127.0.0.1".into(),
            remote_port: 27017,
            keepalive: true,
            autostart: false,
        }
    }

    #[test]
    fn valid_config_passes() {
        assert!(sample().validate().is_ok());
    }

    #[test]
    fn empty_name_rejected() {
        let mut c = sample();
        c.name = "  ".into();
        assert!(c.validate().is_err());
    }

    #[test]
    fn name_with_illegal_chars_rejected() {
        for bad in ["cz mongo", "cz/mongo", "cz.mongo", "cz=mongo", "牛牛"] {
            let mut c = sample();
            c.name = bad.into();
            assert!(c.validate().is_err(), "应拒绝非法 name: {bad:?}");
        }
        // 合法字符集应通过
        let mut c = sample();
        c.name = "cz-mongo_2".into();
        assert!(c.validate().is_ok());
    }

    #[test]
    fn empty_ssh_host_rejected() {
        let mut c = sample();
        c.ssh_host = String::new();
        assert!(c.validate().is_err());
    }

    #[test]
    fn zero_ports_rejected() {
        let mut c = sample();
        c.local_port = 0;
        assert!(c.validate().is_err());
        let mut c = sample();
        c.remote_port = 0;
        assert!(c.validate().is_err());
    }

    #[test]
    fn route_summary_format() {
        assert_eq!(sample().route_summary(), "27017 → 127.0.0.1:27017");
    }

    #[test]
    fn roundtrips_through_toml() {
        // 单条隧道写成 TOML 再读回，字段应一致。
        let text = toml::to_string_pretty(&ConfigFile {
            tunnels: vec![sample()],
        })
        .unwrap();
        let back: ConfigFile = toml::from_str(&text).unwrap();
        assert_eq!(back.tunnels.len(), 1);
        assert_eq!(back.tunnels[0].name, "cz-mongo");
        assert_eq!(back.tunnels[0].local_port, 27017);
        assert!(back.tunnels[0].keepalive);
    }

    #[test]
    fn remote_host_defaults_when_omitted() {
        // 省略 remote_host 时应回落到 127.0.0.1（serde default）。
        let text = r#"
            [[tunnel]]
            name = "t"
            ssh_host = "cz"
            local_port = 1
            remote_port = 2
        "#;
        let cfg: ConfigFile = toml::from_str(text).unwrap();
        assert_eq!(cfg.tunnels[0].remote_host, "127.0.0.1");
        assert!(cfg.tunnels[0].keepalive); // default_true
    }
}
