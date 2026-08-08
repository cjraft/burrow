//! TUI 客户端 ↔ daemon 的 IPC 协议：Unix domain socket 上一问一答，
//! 每条消息一行 JSON（`\n` 分隔）。协议本身与传输解耦，编解码放这里。

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;

use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};

use crate::config::{self, TunnelConfig};

/// 客户端与 daemon 的协议版本。协议或配置加载语义变化时递增，客户端会无损
/// 重启旧 daemon（不停止 SSH 隧道），避免开发/升级后继续连接旧的内存状态。
pub const PROTOCOL_VERSION: u32 = 2;

/// socket 路径 `<config_dir>/daemon.sock`。
pub fn socket_path() -> Result<PathBuf> {
    Ok(config::config_dir()?.join("daemon.sock"))
}

/// daemon 的 pid 文件 `<config_dir>/daemon.pid`（单例判定用）。
pub fn pid_path() -> Result<PathBuf> {
    Ok(config::config_dir()?.join("daemon.pid"))
}

/// daemon 的日志文件 `<config_dir>/daemon.log`。拉起 daemon 时把它的 stderr
/// 重定向到这里，启动失败（bind socket / 加载配置报错等）时能留下线索，
/// 而不是丢进 /dev/null、只剩客户端一句笼统的「启动超时」。
pub fn log_path() -> Result<PathBuf> {
    Ok(config::config_dir()?.join("daemon.log"))
}

/// 客户端 → daemon 的请求。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Request {
    /// 心跳/存活探测
    Ping,
    /// 拉取全部隧道运行时快照（渲染用）
    Snapshot,
    /// 启动 / 停止 / 重启指定隧道
    Start(String),
    Stop(String),
    Restart(String),
    /// 新增一条隧道（daemon 落盘）
    Add(TunnelConfig),
    /// 用新配置替换某条隧道（按旧名字定位）
    Update {
        name: String,
        config: TunnelConfig,
    },
    /// 删除某条隧道
    Remove(String),
    /// 关停 daemon 自身；stop_tunnels=true 时连隧道一并杀掉
    Shutdown {
        stop_tunnels: bool,
    },
}

/// daemon → 客户端的响应。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Response {
    /// 操作成功、无额外数据
    Ok,
    /// Ping 的应答
    Pong,
    /// daemon 身份信息，用于发现仍在后台运行的旧版本。
    DaemonInfo { protocol_version: u32 },
    /// 快照数据
    Snapshot(Vec<TunnelView>),
    /// 出错，带可读信息
    Error(String),
}

/// 一条隧道的可序列化视图（`Tunnel` 含 Child/Instant 不可直接序列化，故拍平成 DTO）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TunnelView {
    pub name: String,
    pub ssh_host: String,
    pub route: String,
    pub local_port: u16,
    pub remote_host: String,
    pub remote_port: u16,
    /// 状态标签：Stopped/Starting/Connected/Reconnecting/Error
    pub state: String,
    pub pid: Option<u32>,
    pub restarts: u32,
    /// 已连时长（秒），未连为 None
    pub uptime_secs: Option<u64>,
    /// 最近一条错误（Error 态时有）
    pub last_error: Option<String>,
    pub keepalive: bool,
    pub autostart: bool,
    /// 最近若干行 stderr 日志（详情页用）
    pub log_tail: Vec<String>,
}

impl TunnelView {
    /// 从视图重建静态配置（编辑表单用）。
    pub fn to_config(&self) -> TunnelConfig {
        TunnelConfig {
            name: self.name.clone(),
            ssh_host: self.ssh_host.clone(),
            local_port: self.local_port,
            remote_host: self.remote_host.clone(),
            remote_port: self.remote_port,
            keepalive: self.keepalive,
            autostart: self.autostart,
        }
    }
}

/// 把一行 JSON 写进流并换行。
pub fn write_msg<T: Serialize, W: Write>(w: &mut W, msg: &T) -> Result<()> {
    let line = serde_json::to_string(msg).context("序列化 IPC 消息失败")?;
    w.write_all(line.as_bytes())?;
    w.write_all(b"\n")?;
    w.flush()?;
    Ok(())
}

/// 从流读一行并反序列化为 T。
pub fn read_msg<T: for<'de> Deserialize<'de>, R: BufRead>(r: &mut R) -> Result<T> {
    let mut line = String::new();
    let n = r.read_line(&mut line)?;
    if n == 0 {
        return Err(anyhow!("连接已关闭（EOF）"));
    }
    serde_json::from_str(line.trim_end()).with_context(|| format!("解析 IPC 消息失败: {line:?}"))
}

/// 客户端便捷函数：连一次 socket，发一个请求、收一个响应。
pub fn round_trip(req: &Request) -> Result<Response> {
    let path = socket_path()?;
    let stream = UnixStream::connect(&path)
        .with_context(|| format!("连接 daemon socket 失败: {}", path.display()))?;
    let mut writer = stream.try_clone()?;
    let mut reader = BufReader::new(stream);
    write_msg(&mut writer, req)?;
    read_msg::<Response, _>(&mut reader)
}
