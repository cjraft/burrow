tunnel-manager —— 给同事的说明
=================================

这是一个 macOS 上的终端工具（TUI），用来管理本机到远端机器（如 cz）的 SSH
端口转发隧道：配置、查看状态、启停、掉线自动重连。它只是帮你调度系统 ssh，
不保存任何密码 / 密钥。

适用：Apple Silicon（M 系列）Mac。


一、先决条件（重要！不满足则装了也连不上）
----------------------------------------
本工具靠系统 ssh 建隧道，认证完全走你自己的 ssh 配置。装之前请确认：

  1) ~/.ssh/config 里配好了目标主机，例如：

       Host cz
         HostName platform.shaipower.com
         User <你的账号>.<...>.shai-core.ws
         ForwardAgent yes

  2) 免密登录能通：

       ssh cz 'echo ok'

     能直接打印 ok（不弹密码）才行。连不上先解决 ssh，别急着装本工具。


二、安装
--------
在解压出来的这个目录里运行：

    bash install.sh

脚本会把 tunnel-manager 拷到 PATH 目录（优先 /usr/local/bin，否则
~/.local/bin），并去掉 Gatekeeper 隔离标记。若提示某目录不在 PATH，按提示
把一行 export 加到 ~/.zshrc 再重开终端即可。


三、使用
--------
运行：

    tunnel-manager

- 首次运行会自动在后台拉起一个常驻 daemon（隧道的实际管理者）。
- 按键：
    ↑↓ / j k   选择隧道
    a          新增隧道（填 name / ssh_host / 本地端口 / 远端地址:端口）
    s / x / r  启动 / 停止 / 重启选中隧道
    e / d      编辑 / 删除
    Enter      看详情 + ssh 日志（连不上时在这里看原因）
    q          退出 TUI —— 隧道和“掉线自动重连”继续在后台跑
    Q          彻底关停 —— 停掉后台 daemon 和所有隧道

- 典型：新增 name=cz-mongo, ssh_host=cz, 本地端口=27017,
  远端=127.0.0.1:27017，按 s 启动，状态变绿(Connected)即通。
  之后本机连 127.0.0.1:27017 就等于连到 cz 上的服务。

- 常见问题：状态是 Error 且提示“本地端口已被占用”——说明该端口被别的程序
  占了（比如已有隧道、或本地服务）。换一个本地端口，或先停掉占用者。


四、它把东西放在哪
------------------
    ~/Library/Application Support/tunnel-manager/
        tunnels.toml    你的隧道配置（可手动编辑，重启 daemon 生效）
        daemon.sock     进程间通信用（自动管理）
        daemon.pid

隧道进程本身是普通的 ssh 进程，带一个标记，便于 daemon 重启后自动认领。


五、卸载
--------
    1) 在工具里按 Q 彻底关停（或命令行：pkill -f 'tunnel-manager --daemon'）
    2) 删除二进制：rm -f "$(command -v tunnel-manager)"
    3) 如不再需要配置：rm -rf ~/Library/"Application Support"/tunnel-manager


六、注意
--------
- 关机 / 重启电脑后，daemon 不会自动回来；再开一次 tunnel-manager 即可（它会
  自动把 daemon 拉起并接管还活着的隧道）。
- 本工具未做代码签名，若你是通过浏览器/AirDrop 拿到的压缩包，install.sh 已帮你
  去掉隔离标记；若仍被拦，手动执行：
      xattr -dr com.apple.quarantine "$(command -v tunnel-manager)"
