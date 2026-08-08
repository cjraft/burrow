//! 常驻 daemon：隧道的唯一管理者。
//!
//! 独占持有 `Manager`，监听 Unix domain socket 接收 TUI 客户端的命令，
//! 每 ~0.5s 跑一次保活 `tick()`。TUI 开不开都不影响 —— 保活永在线。
//!
//! 单例：靠 socket 文件本身。启动时若已有活着的 daemon（能连上旧 socket），
//! 就退出不抢；否则清掉残留 socket 文件、bind 新的。

use std::io::BufReader;
use std::os::unix::net::{UnixListener, UnixStream};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};

use crate::ipc::{self, Request, Response};
use crate::manager::Manager;

/// 保活 tick 周期。
const TICK: Duration = Duration::from_millis(500);
/// listener 轮询超时（够短以保证 tick 及时、够长以免空转）。
const POLL: Duration = Duration::from_millis(200);

/// daemon 主入口（`burrow --daemon` 时调用）。
pub fn run() -> Result<()> {
    // 一行启动标记（写进 stderr → daemon.log），把不同次启动分隔开，便于排查。
    eprintln!(
        "--- burrow daemon 启动 pid={} t={}s ---",
        std::process::id(),
        epoch_secs()
    );

    let sock = ipc::socket_path()?;

    // 单例判定：能连上旧 socket 说明已有活 daemon → 让位退出。
    if UnixStream::connect(&sock).is_ok() {
        eprintln!("daemon 已在运行，退出。");
        return Ok(());
    }
    // 连不上：可能是残留的死 socket 文件，删掉重建。
    if sock.exists() {
        let _ = std::fs::remove_file(&sock);
    }

    let listener = UnixListener::bind(&sock)
        .with_context(|| format!("bind socket 失败: {}", sock.display()))?;
    listener
        .set_nonblocking(true)
        .context("设置 socket 非阻塞失败")?;

    // 写 pid 文件（诊断用；单例主要靠 socket）。
    if let Ok(pidp) = ipc::pid_path() {
        let _ = std::fs::write(&pidp, std::process::id().to_string());
    }

    let mut mgr = Manager::load().context("加载隧道失败")?;

    let mut last_tick = Instant::now();
    loop {
        // 接受并处理一个连接（非阻塞）。
        match listener.accept() {
            Ok((stream, _)) => {
                if handle_client(stream, &mut mgr) {
                    // 收到 Shutdown：清理后退出。
                    cleanup(&sock);
                    return Ok(());
                }
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                // 没有连接，睡一小会儿再看，避免忙等。
                std::thread::sleep(POLL);
            }
            Err(e) => {
                eprintln!("accept 出错: {e}");
                std::thread::sleep(POLL);
            }
        }

        // 到点就跑保活。
        if last_tick.elapsed() >= TICK {
            mgr.tick();
            last_tick = Instant::now();
        }
    }
}

/// 处理一个客户端连接（一问一答）。返回 true 表示收到 Shutdown、daemon 应退出。
fn handle_client(stream: UnixStream, mgr: &mut Manager) -> bool {
    // 单次交互设一个读超时，避免坏客户端把 daemon 卡住。
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut writer = match stream.try_clone() {
        Ok(w) => w,
        Err(_) => return false,
    };
    let mut reader = BufReader::new(stream);

    let req: Request = match ipc::read_msg(&mut reader) {
        Ok(r) => r,
        Err(_) => return false, // 读不到完整请求，放弃这个连接
    };

    let mut shutdown = false;
    let resp = match req {
        Request::Ping => Response::DaemonInfo {
            protocol_version: ipc::PROTOCOL_VERSION,
        },
        Request::Snapshot => Response::Snapshot(mgr.snapshot()),
        Request::Start(name) => to_resp(mgr.start(&name)),
        Request::Stop(name) => to_resp(mgr.stop(&name)),
        Request::Restart(name) => to_resp(mgr.restart(&name)),
        Request::Add(cfg) => to_resp(mgr.add(cfg)),
        Request::Update { name, config } => to_resp(mgr.update(&name, config)),
        Request::Remove(name) => to_resp(mgr.remove(&name)),
        Request::Shutdown { stop_tunnels } => {
            if stop_tunnels {
                mgr.stop_all();
            }
            shutdown = true;
            Response::Ok
        }
    };

    let _ = ipc::write_msg(&mut writer, &resp);
    shutdown
}

/// 把 `Result<()>` 转成 IPC 响应。
fn to_resp(r: Result<()>) -> Response {
    match r {
        Ok(()) => Response::Ok,
        Err(e) => Response::Error(format!("{e:#}")),
    }
}

/// 退出前清理 socket / pid 文件。
fn cleanup(sock: &std::path::Path) {
    let _ = std::fs::remove_file(sock);
    if let Ok(pidp) = ipc::pid_path() {
        let _ = std::fs::remove_file(pidp);
    }
}

/// 当前 Unix 时间戳（秒），仅用于日志里区分不同次的 daemon 启动。
fn epoch_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
