# Burrow 开源项目推广指南

Burrow 是一个面向 macOS 的 SSH 隧道管理工具，使用 Rust 和 Ratatui 开发，提供 TUI、后台 daemon、健康检查、自动重连和隧道进程认领能力。

本文整理项目发布后的推广渠道、内容策略和执行节奏。

## 一、推广前的准备

正式推广前，应先确保第一次访问仓库的用户能够快速理解、安装和体验项目。

### 仓库基础设施

- [ ] README 包含清晰的产品定位
- [ ] 提供真实产品截图或 GIF
- [ ] 提供一行安装命令
- [ ] 发布可下载的 GitHub Release
- [ ] 标明支持的操作系统和 CPU 架构
- [ ] 包含开源许可证
- [ ] 提供卸载方式
- [ ] 提供 Issue 和 Pull Request 指引
- [ ] 配置 GitHub Social Preview
- [ ] 配置合适的 GitHub Topics

推荐 Topics：

```text
ssh
ssh-tunnel
port-forwarding
tui
rust
macos
terminal
developer-tools
ratatui
```

### 安装体验

确保用户能够直接执行：

```bash
curl -fsSL https://raw.githubusercontent.com/cjraft/burrow/main/dist/install.sh | bash
```

安装完成后，应明确打印实际启动命令：

```bash
bw
```

发布前最好邀请 3～5 位没有参与开发的用户进行安装测试，重点检查：

- 全新环境能否安装
- Apple Silicon 是否正常
- PATH 提示是否清楚
- 老 daemon 是否能被安全升级
- SSH 配置错误是否有可理解的提示
- 本地端口冲突是否能正确显示
- 卸载流程是否完整

## 二、核心宣传定位

不要只把 Burrow 描述为：

> SSH tunnel manager

更有辨识度的表达是：

> A macOS TUI that keeps your SSH tunnels alive—even after the interface exits.

或者：

> Stop babysitting `ssh -L`, `autossh`, and tmux sessions.

中文版本：

> 不再手动维护 `ssh -L + autossh + tmux`：一个带后台守护、健康检查和掉线重连的 SSH 隧道控制台。

### 重点卖点

所有推广内容应优先突出以下差异：

1. 退出 TUI 后隧道仍然运行
2. SSH 连接中断后自动重连
3. daemon 重启后可以认领已有隧道
4. 不会误认领其他 SSH 进程
5. 本地端口冲突会给出明确错误
6. 复用用户已有的 `~/.ssh/config`
7. 不保存密码或 SSH 私钥

## 三、推荐推广渠道

## 1. Hacker News

Burrow 属于可以直接运行的开发者工具，适合通过 Show HN 发布。

推荐标题：

```text
Show HN: Burrow – A TUI for persistent SSH tunnels on macOS
```

正文或首条评论建议包括：

1. 开发这个工具的原因
2. 过去使用 `ssh`、`autossh` 和 tmux 的痛点
3. TUI 与后台 daemon 为什么分离
4. 自动重连和健康检查的实现思路
5. daemon 如何安全认领已有 SSH 进程
6. 当前只支持 macOS 等已知限制
7. 希望社区重点反馈的问题

避免使用夸张宣传语，也不要只发布一个 GitHub 链接。

### 可直接使用的 Show HN 文案

提交页面填写：

**Title**

```text
Show HN: Burrow – A TUI that keeps SSH tunnels alive on macOS
```

**URL**

```text
https://github.com/cjraft/burrow
```

**Text**

填写 URL 后正文通常不会作为提交内容展示，因此可以留空。提交成功后，立即发布下面的首条评论：

```text
Hi HN,

I built Burrow because I was tired of managing multiple SSH port forwards with a mix of `ssh -L`, autossh, and tmux sessions.

Burrow is an open-source TUI for configuring and monitoring persistent SSH tunnels on macOS. It has a detached background daemon, so closing the interface does not stop the tunnels.

Some of the implementation details:

- Uses the existing ~/.ssh/config and system OpenSSH
- Checks both the SSH process and local TCP port
- Reconnects failed tunnels with exponential backoff
- Reports local port conflicts instead of retrying forever
- Reclaims its existing SSH processes after the daemon restarts
- Marks managed processes so it does not accidentally claim unrelated SSH sessions
- Stores no passwords or private keys

It is written in Rust with Ratatui and communicates with the daemon over a Unix domain socket.

Installation:

curl -fsSL https://raw.githubusercontent.com/cjraft/burrow/main/dist/install.sh | bash

The project currently targets macOS, and the release workflow currently builds for Apple Silicon. I would especially appreciate feedback on the daemon lifecycle, failure handling, installation experience, and whether Linux support would be useful.

GitHub: https://github.com/cjraft/burrow
```

