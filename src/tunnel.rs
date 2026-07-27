//! 单条隧道的运行时：负责拉起/杀掉系统 `ssh -N -L ...` 子进程、捕获 stderr、
//! 维护状态机。保活重连的调度在 `manager` 里，本模块只提供原子操作。

use std::collections::VecDeque;
use std::io::{BufRead, BufReader};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::config::TunnelConfig;
use crate::probe;

/// stderr 环形缓冲保留的最大行数。
const LOG_CAP: usize = 200;

/// ssh 进程的专属标记环境变量名。命令行里体现为 `-o SetEnv=BURROW_MANAGED=<name>`，
/// daemon 重启后靠它扫描、认领自己起的隧道（详见 probe::scan_managed_tunnels）。
pub const MARKER_ENV: &str = "BURROW_MANAGED";

/// 一条隧道的可见状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TunnelState {
    /// 未启动 / 已手动停止
    Stopped,
    /// 进程已拉起但端口还没通
    Starting,
    /// 进程活着且本机端口可连
    Connected,
    /// 保活中：上次挂了，正在退避等待重启
    Reconnecting,
    /// 出错并停止（保活关闭时），附带最后一条 stderr
    Error(String),
}

impl TunnelState {
    pub fn label(&self) -> &str {
        match self {
            TunnelState::Stopped => "Stopped",
            TunnelState::Starting => "Starting",
            TunnelState::Connected => "Connected",
            TunnelState::Reconnecting => "Reconnecting",
            TunnelState::Error(_) => "Error",
        }
    }
}

/// 一条隧道的运行时实例（配置 + 子进程 + 状态）。
pub struct Tunnel {
    pub config: TunnelConfig,
    pub state: TunnelState,
    /// 当前 ssh 子进程句柄（本进程亲自拉起的才有）。
    child: Option<Child>,
    /// 子进程 PID（含重认领的后台遗留进程，此时 child 为空）。
    pub pid: Option<u32>,
    /// 已成功连上的起始时刻，用于算 uptime。
    pub connected_since: Option<Instant>,
    /// 累计重启次数。
    pub restarts: u32,
    /// 保活退避：下一次允许重启的时刻。
    pub next_retry_at: Option<Instant>,
    /// 当前退避间隔（秒），指数增长。
    pub backoff_secs: u64,
    /// 因本地端口被占用而放弃自动重连（重连也必然失败，故停在 Error 等用户处理）。
    pub blocked: bool,
    /// stderr 环形日志（多线程共享，读取线程往里塞）。
    pub log: Arc<Mutex<VecDeque<String>>>,
}

impl Tunnel {
    pub fn new(config: TunnelConfig) -> Self {
        Tunnel {
            config,
            state: TunnelState::Stopped,
            child: None,
            pid: None,
            connected_since: None,
            restarts: 0,
            next_retry_at: None,
            backoff_secs: 1,
            blocked: false,
            log: Arc::new(Mutex::new(VecDeque::with_capacity(LOG_CAP))),
        }
    }

    /// 构造与原 SOP 等价的 ssh 参数，并带上本工具的专属标记：
    /// `ssh -o SetEnv=BURROW_MANAGED=<name> -N -o ExitOnForwardFailure=yes
    ///   -o ServerAliveInterval=30 -o ServerAliveCountMax=3 -o BatchMode=yes
    ///   -L local:rhost:rport host`
    ///
    /// `SetEnv=BURROW_MANAGED=<name>` 会出现在本地 ps 命令行里（远端 AcceptEnv 不匹配
    /// 时静默忽略、不影响连接），daemon 重启后据此扫描认领自己起的隧道。
    fn ssh_args(&self) -> Vec<String> {
        let c = &self.config;
        vec![
            "-o".into(),
            format!("SetEnv={}={}", MARKER_ENV, c.name),
            "-N".into(),
            "-o".into(),
            "ExitOnForwardFailure=yes".into(),
            "-o".into(),
            "ServerAliveInterval=30".into(),
            "-o".into(),
            "ServerAliveCountMax=3".into(),
            "-o".into(),
            "BatchMode=yes".into(),
            "-L".into(),
            format!("{}:{}:{}", c.local_port, c.remote_host, c.remote_port),
            c.ssh_host.clone(),
        ]
    }

