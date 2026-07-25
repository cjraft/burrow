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
- **常驻 daemon + 内置保活**：隧道由后台 daemon 管理，掉线自动重连（指数退避），
  **TUI 关不关都不影响**，无需安装 `autossh`。
- **崩溃可自愈的认领**：daemon 起的 ssh 都带专属标记 `SetEnv=TM_MANAGED=<名字>`；
  daemon 重启后按「标记 + 端口 + host」三重匹配**认领自己之前起的隧道**（连接不断），
  绝不误领别的 ssh（VS Code Remote-SSH / 手敲的 ssh 等）。
- **端口占用不再空转**：本地端口被占用时进入明确 Error 提示，而不是无限重连。

底层调用系统 `ssh -N -L ...`，复用 `~/.ssh/config` 里的 Host 别名与 `ForwardAgent`
认证，绕开网关按账号鉴权的坑。

## 架构

```
  TUI (tunnel-manager)  ──Unix socket──►  daemon (tunnel-manager --daemon)
  瘦客户端：渲染 + 发命令                 常驻：spawn/kill ssh、保活重连、认领
```

- 运行 `tunnel-manager` 进 TUI，它会**自动确保后台 daemon 在跑**（无感拉起）。
- daemon 是隧道的唯一管理者，常驻后台；保活永在线。
- `--daemon` 仅供内部拉起，不是给用户直接用的。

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
| `q` / `Ctrl-C` | 退出 TUI（daemon 与隧道继续后台跑、保活仍在线） |
| `Q`（Shift+q） | 彻底关停：停掉 daemon + 所有隧道再退出（带确认） |

表单：`Tab`/`↑↓` 切换字段，空格切换开关（keepalive/autostart），`Enter` 保存，`Esc` 取消。

## 配置文件

- 隧道配置：`~/Library/Application Support/tunnel-manager/tunnels.toml`
- daemon socket / pid：`~/Library/Application Support/tunnel-manager/daemon.sock` `daemon.pid`（daemon 退出时清理）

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

- **不做开机自启**：daemon 在你第一次开 TUI 时被拉起并常驻；重启电脑后需再开一次
  TUI（或手动跑 `tunnel-manager --daemon`）把 daemon 拉回来。后续可加 launchd 集成。
- 若本地端口被占用，隧道进入 Error 并给出提示（不再无限重连），换个 `local_port`
  或停掉占用者后再启动即可。
- `name` 只能包含字母、数字、`-`、`_`（因为要作为 ssh 进程标记，需可无歧义解析）。

## 实现说明

- `config.rs`：隧道配置模型 + TOML 读写 + 配置目录解析。
- `probe.rs`：TCP 端口探测 + `kill(pid,0)` 进程存活探测 + `scan_managed_tunnels()`（扫描带标记的 ssh）。
- `tunnel.rs`：单条隧道运行时（ssh 命令构造含 `SetEnv=TM_MANAGED` 标记、独立进程组 spawn、stderr 捕获、状态机、`TunnelView` 快照）。
- `manager.rs`：隧道集合、保活/探活调度（`tick()`）、基于标记的认领。
- `ipc.rs`：TUI ↔ daemon 的 IPC 协议（Unix socket + JSON 行）。
- `daemon.rs`：常驻 daemon（单例 socket server + 保活 tick + 请求分发）。
- `client.rs`：TUI 侧客户端（`ensure_daemon` 自动拉起 + 请求收发）。
- `ui/`：ratatui TUI（表格 / 表单 / 详情日志 / 确认弹窗 / 事件循环）。

保活不用额外线程：daemon 主循环每 ~0.5s 调用一次 `manager.tick()` 做探活、按退避重启、
刷新端口状态；后台仅有各 ssh 子进程的 stderr 读取线程。