不要在正文或评论中请求 Star。HN 更看重真实的问题背景、技术取舍、项目限制以及明确的反馈方向。

### 账号暂时无法提交时

如果出现：

```text
Sorry, your account isn't able to submit this site.
```

不要连续重试或注册新账号绕过限制。可以先正常参与社区讨论、发布有价值的评论，等待账号积累一定的正常活动记录后再提交。

如果账号已经使用较长时间且有正常活动记录，可以发邮件至 `hn@ycombinator.com`：

```text
Subject: Unable to submit a Show HN post

Hi,

I’m trying to submit my open-source project as a Show HN post:

https://github.com/cjraft/burrow

The submission page returns:
“Sorry, your account isn't able to submit this site.”

Could you please let me know whether this is an account restriction or if
there is an issue with the submitted URL?

My HN username is: <username>

Thanks.
```

## 2. Reddit

可根据社区定位分别发布：

| 社区 | 内容重点 |
| --- | --- |
| `r/rust` | Rust、Ratatui、IPC、状态机和进程管理 |
| `r/commandline` | TUI 操作、安装体验和演示 GIF |
| `r/opensource` | 项目用途、贡献方向和路线图 |
| `r/devops` | SSH 隧道保活、端口转发和故障恢复 |
| `r/macapps` | macOS 使用体验和一键安装 |
| `r/selfhosted` | 访问远程数据库和内部服务的场景 |

推荐标题：

```text
I built a Rust TUI to manage persistent SSH tunnels on macOS
```

发布注意事项：

- 先阅读每个 subreddit 的推广规则
- 明确说明自己是项目作者
- 不要在多个社区复制完全相同的正文
- 针对社区调整技术深度和使用场景
- 积极回复问题，而不是发布后离开

## 3. V2EX

适合发布到：

- 创意
- 程序员
- macOS
- Rust
- 分享创造

推荐标题：

```text
[开源] 用 Rust 写了一个 SSH 隧道管理 TUI，支持后台保活和掉线重连
```

正文建议包含：

- 遇到的实际问题
- 为什么没有继续使用 autossh
- 产品截图或 GIF
- 一行安装命令
- daemon 与 TUI 的架构图
- 当前限制
- 希望用户帮助测试的内容

## 4. 掘金、知乎和公众号

不要只写一篇“项目发布公告”，更适合通过有独立价值的技术文章推广。

推荐选题：

```text
我用 Rust 写了一个 SSH 隧道守护程序：从 TUI 到 daemon 的设计
```

可以展开：

- `ssh -N -L` 的常见使用痛点
- TUI 与 daemon 分离的原因
- Unix Domain Socket IPC
- 如何判断 SSH 进程存活
- 如何判断本地转发端口真正可用
- 指数退避自动重连
- daemon 崩溃后如何认领已有隧道
- 如何避免误认领 VS Code Remote SSH
- macOS 一行安装脚本的实现

文章结尾再自然附上 GitHub 仓库链接。

## 5. Product Hunt

Product Hunt 可以作为补充渠道，但对 CLI 工具而言，流量精准度通常不如 Hacker News、Reddit 和专业技术社区。

发布前准备：

- 产品 Logo
- 一句话介绍
- 3～5 张产品截图
- 一个简短演示 GIF 或视频
- Maker Comment
- 明确的使用场景和目标用户

推荐一句话介绍：

```text
Keep SSH tunnels alive with a fast macOS TUI and background daemon.
```

## 6. X、LinkedIn、即刻和开发者群

这些渠道更适合发布短内容和演示视频。

英文模板：

```text
I got tired of babysitting SSH tunnels with autossh + tmux,
so I built Burrow: an open-source Rust TUI with a background
daemon, health checks, and automatic reconnection.

Install:
curl -fsSL https://raw.githubusercontent.com/cjraft/burrow/main/dist/install.sh | bash

[Demo GIF]
```

中文模板：

```text
经常需要维护多条 SSH 端口转发，又不想一直盯着 autossh 和 tmux，
所以用 Rust 写了 Burrow。

它提供 TUI、后台 daemon、健康检查和掉线自动重连；
退出界面后隧道仍会继续运行。

一行安装：
curl -fsSL https://raw.githubusercontent.com/cjraft/burrow/main/dist/install.sh | bash

[演示 GIF]
```