    /// 便于日志/详情页展示的完整命令行。
    pub fn command_line(&self) -> String {
        format!("ssh {}", self.ssh_args().join(" "))
    }

    fn push_log(log: &Arc<Mutex<VecDeque<String>>>, line: String) {
        if let Ok(mut buf) = log.lock() {
            if buf.len() >= LOG_CAP {
                buf.pop_front();
            }
            buf.push_back(line);
        }
    }

    /// 拉起 ssh 子进程。已在运行则忽略（含 reclaim 的后台进程：此时 child 为
    /// 空但 pid 非空，若只看 child 会重复拉起、把老进程变成孤儿）。
    pub fn start(&mut self) {
        if self.child.is_some() || self.pid.is_some() {
            return;
        }
        // 本地端口预检：ssh 用了 ExitOnForwardFailure，若 local_port 已被占用会
        // 立即退出 → 若还开着 keepalive 就会无限重连、刷 Restarts。这里提前拦下，
        // 进入不参与自动重连的 blocked 态，把原因讲清楚，等用户换端口或停掉占用者。
        if probe::port_open(self.config.local_port, Duration::from_millis(200)) {
            let msg = format!(
                "本地端口 {} 已被占用（可能已有隧道或其它服务在监听），ssh 无法绑定；\
                 请改用别的 local_port，或先停掉占用该端口的进程后再启动",
                self.config.local_port
            );
            Self::push_log(&self.log, msg.clone());
            self.state = TunnelState::Error(msg);
            self.blocked = true;
            return;
        }
        self.blocked = false;

        let args = self.ssh_args();
        let mut cmd = Command::new("ssh");
        cmd.args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        // 独立进程组：TUI 收到的 Ctrl-C 不会顺着终端信号打到隧道；
        // 也让隧道能在 TUI 退出后作为后台进程存活。
        cmd.process_group(0);

        Self::push_log(&self.log, format!("$ {}", self.command_line()));

        match cmd.spawn() {
            Ok(mut child) => {
                self.pid = Some(child.id());
                // 后台线程逐行读 stderr 进环形缓冲。
                if let Some(stderr) = child.stderr.take() {
                    let log = Arc::clone(&self.log);
                    thread::spawn(move || {
                        let reader = BufReader::new(stderr);
                        for line in reader.lines().map_while(Result::ok) {
                            Self::push_log(&log, line);
                        }
                    });
                }
                self.child = Some(child);
                self.state = TunnelState::Starting;
                self.connected_since = None;
            }
            Err(e) => {
                let msg = format!("启动 ssh 失败: {e}");
                Self::push_log(&self.log, msg.clone());
                self.state = TunnelState::Error(msg);
            }
        }
    }

