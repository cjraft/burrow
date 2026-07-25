# tunnel-manager

一个 macOS 上的 **Rust CLI 工具**，运行即进入 **TUI 界面**，用来配置、监控、管理
本机到远端（如 `cz`）的 **SSH 端口转发隧道**。

典型场景（对照 `docs/tunnel-to-cz-mongo.md`）：让本机 `localhost:27017` 直连 `cz` 上
`127.0.0.1:27017` 的 Mongo，替代「手敲 `autossh` + 丢 tmux」的一次性做法。

## 特性

- **自由配置多条隧道**：名字、SSH Host（复用 `~/.ssh/config` 别名）、本地/远端端口。
- **实时查看状态**：每条隧道的连接状况（Connected/Starting/Reconnecting/Stopped/Error）、
  PID、重启次数、已连时长，端口是否真正通（TCP 探测）。
- **一键管理**：启动 / 停止 / 重启 / 新增 / 编辑 / 删除。
- **内置保活**：掉线自动重连（指数退避），无需安装 `autossh`。
- **后台保留**：退出 TUI 时可让隧道继续在后台跑，下次启动自动「重认领」。

底层调用系统 `ssh -N -L ...`，复用 `~/.ssh/config` 里的 Host 别名与 `ForwardAgent`
认证，绕开网关按账号鉴权的坑。

## 构建 & 运行

需要 Rust（本机用 `brew install rust` 装的 1.97）。

```bash
cargo build --release
./target/release/tunnel-manager
```

或开发期直接：

```bash
cargo run
```

## 前置条件

- 系统自带 `ssh`（OpenSSH）。
- `~/.ssh/config` 里已配置好目标 Host（如 `cz`），且 `ssh cz 'echo ok'` 能免密通过
  （靠 key / agent forwarding）。本工具用 `-o BatchMode=yes`，不会弹交互提示。

## 快捷键

主列表：

| 键 | 作用 |
|---|---|
| `↑`/`↓` 或 `j`/`k` | 选择隧道 |
| `s` | 启动选中隧道 |
| `x` | 停止选中隧道 |
| `r` | 重启选中隧道 |
| `a` | 新增隧道（表单） |
| `e` | 编辑选中隧道 |
| `d` | 删除选中隧道（确认） |
| `Enter` | 查看详情 + ssh stderr 日志 |
| `q` / `Ctrl-C` | 退出（默认后台保留所有隧道，不弹确认；下次启动自动重认领） |

表单：`Tab`/`↑↓` 切换字段，空格切换开关（keepalive/autostart），`Enter` 保存，`Esc` 取消。

## 配置文件

- 隧道配置：`~/Library/Application Support/tunnel-manager/tunnels.toml`
- 后台保留的运行时 PID：`~/Library/Application Support/tunnel-manager/runtime.toml`（退出保留时写，下次启动重认领后清空）

`tunnels.toml` 每条隧道形如：

```toml
[[tunnel]]
name = "cz-mongo"          # 唯一名字
ssh_host = "cz"            # ~/.ssh/config 里的 Host 别名
local_port = 27017         # 本机监听端口
remote_host = "127.0.0.1"  # 目标机上的地址（默认 loopback）
remote_port = 27017        # 目标机上的端口
keepalive = true           # 掉线自动重连
autostart = false          # 启动 TUI 时自动拉起
```

## 快速上手：建一条到 cz 的 Mongo 隧道

1. `cargo run` 进入 TUI。
2. 按 `a` 新增：`name=cz-mongo`、`ssh_host=cz`、`local_port=27017`、
   `remote_host=127.0.0.1`、`remote_port=27017`、`keepalive=开`，`Enter` 保存。
3. 选中它按 `s` 启动，状态变 **Connected（绿）**。
4. 另开终端验证：`nc -vz 127.0.0.1 27017` 应 open；脚本即可连 `mongodb://127.0.0.1:27017`。

## 已知限制

- TUI 关闭后「后台保留」的隧道**不再自动重启**（保活只在 TUI 运行期生效）；
  完全无人值守的保活需要独立守护进程（可作为 v2）。
- 若本地端口被占用，`ssh -L` 会失败，详情页 stderr 日志会给出原因，换个 `local_port` 即可。

## 实现说明

- `config.rs`：隧道配置模型 + TOML 读写 + 配置目录解析。
- `probe.rs`：TCP 端口探测 + `kill(pid,0)` 进程存活探测。
- `tunnel.rs`：单条隧道运行时（ssh 命令构造、独立进程组 spawn、stderr 捕获、状态机）。
- `manager.rs`：隧道集合、保活/探活调度（`tick()`）、PID 持久化与重认领。
- `ui/`：ratatui TUI（表格 / 表单 / 详情日志 / 确认弹窗 / 事件循环）。

保活不用独立线程：TUI 事件循环每 ~0.5s 调用一次 `manager.tick()` 做探活、按退避重启、
刷新端口状态；后台仅有各 ssh 子进程的 stderr 读取线程。