短内容应优先展示动态效果，避免只有文字和仓库链接。

## 四、长期推广方式

## 1. 提交 Awesome List

项目稳定后，可以向以下类型的项目提交：

- Awesome Rust
- Awesome TUI
- Awesome CLI Apps
- Awesome macOS
- Awesome SSH
- Ratatui Showcase 或生态项目列表

提交前确保：

- 已发布正式版本
- 安装方式稳定
- README 至少包含英文介绍
- License 明确
- 项目不是只有初始提交
- 最近仍在维护

## 2. 提供 Homebrew 安装

macOS 用户通常更信任和熟悉 Homebrew。

早期可以建立自己的 Tap：

```bash
brew install cjraft/tap/burrow
```

项目成熟后，再根据 Homebrew 的收录要求考虑提交到 `homebrew-core`。

## 3. 参与 Ratatui 社区

Burrow 使用 Ratatui，可以：

- 提交到 Ratatui Showcase
- 在 Ratatui Discord 或社区频道展示
- 撰写 Ratatui 实战文章
- 分享复杂 TUI 状态管理经验
- 为 Ratatui 或相关组件提交贡献

相比泛开发者社区，这类渠道更容易获得高质量技术反馈。

## 4. 围绕用户问题持续曝光

可以关注这些关键词：

```text
manage multiple SSH tunnels
autossh alternative macOS
persistent SSH tunnel CLI
SSH port forwarding keeps disconnecting
SSH tunnel TUI
```

当 GitHub Discussions、Reddit、Stack Overflow 或其他社区出现相关问题时：

1. 先完整回答问题
2. 给出原生命令或通用解决方案
3. 只有 Burrow 确实适用时，再补充项目链接

不要批量回复或只粘贴项目地址。

## 五、建议发布节奏

### 第一阶段：GitHub 发布

- 发布首个稳定版本，例如 `v0.1.0`
- 检查 GitHub Release 安装包
- 验证一行安装命令
- 完成 Social Preview 和 Topics
- 找 3～5 位真实用户测试

### 第二阶段：中文社区预热

- V2EX
- 即刻
- 开发者微信群
- 朋友圈
- 公司内部技术社区

这一阶段重点发现安装、网络、SSH 配置和兼容性问题。

### 第三阶段：修复首轮反馈

- 快速处理高频安装问题
- 发布 `v0.1.1`
- 补充 FAQ
- 改进错误提示
- 更新演示 GIF

### 第四阶段：国际社区发布

- Hacker News Show HN
- Reddit
- Ratatui 社区
- Product Hunt

不建议在第一个版本刚发布时同时向所有平台投稿。先通过小范围用户修复问题，再争取更重要的国际社区曝光。

### 第五阶段：持续运营

- 每个重要版本发布 Release Notes
- 定期整理用户案例
- 持续撰写技术文章
- 提交 Awesome List
- 提供 Homebrew Tap
- 回复相关技术问题

## 六、推广素材清单

建议长期维护以下素材：

```text
assets/
├── icon.svg
├── social-preview.png
├── screenshot.png
├── demo.gif
└── architecture.png
```

其中：

- `social-preview.png`：用于 GitHub 和社交平台分享
- `screenshot.png`：展示主界面
- `demo.gif`：展示新增、启动和重连流程
- `architecture.png`：说明 TUI、daemon、SSH 进程之间的关系

## 七、效果评估

不要只统计 Star。更有价值的指标包括：

- GitHub Release 下载次数
- 安装脚本执行后的成功率
- Issue 中的真实用户数量
- 外部贡献者数量
- 重复活跃用户
- Homebrew 安装量
- 文档访问到 Release 下载的转化
- 用户是否在实际工作中长期运行隧道

每次推广后记录：

| 日期 | 渠道 | 内容 | 访问量 | Star | 下载量 | Issue | 备注 |
| --- | --- | --- | ---: | ---: | ---: | ---: | --- |
| YYYY-MM-DD | Show HN | 首次发布 | - | - | - | - | - |

## 八、发布时的基本原则

1. 展示真实问题，而不是单纯请求 Star。
2. 演示产品效果，而不是堆砌功能列表。
3. 对已知限制保持坦诚。
4. 针对不同社区重新组织内容。
5. 发布后及时回复问题和修复缺陷。
6. 不批量灌水，不操纵投票。
7. 用持续维护建立口碑，而不是依赖一次爆发。
