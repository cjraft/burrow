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
/// 客户端迟迟不读或不写时，让 daemon 能回到保活循环。
const CLIENT_IO_TIMEOUT: Duration = Duration::from_secs(5);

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
fn handle_client(mut stream: UnixStream, mgr: &mut Manager) -> bool {
    // macOS 的 accept 会继承 listener 的非阻塞模式。只有 accept 需要轮询；
    // 已连接的流要等客户端腾出空间，否则较大的快照会在缓冲区满时写到一半。
    if let Err(e) = stream
        .set_nonblocking(false)
        .and_then(|_| stream.set_read_timeout(Some(CLIENT_IO_TIMEOUT)))
        .and_then(|_| stream.set_write_timeout(Some(CLIENT_IO_TIMEOUT)))
    {
        eprintln!("设置 IPC 连接失败: {e}");
        return false;
    }

    let req: Request = match ipc::read_msg(&mut BufReader::new(&stream)) {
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

    if let Err(e) = ipc::write_msg(&mut stream, &resp) {
        eprintln!("发送 IPC 响应失败: {e:#}");
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config::TunnelConfig, tunnel::Tunnel};

    #[test]
    fn large_snapshot_delivers_full_log_tail() {
        let tunnel = Tunnel::new(TunnelConfig {
            name: "report".into(),
            ssh_host: "workspace".into(),
            local_port: 8765,
            remote_host: "127.0.0.1".into(),
            remote_port: 8765,
            keepalive: false,
            autostart: false,
        });
        let logs: Vec<_> = (0..50)
            .map(|i| format!("{i}: {}", "forwarded connection ".repeat(64)))
            .collect();
        tunnel.log.lock().unwrap().extend(logs.iter().cloned());
        let mut mgr = Manager {
            tunnels: vec![tunnel],
        };

        let (server, mut client) = UnixStream::pair().unwrap();
        // 在所有平台上模拟 macOS accept 返回的连接；快照超过 64 KiB。
        server.set_nonblocking(true).unwrap();
        client.set_read_timeout(Some(CLIENT_IO_TIMEOUT)).unwrap();
        ipc::write_msg(&mut client, &Request::Snapshot).unwrap();
        let handler = std::thread::spawn(move || handle_client(server, &mut mgr));

        let response: Response = ipc::read_msg(&mut BufReader::new(client)).unwrap();
        let Response::Snapshot(rows) = response else {
            panic!("应返回隧道快照")
        };
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].log_tail, logs);
        assert!(!handler.join().unwrap());
    }
}
