//! tunnel-manager：管理本机到远端（如 cz）的 SSH 端口转发隧道。
//!
//! 架构：常驻 daemon 是隧道的唯一管理者（负责 spawn/kill/保活/认领），
//! TUI 是瘦客户端。无参运行 = 进 TUI（自动确保 daemon 在跑）；
//! `--daemon` = 以 daemon 身份常驻（供 TUI 内部拉起，不作为用户接口）。

mod client;
mod config;
mod daemon;
mod ipc;
mod manager;
mod probe;
mod tunnel;
mod ui;

use std::process::ExitCode;

use ui::App;

fn main() -> ExitCode {
    let daemon_mode = std::env::args().any(|a| a == "--daemon");

    // 预检：没有 ssh 就没法建隧道，早退并给出可读提示。
    if !ssh_available() {
        eprintln!("找不到 `ssh` 命令，请确认已安装 OpenSSH（macOS 自带）。");
        return ExitCode::FAILURE;
    }

    if daemon_mode {
        // daemon 主循环（阻塞常驻）。
        if let Err(e) = daemon::run() {
            eprintln!("daemon 运行出错: {e:#}");
            return ExitCode::FAILURE;
        }
        return ExitCode::SUCCESS;
    }

    // TUI 客户端：先确保 daemon 在跑，再进界面。
    if let Err(e) = client::ensure_daemon() {
        eprintln!("无法启动后台 daemon: {e:#}");
        return ExitCode::FAILURE;
    }

    if let Err(e) = App::new().run() {
        eprintln!("运行出错: {e:#}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

/// 检测系统里是否有可用的 `ssh`。
fn ssh_available() -> bool {
    std::process::Command::new("ssh")
        .arg("-V")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}
