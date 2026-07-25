//! tunnel-manager：一个纯 CLI 工具，运行即进入 TUI，用来配置、监控、管理
//! 本机到远端（如 cz）的 SSH 端口转发隧道。底层调用系统 `ssh -N -L ...`，
//! 复用 `~/.ssh/config` 里的 Host 别名与 ForwardAgent 认证，并内置掉线保活。

mod config;
mod manager;
mod probe;
mod tunnel;
mod ui;

use std::process::ExitCode;

use manager::Manager;
use ui::App;

fn main() -> ExitCode {
    // 预检：没有 ssh 就没法建隧道，早退并给出可读提示。
    if !ssh_available() {
        eprintln!("找不到 `ssh` 命令，请确认已安装 OpenSSH（macOS 自带）。");
        return ExitCode::FAILURE;
    }

    let mgr = match Manager::load() {
        Ok(m) => m,
        Err(e) => {
            eprintln!("加载配置失败: {e:#}");
            return ExitCode::FAILURE;
        }
    };

    if let Err(e) = App::new(mgr).run() {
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
