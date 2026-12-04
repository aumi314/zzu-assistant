# zzu-assistant · 郑大助手

在 macOS、Windows 和 Linux 上检查郑大校园网认证状态。登录过期时，可以手动重连，也可以让助手在后台自动重登。这是个人开源项目，与郑州大学官方无隶属关系。

## 桌面使用

在 [GitHub 发布页](https://github.com/aumi314/zzu-assistant/releases/latest) 下载对应操作系统的安装包。

1. 连接郑州大学校园网，打开 **郑大助手**。
2. 输入校园网账号和密码，点击 **保存凭据**。出现 **需要登录** 时，点击 **立即重连**。
3. 打开 **自动重连** 后，助手每约五分钟检查一次。**开机自启** 会在登录系统后启动助手。关闭主窗口会保留托盘，退出可通过托盘菜单完成。

发布工作流为 Windows x64、macOS Apple silicon 和 Intel、Linux x64 生成安装包。macOS 和 Windows 的签名需要发布者提供签名证书。Linux 桌面需要可用的 Secret Service，例如已解锁的 GNOME Keyring。托盘由桌面环境提供。

助手只在识别到郑大校园网认证跳转后，通过校方 HTTPS 门户提交账号密码。凭据保存在本机系统凭据库。自动登录被门户拒绝时，后台重试暂停一小时，更新凭据或手动重连可以立即验证。

## 命令行

```sh
zzu-campus status
zzu-campus login
zzu-campus --interface wlp2s0 status
```

`login` 在确认需要郑大认证后提示输入账号和密码。`--interface` 用于 Linux 和 macOS 的多网卡场景，选择实际连接校园网的网络接口。`status` 在线返回 `0`，收到非在线状态返回 `2`，探测或参数失败返回 `1`。

无桌面的 Linux 可以使用 systemd 用户服务运行 `watch`。把 `zzu-campus` 放到 `~/.local/bin`，再生成仅供本机用户服务使用的凭据。

```sh
install -d -m 700 ~/.config/zzu-campus
zzu-campus encrypt-credential ~/.config/zzu-campus/login.cred
```

将下列单元保存为 `~/.config/systemd/user/zzu-campus.service`。如果主机只有一个出口，可以省略 `--interface wlp2s0`。

```ini
[Unit]
Description=ZZU campus network authentication

[Service]
ExecStart=%h/.local/bin/zzu-campus --interface wlp2s0 watch
LoadCredentialEncrypted=campus-login:%h/.config/zzu-campus/login.cred
Restart=on-failure
RestartSec=60

[Install]
WantedBy=default.target
```

```sh
systemctl --user daemon-reload
systemctl --user enable --now zzu-campus.service
```

如需在登录前运行，先为运行该服务的用户开启 systemd linger。`encrypt-credential` 依赖支持 `--user` 的 `systemd-creds`。程序每轮先探测，识别到实际认证跳转才发起登录。

## 开发和构建

使用 Rust 1.94 或更新版本。桌面端需要相应平台的 Tauri 2 构建工具和系统依赖，Linux 另需 `libdbus-1-dev`。界面是静态 HTML、CSS 和 JavaScript，无需前端打包。

```sh
cargo test --locked -p zzu-campus -p zzu-campus-cli
cargo run --locked -p zzu-campus-cli -- status
cargo run --locked -p zzu-campus-desktop
cargo tauri build
```

测试用本地模拟门户覆盖跳转识别、认证请求和连通性复验。安装包构建通过后，仍需在真实 `ZZU-WLAN` 上分平台验证掉线重登。
