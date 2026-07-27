//! 隧道集合管理 + 保活调度 + 基于标记的认领。
//!
//! 由 daemon 独占持有。保活不用额外线程：daemon 主循环每 ~0.5s 调 `tick()`
//! 探活、按退避重启、刷新端口；后台仅有各 ssh 子进程的 stderr 读取线程。
//!
//! 认领：daemon（重）启动时，扫描系统里带 `BURROW_MANAGED=<name>` 标记的存活 ssh
//! 进程，与配置三重匹配（name + local_port + ssh_host）则接管，不重启、连接不断；
//! 无匹配且 autostart 才新起。绝不认领无标记的 ssh。

use std::time::{Duration, Instant};

use anyhow::Result;

use crate::config::{self, TunnelConfig};
use crate::ipc::TunnelView;
use crate::probe;
use crate::tunnel::{Tunnel, TunnelState};

/// 保活退避上限（秒）。
const BACKOFF_MAX: u64 = 30;

pub struct Manager {
    pub tunnels: Vec<Tunnel>,
}

impl Manager {
    /// 从磁盘加载配置，认领现存的带标记隧道，未认领且 autostart 的则拉起。
    pub fn load() -> Result<Self> {
        let configs = config::load()?;
        let managed = probe::scan_managed_tunnels();
        let mut tunnels: Vec<Tunnel> = configs.into_iter().map(Tunnel::new).collect();

        for t in tunnels.iter_mut() {
            // 三重匹配认领：name + local_port + ssh_host 全一致，才确信是这条隧道。
            if let Some(mp) = managed.iter().find(|m| {
                m.name == t.config.name
                    && m.local_port == t.config.local_port
                    && m.ssh_host == t.config.ssh_host
            }) {
                t.reclaim(mp.pid);
                continue;
            }
            if t.config.autostart {
                t.start();
            }
        }

        Ok(Manager { tunnels })
    }

    /// 全部隧道的可序列化快照（daemon 推给 TUI 渲染）。
    pub fn snapshot(&self) -> Vec<TunnelView> {
        self.tunnels.iter().map(|t| t.view()).collect()
    }

    /// 按名字定位隧道下标。
    fn index_of(&self, name: &str) -> Option<usize> {
        self.tunnels.iter().position(|t| t.config.name == name)
    }

    /// 保活/探活主循环的一步。daemon 每个周期调用。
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
                // 端口冲突（blocked）时重连必然继续失败，不再自动重连，停在 Error
                // 等用户处理（换端口 / 停掉占用者，再手动启动）。
                if t.blocked {
                    continue;
                }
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

    // ---- 按名字的命令（daemon 收到 IPC 请求后调用）----

    pub fn start(&mut self, name: &str) -> Result<()> {
        if let Some(i) = self.index_of(name) {
            let t = &mut self.tunnels[i];
            t.backoff_secs = 1;
            t.next_retry_at = None;
            t.start();
            Ok(())
        } else {
            Err(anyhow::anyhow!("找不到隧道: {name}"))
        }
    }

    pub fn stop(&mut self, name: &str) -> Result<()> {
        if let Some(i) = self.index_of(name) {
            self.tunnels[i].stop();
            Ok(())
        } else {
            Err(anyhow::anyhow!("找不到隧道: {name}"))
        }
    }

    pub fn restart(&mut self, name: &str) -> Result<()> {
        if let Some(i) = self.index_of(name) {
            let t = &mut self.tunnels[i];
            t.stop();
            t.backoff_secs = 1;
            t.next_retry_at = None;
            t.start();
            Ok(())
        } else {
            Err(anyhow::anyhow!("找不到隧道: {name}"))
        }
    }

    /// 新增一条隧道并落盘（名字重复则报错）。
    pub fn add(&mut self, cfg: TunnelConfig) -> Result<()> {
        cfg.validate().map_err(|e| anyhow::anyhow!(e))?;
        if self.index_of(&cfg.name).is_some() {
            return Err(anyhow::anyhow!("名字已存在: {}", cfg.name));
        }
        self.tunnels.push(Tunnel::new(cfg));
        self.persist()
    }

    /// 用新配置替换 `name` 对应的隧道（先停后换，原本在跑则用新配置重起）并落盘。
    pub fn update(&mut self, name: &str, cfg: TunnelConfig) -> Result<()> {
        cfg.validate().map_err(|e| anyhow::anyhow!(e))?;
        // 若改了名字，新名字不能撞别的隧道。
        if cfg.name != name && self.index_of(&cfg.name).is_some() {
            return Err(anyhow::anyhow!("名字已存在: {}", cfg.name));
        }
        let Some(i) = self.index_of(name) else {
            return Err(anyhow::anyhow!("找不到隧道: {name}"));
        };
        let t = &mut self.tunnels[i];
        let was_running = t.state != TunnelState::Stopped && t.pid.is_some();
        t.stop();
        t.config = cfg;
        if was_running {
            t.backoff_secs = 1;
            t.next_retry_at = None;
            t.start();
        }
        self.persist()
    }

    /// 删除 `name` 对应的隧道（先停子进程）并落盘。
    pub fn remove(&mut self, name: &str) -> Result<()> {
        if let Some(i) = self.index_of(name) {
            self.tunnels[i].stop();
            self.tunnels.remove(i);
        }
        self.persist()
    }

    /// 停掉所有隧道（daemon 彻底关停时用）。
    pub fn stop_all(&mut self) {
        for t in self.tunnels.iter_mut() {
            t.stop();
        }
    }

    /// 把当前隧道配置写回磁盘。
    pub fn persist(&self) -> Result<()> {
        let configs: Vec<TunnelConfig> =
            self.tunnels.iter().map(|t| t.config.clone()).collect();
        config::save(&configs)
    }
}
