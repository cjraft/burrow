//! 隧道集合管理 + 保活调度 + PID 持久化/重认领。
//!
//! 保活不用独立线程：TUI 事件循环每个周期调用 `tick()`（ssh 子进程本身常驻，
//! 由 tick 负责探活、按退避重启、刷新端口）。这样避免跨线程共享 `Vec<Tunnel>`，
//! 单线程控制更简单可靠；后台仅有各子进程的 stderr 读取线程。

use std::collections::HashMap;
use std::fs;
use std::time::{Duration, Instant};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::config::{self, TunnelConfig};
use crate::probe;
use crate::tunnel::{Tunnel, TunnelState};

/// 保活退避上限（秒）。
const BACKOFF_MAX: u64 = 30;

/// runtime.toml 结构：name → pid，供退出后重认领后台隧道。
#[derive(Debug, Default, Serialize, Deserialize)]
struct RuntimeFile {
    #[serde(default)]
    pids: HashMap<String, u32>,
}

pub struct Manager {
    pub tunnels: Vec<Tunnel>,
}

impl Manager {
    /// 从磁盘加载配置，重认领上次遗留的后台隧道，并按 autostart 拉起。
    pub fn load() -> Result<Self> {
        let configs = config::load()?;
        let reclaim = load_runtime().unwrap_or_default();

        let mut tunnels: Vec<Tunnel> = configs.into_iter().map(Tunnel::new).collect();

        for t in tunnels.iter_mut() {
            if let Some(&pid) = reclaim.pids.get(&t.config.name) {
                if probe::pid_alive(pid) {
                    t.reclaim(pid);
                    continue;
                }
            }
            if t.config.autostart {
                t.start();
            }
        }

        // 重认领信息已消费，清掉旧 runtime，避免陈旧 pid 误判。
        let _ = clear_runtime();

        Ok(Manager { tunnels })
    }

    pub fn len(&self) -> usize {
        self.tunnels.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tunnels.is_empty()
    }

    /// 已连接的隧道数。
    pub fn connected_count(&self) -> usize {
        self.tunnels
            .iter()
            .filter(|t| t.state == TunnelState::Connected)
            .count()
    }

    /// 名字是否已存在（新增/改名时查重）。
    pub fn name_exists(&self, name: &str, skip_index: Option<usize>) -> bool {
        self.tunnels.iter().enumerate().any(|(i, t)| {
            Some(i) != skip_index && t.config.name == name
        })
    }

    /// 保活/探活主循环的一步。TUI 每个周期调用。
    pub fn tick(&mut self) {
        for t in self.tunnels.iter_mut() {
            // Stopped 是用户主动停的，不参与保活。
            if t.state == TunnelState::Stopped {
                continue;
            }

            let alive = t.poll_alive();
            if alive {
                t.refresh_port();
                continue;
            }

            // 进程不在了。keepalive 开则按退避重连；否则停在 Error。
            if t.config.keepalive {
                let now = Instant::now();
                match t.next_retry_at {
                    None => {
                        t.next_retry_at = Some(now + Duration::from_secs(t.backoff_secs));
                        t.state = TunnelState::Reconnecting;
                    }
                    Some(at) if now >= at => {
                        t.restarts += 1;
                        t.backoff_secs = (t.backoff_secs * 2).min(BACKOFF_MAX);
                        t.next_retry_at = None;
                        t.start();
                    }
                    Some(_) => {
                        t.state = TunnelState::Reconnecting;
                    }
                }
            }
        }
    }

    // ---- 用户操作（均直接作用于选中项索引）----

    pub fn start(&mut self, idx: usize) {
        if let Some(t) = self.tunnels.get_mut(idx) {
            // 重置退避，立即尝试。
            t.backoff_secs = 1;
            t.next_retry_at = None;
            t.start();
        }
    }

    pub fn stop(&mut self, idx: usize) {
        if let Some(t) = self.tunnels.get_mut(idx) {
            t.stop();
        }
    }

    pub fn restart(&mut self, idx: usize) {
        if let Some(t) = self.tunnels.get_mut(idx) {
            t.stop();
            t.backoff_secs = 1;
            t.next_retry_at = None;
            t.start();
        }
    }

    /// 新增一条隧道并落盘。
    pub fn add(&mut self, cfg: TunnelConfig) -> Result<()> {
        self.tunnels.push(Tunnel::new(cfg));
        self.persist()
    }

    /// 用新配置替换指定隧道（保留其运行时状态字段会被重建，故先停后换）。
    pub fn update(&mut self, idx: usize, cfg: TunnelConfig) -> Result<()> {
        if let Some(t) = self.tunnels.get_mut(idx) {
            let was_running = t.state != TunnelState::Stopped && t.pid.is_some();
            t.stop();
            t.config = cfg;
            if was_running {
                t.backoff_secs = 1;
                t.next_retry_at = None;
                t.start();
            }
        }
        self.persist()
    }

    /// 删除指定隧道（先停子进程）并落盘。
    pub fn remove(&mut self, idx: usize) -> Result<()> {
        if idx < self.tunnels.len() {
            self.tunnels[idx].stop();
            self.tunnels.remove(idx);
        }
        self.persist()
    }

    /// 把当前隧道配置写回磁盘。
    pub fn persist(&self) -> Result<()> {
        let configs: Vec<TunnelConfig> =
            self.tunnels.iter().map(|t| t.config.clone()).collect();
        config::save(&configs)
    }

    /// 退出时「后台保留」：记录仍在跑的隧道 PID，不杀子进程。
    pub fn detach_and_persist_runtime(&mut self) {
        let mut pids = HashMap::new();
        for t in self.tunnels.iter() {
            if let Some(pid) = t.pid {
                if t.state != TunnelState::Stopped {
                    pids.insert(t.config.name.clone(), pid);
                }
            }
        }
        let _ = save_runtime(&RuntimeFile { pids });
    }

    /// 退出时「全部停止」：杀掉所有子进程并清空 runtime。
    pub fn stop_all(&mut self) {
        for t in self.tunnels.iter_mut() {
            t.stop();
        }
        let _ = clear_runtime();
    }
}

// ---- runtime.toml 读写 ----

fn load_runtime() -> Result<RuntimeFile> {
    let path = config::runtime_path()?;
    if !path.exists() {
        return Ok(RuntimeFile::default());
    }
    let text = fs::read_to_string(&path)?;
    Ok(toml::from_str(&text).unwrap_or_default())
}

fn save_runtime(rt: &RuntimeFile) -> Result<()> {
    let path = config::runtime_path()?;
    let text = toml::to_string_pretty(rt)?;
    fs::write(path, text)?;
    Ok(())
}

fn clear_runtime() -> Result<()> {
    let path = config::runtime_path()?;
    if path.exists() {
        fs::remove_file(path)?;
    }
    Ok(())
}
