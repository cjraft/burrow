//! 轻量探测工具：本机端口是否可连、某 PID 是否还活着、扫描本工具起的 ssh 隧道。

use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::process::Command;
use std::time::Duration;

use crate::tunnel::MARKER_ENV;

/// 尝试连本机 `127.0.0.1:<port>`，能在超时内建立连接就认为隧道端口是通的。
pub fn port_open(port: u16, timeout: Duration) -> bool {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    TcpStream::connect_timeout(&addr, timeout).is_ok()
}

/// 一条被本工具标记（BURROW_MANAGED）的 ssh 隧道进程的关键信息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManagedProc {
    pub pid: u32,
    pub name: String,
    pub local_port: u16,
    pub ssh_host: String,
}

/// 扫描系统里所有带 `SetEnv=BURROW_MANAGED=<name>` 标记的 ssh 进程（即本工具起的隧道）。
/// 用 `ps -axww` 拿到完整命令行后逐行解析。daemon 重启后据此认领自己的隧道。
pub fn scan_managed_tunnels() -> Vec<ManagedProc> {
    let out = Command::new("ps")
        .args(["-axww", "-o", "pid=,command="])
        .output();
    let Ok(out) = out else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines().filter_map(parse_managed_line).collect()
}

/// 纯解析：从一行 `<pid> ssh -o SetEnv=BURROW_MANAGED=<name> ... -L <lp>:<rh>:<rp> <host>`
/// 中提取 ManagedProc。不是本工具标记的 ssh 行返回 None。
fn parse_managed_line(line: &str) -> Option<ManagedProc> {
    let mut toks = line.split_whitespace();
    let pid: u32 = toks.next()?.parse().ok()?;
    let rest: Vec<&str> = toks.collect();

    // 必须是 ssh 命令（可执行名为 ssh 或 .../ssh）
    if !rest.iter().any(|t| *t == "ssh" || t.ends_with("/ssh")) {
        return None;
    }

    // 提取标记里的隧道名：token 形如 `SetEnv=BURROW_MANAGED=<name>`
    let key = format!("SetEnv={MARKER_ENV}=");
    let name = rest
        .iter()
        .find_map(|t| t.strip_prefix(&key))
        .map(|s| s.to_string())?;

    // 提取 -L 的转发规格（`-L` 与值分开，或 `-L<value>` 连写都容错）
    let mut lspec: Option<&str> = None;
    let mut it = rest.iter();
    while let Some(t) = it.next() {
        if *t == "-L" {
            lspec = it.next().copied();
            break;
        }
        if let Some(v) = t.strip_prefix("-L") {
            if !v.is_empty() {
                lspec = Some(v);
                break;
            }
        }
    }
    let local_port: u16 = lspec?.split(':').next()?.parse().ok()?;

    // ssh_host 是命令行最后一个 token
    let ssh_host = (*rest.last()?).to_string();

    Some(ManagedProc {
        pid,
        name,
        local_port,
        ssh_host,
    })
}

/// 用 `kill(pid, 0)` 探测进程是否存活（不真正发信号）。
/// 用于重认领上次遗留在后台的 ssh 子进程。
#[cfg(unix)]
pub fn pid_alive(pid: u32) -> bool {
    // SAFETY: signal 0 只做权限/存在性检查，不投递信号。
    let ret = unsafe { libc_kill(pid as i32, 0) };
    if ret == 0 {
        return true;
    }
    // errno == EPERM 说明进程存在但无权限（仍算存活）；ESRCH 才是不存在。
    matches!(errno(), EPERM)
}

#[cfg(not(unix))]
pub fn pid_alive(_pid: u32) -> bool {
    false
}

// ---- 极简 libc 绑定：只用到 kill 与 errno，避免额外依赖 ----

#[cfg(unix)]
const EPERM: i32 = 1;

#[cfg(unix)]
extern "C" {
    #[link_name = "kill"]
    fn c_kill(pid: i32, sig: i32) -> i32;
    #[link_name = "__error"]
    fn c_error_location() -> *mut i32; // macOS/BSD 上的 errno 位置
}

#[cfg(unix)]
unsafe fn libc_kill(pid: i32, sig: i32) -> i32 {
    c_kill(pid, sig)
}

#[cfg(unix)]
fn errno() -> i32 {
    // SAFETY: __error 返回本线程 errno 的指针，读取有效。
    unsafe { *c_error_location() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn detects_occupied_port() {
        // 绑一个临时端口 → port_open 应为 true
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        assert!(port_open(port, Duration::from_millis(300)));
    }

    #[test]
    fn detects_free_port() {
        // 绑后立刻释放，端口大概率空闲 → port_open 应为 false
        let port = {
            let l = TcpListener::bind(("127.0.0.1", 0)).unwrap();
            l.local_addr().unwrap().port()
        }; // listener 在此 drop，端口释放
        assert!(!port_open(port, Duration::from_millis(200)));
    }

    #[test]
    fn parses_managed_ssh_line() {
        let line = "12345 ssh -o SetEnv=BURROW_MANAGED=cz-mongo -N -o ExitOnForwardFailure=yes \
                    -o ServerAliveInterval=30 -o ServerAliveCountMax=3 -o BatchMode=yes \
                    -L 27017:127.0.0.1:27017 cz";
        let p = parse_managed_line(line).expect("应解析成功");
        assert_eq!(p.pid, 12345);
        assert_eq!(p.name, "cz-mongo");
        assert_eq!(p.local_port, 27017);
        assert_eq!(p.ssh_host, "cz");
    }

    #[test]
    fn ignores_unmarked_ssh_line() {
        // 没有 BURROW_MANAGED 标记的 ssh（如用户手敲 / VS Code）不应被认领
        let line = "999 ssh -N -L 27017:127.0.0.1:27017 cz";
        assert!(parse_managed_line(line).is_none());
    }

    #[test]
    fn ignores_non_ssh_line() {
        let line = "111 /usr/bin/some-daemon --SetEnv=BURROW_MANAGED=fake -L 1:2:3 host";
        assert!(parse_managed_line(line).is_none());
    }
}
