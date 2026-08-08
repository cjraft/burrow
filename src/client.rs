//! TUI 侧的 daemon 客户端：确保 daemon 在跑（不在就拉起并 detach），
//! 以及把请求发给 daemon 收响应。

use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context, Result};

use crate::ipc::{self, Request, Response};

/// 确保 daemon 在运行：先 Ping，连不上就用当前可执行文件 `--daemon` 拉起一个
/// detached 后台进程，然后等它把 socket 准备好（最多等 ~5s）。
pub fn ensure_daemon() -> Result<()> {
    if ping_ok() {
        return Ok(());
    }

    // socket 可连但协议不匹配，通常表示升级/重新构建后旧 daemon 仍在后台。
    // 无损关停它：保留 SSH 子进程，新 daemon 启动后会从配置加载并重新认领。
    if daemon_responds() {
        let _ = ipc::round_trip(&Request::Shutdown {
            stop_tunnels: false,
        });
        wait_for_daemon_exit();
    }

    // 拉起 daemon：脱离本进程（独立进程组 + 丢弃 stdin/stdout）。stderr 不丢弃，
    // 重定向到日志文件 —— 启动失败（bind socket / 加载配置报错等）时留下线索，
    // 不至于只剩下面那句笼统的「启动超时」。TUI 退出不影响 daemon。
    let exe = std::env::current_exe().context("获取自身可执行路径失败")?;
    let log_path = ipc::log_path()?;
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .with_context(|| format!("打开 daemon 日志失败: {}", log_path.display()))?;
    Command::new(exe)
        .arg("--daemon")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::from(log))
        .process_group(0)
        .spawn()
        .context("拉起 daemon 失败")?;

    // 轮询等待 daemon 就绪。
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if ping_ok() {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(100));
    }
    Err(anyhow!(
        "daemon 启动超时（5s 内未就绪）；详见日志 {}",
        log_path.display()
    ))
}

/// 发一个请求、收一个响应。
pub fn request(req: &Request) -> Result<Response> {
    ipc::round_trip(req)
}

/// Ping 一下 daemon 是否在。
fn ping_ok() -> bool {
    matches!(
        ipc::round_trip(&Request::Ping),
        Ok(Response::DaemonInfo { protocol_version })
            if protocol_version == ipc::PROTOCOL_VERSION
    )
}

/// socket 上是否存在一个能理解 Ping 的 daemon（包括旧协议版本）。
fn daemon_responds() -> bool {
    matches!(
        ipc::round_trip(&Request::Ping),
        Ok(Response::Pong) | Ok(Response::DaemonInfo { .. })
    )
}

fn wait_for_daemon_exit() {
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        if ipc::socket_path().map(|p| !p.exists()).unwrap_or(true) {
            return;
        }
        thread::sleep(Duration::from_millis(50));
    }
}