    /// 主动停止：杀掉本进程拉起的子进程，或按 PID 杀掉重认领的后台进程。
    pub fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        } else if let Some(pid) = self.pid {
            // 重认领的后台进程：发 SIGTERM。
            kill_pid(pid);
        }
        self.pid = None;
        self.connected_since = None;
        self.next_retry_at = None;
        self.backoff_secs = 1;
        self.blocked = false;
        self.state = TunnelState::Stopped;
        Self::push_log(&self.log, "已停止".into());
    }

    /// 重认领上次遗留在后台、仍然存活的 ssh 进程（不重新拉起）。
    pub fn reclaim(&mut self, pid: u32) {
        self.pid = Some(pid);
        self.child = None; // 非本进程的子进程，只能按 PID 探活/杀。
        self.state = TunnelState::Starting;
        self.connected_since = None;
        self.blocked = false;
        Self::push_log(&self.log, format!("重认领后台进程 pid={pid}"));
    }

    /// 探测子进程是否已退出；已退出则收敛状态并返回退出信息。
    /// 返回 true 表示「进程当前存活」。
    pub fn poll_alive(&mut self) -> bool {
        if let Some(child) = self.child.as_mut() {
            match child.try_wait() {
                Ok(Some(status)) => {
                    // 进程退出：清理句柄，记录退出码。
                    self.child = None;
                    self.pid = None;
                    self.connected_since = None;
                    let tail = self.last_log_line().unwrap_or_default();
                    let msg = format!("ssh 退出({status})：{tail}");
                    Self::push_log(&self.log, msg.clone());
                    // 状态交给 manager 根据 keepalive 决定 Error / Reconnecting。
                    self.state = TunnelState::Error(msg);
                    false
                }
                Ok(None) => true, // 仍在运行
                Err(_) => {
                    self.child = None;
                    self.pid = None;
                    false
                }
            }
        } else if let Some(pid) = self.pid {
            // 重认领的后台进程：按 PID 探活。
            if probe::pid_alive(pid) {
                true
            } else {
                self.pid = None;
                self.connected_since = None;
                self.state = TunnelState::Error("后台进程已消失".into());
                false
            }
        } else {
            false
        }
    }

    /// 刷新端口探测结果并推进状态机（进程存活的前提下调用）。
    pub fn refresh_port(&mut self) {
        let open = probe::port_open(self.config.local_port, Duration::from_millis(300));
        match (&self.state, open) {
            (TunnelState::Starting, true)
            | (TunnelState::Reconnecting, true)
            | (TunnelState::Connected, true) => {
                if self.connected_since.is_none() {
                    self.connected_since = Some(Instant::now());
                    // 连上就重置退避。
                    self.backoff_secs = 1;
                }
                self.state = TunnelState::Connected;
            }
            (TunnelState::Connected, false) => {
                // 曾连上又断了：回到 Starting，等下一轮探测/保活。
                self.connected_since = None;
                self.state = TunnelState::Starting;
            }
            _ => {}
        }
    }

    /// uptime（已连时长）。
    pub fn uptime(&self) -> Option<Duration> {
        self.connected_since.map(|t| t.elapsed())
    }

    fn last_log_line(&self) -> Option<String> {
        self.log.lock().ok().and_then(|b| b.back().cloned())
    }

    /// 取最近 n 行日志快照（详情页用）。
    pub fn log_tail(&self, n: usize) -> Vec<String> {
        self.log
            .lock()
            .map(|b| b.iter().rev().take(n).rev().cloned().collect())
            .unwrap_or_default()
    }

    /// 拍平成可序列化的 DTO，供 daemon 通过 IPC 推给 TUI 渲染。
    pub fn view(&self) -> crate::ipc::TunnelView {
        let last_error = match &self.state {
            TunnelState::Error(msg) => Some(msg.clone()),
            _ => None,
        };
        crate::ipc::TunnelView {
            name: self.config.name.clone(),
            ssh_host: self.config.ssh_host.clone(),
            route: self.config.route_summary(),
            local_port: self.config.local_port,
            remote_host: self.config.remote_host.clone(),
            remote_port: self.config.remote_port,
            state: self.state.label().to_string(),
            pid: self.pid,
            restarts: self.restarts,
            uptime_secs: self.uptime().map(|d| d.as_secs()),
            last_error,
            keepalive: self.config.keepalive,
            autostart: self.config.autostart,
            log_tail: self.log_tail(50),
        }
    }
}

/// 给指定 PID 发 SIGTERM（用于杀重认领的后台进程）。
#[cfg(unix)]
pub fn kill_pid(pid: u32) {
    const SIGTERM: i32 = 15;
    // SAFETY: 标准 kill(2) 调用。
    unsafe {
        c_kill(pid as i32, SIGTERM);
    }
}

#[cfg(unix)]
extern "C" {
    #[link_name = "kill"]
    fn c_kill(pid: i32, sig: i32) -> i32;
}
