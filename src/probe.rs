//! 轻量探测工具：本机端口是否可连、某 PID 是否还活着。

use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::Duration;

/// 尝试连本机 `127.0.0.1:<port>`，能在超时内建立连接就认为隧道端口是通的。
pub fn port_open(port: u16, timeout: Duration) -> bool {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    TcpStream::connect_timeout(&addr, timeout).is_ok()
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
}
