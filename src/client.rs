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

    // 拉起 daemon：脱离本进程（独立进程组 + 丢弃标准流），TUI 退出不影响它。
    let exe = std::env::current_exe().context("获取自身可执行路径失败")?;
    Command::new(exe)
        .arg("--daemon")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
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
    Err(anyhow!("daemon 启动超时（5s 内未就绪）"))
}

/// 发一个请求、收一个响应。
pub fn request(req: &Request) -> Result<Response> {
    ipc::round_trip(req)
}

/// Ping 一下 daemon 是否在。
fn ping_ok() -> bool {
    matches!(ipc::round_trip(&Request::Ping), Ok(Response::Pong))
}
