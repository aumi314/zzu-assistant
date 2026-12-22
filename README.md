# zzu-assistant · 郑大助手

在 macOS、Windows 和 Linux 上检查、恢复郑大校园网认证，查看账号下的在线终端，并管理郑大统一身份认证（CAS）下的校园卡与电控账务、教务（课表 / 成绩 / 成绩单 / 考试 / 空教室 / 培养方案）、校园邮箱、图书馆借阅与座位预约、各业务系统的免登录跳转；同时以**命令行 + JSON** 的形式向 AI Agent（Claude Code、Codex、Cursor 等）开放这些能力，让模型可以直接查询网络状态、恢复认证、注销会话、枚举运营商选项、查余额与账单。这是个人开源项目，与郑州大学官方无隶属关系。

> 设计取向：**电脑端面向 AI 接入与自动化**（CLI / 结构化 JSON / 语义化退出码），**图形与交互面向人**（桌面端的托盘与自动重连、后续手机端）。核心协议只写一次，两端共用。

## 桌面使用

在 [GitHub 发布页](https://github.com/aumi314/zzu-assistant/releases/latest) 下载对应操作系统的安装包。

1. 连接郑州大学校园网，打开 **郑大助手**。
2. 输入校园网账号和密码，点击 **保存凭据**。出现 **需要登录** 时，点击 **立即重连**。
3. 打开 **自动重连** 后，助手每约五分钟检查一次。**开机自启** 会在登录系统后启动助手。关闭主窗口会保留托盘，退出可通过托盘菜单完成。
4. **校园卡** 标签页用统一身份认证登录后，可以查卡余额、宿舍电量、楼栋房间树、消费账单、在线校园码，并给电费充值或走网页收银台充值。
5. **教务** 标签页同样复用统一身份认证会话，可以看学期、按周看课表、查成绩与待考安排；**空教室** 标签页按日期 / 校区 / 楼栋 / 房型 / 楼层 / 座位数筛选空闲教室，可只保留整天空闲并一次抓取全部页；**培养方案** 标签页按培养类别展开学分要求与课程完成情况。
6. **在线设备** 标签页列出该账号在各认证设备（AC）上的在线终端，标出本机；**借阅** 标签页复用统一身份认证会话，看借阅历史与借阅统计。
7. **邮箱** 标签页查收件箱未读与邮件摘要，点开可读正文、查看附件并下载到本地，也可打开网页版邮箱；**服务** 标签页把图书馆、图书馆预约、请假、体育场馆预约、数字后勤、网上办事大厅、书记校长信箱、校园卡等系统一键免登录跳转（跳转地址含会话票据，请勿分享）。

### 资金类操作的边界

电费充值与网页充值会真实扣款，因此做了三层限制：

- **二次确认**：桌面端先向服务端核对房间与账户（`ecard_prepare_energy_recharge`），把扣款摘要显示出来，用户在 120 秒内确认才真正提交；超时票据作废。
- **结果不确定即报不确定**：扣款请求发出后若网络中断或响应无法解密，界面提示「支付结果未知」，要求先刷新余额或查看账单再决定是否重试，不做自动重试，避免重复扣款。
- **支付密码不落盘**：支付密码只在内存中随票据存活，确认后立即丢弃；桌面端不保存支付密码。

发布工作流为 Windows x64、macOS Apple silicon 和 Intel、Linux x64 生成安装包。macOS 和 Windows 的签名需要发布者提供签名证书。Linux 桌面需要可用的 Secret Service，例如已解锁的 GNOME Keyring。托盘由桌面环境提供。

助手先探测强制门户、识别到郑大认证跳转后，才经校方 HTTPS 门户提交账号密码；登录成功以真实连通性复验为准。凭据保存在本机系统凭据库。自动登录被门户拒绝时，后台重试暂停一小时，更新凭据或手动重连可以立即验证。

## 命令行（面向人，也面向 AI Agent）

```sh
zzu-campus status            # 检查状态；在线 0，需认证 2，失败 1
zzu-campus login             # 需要认证时交互输入账号登录
zzu-campus logout            # 注销当前终端在线会话（无需账号密码）
zzu-campus discover          # 探测当前网络的郑大认证门户地址
zzu-campus isps              # 查询门户提供的运营商选项
zzu-campus devices --account 2021000101   # 列出该账号的在线终端（IP / MAC / 上线时间 / 流量）
zzu-campus devices --ip 10.166.210.200    # 只按本机 IP 查，标出「本机」
zzu-campus --interface wlp2s0 status   # Linux / macOS 多网卡指定出口

# 统一身份认证（CAS）：校园卡 / 电控的前置登录
zzu-campus ac login --account 2021000101     # 触发短信 MFA 时交互输入验证码
zzu-campus ac info  --account 2021000101     # 查询个人信息
zzu-campus ac portrait --account 2021000101 --out avatar.png   # 导出统一认证头像

# 校园卡与电控（同样走 CAS 会话）
zzu-campus card balance --account 2021000101            # 卡余额
zzu-campus card rooms   --account 2021000101            # 楼栋 → 楼层 → 房间
zzu-campus card energy  --account 2021000101 --room 12-301   # 宿舍电量
zzu-campus card bill    --account 2021000101 --from 2026-11-01 --to 2026-11-30
zzu-campus card code    --account 2021000101            # 在线校园码（含支付凭据）
zzu-campus card recharge --account 2021000101 --room 12-301 --amount 10 --yes

# 教务（EAS）：课表 / 成绩 / 考试，复用同一 CAS 会话
zzu-campus eas semesters --account 2021000101            # 可见学期
zzu-campus eas timetable --account 2021000101 --week 12  # 课表，可按学期与教学周过滤
zzu-campus eas grades    --account 2021000101 --semester 2025-2026
zzu-campus eas exams     --account 2021000101            # 待考安排
zzu-campus eas classroom-options --account 2021000101     # 空教室可选条件（校区/楼栋/房型/楼层/节次）
zzu-campus eas classrooms --account 2021000101 --date 2026-12-12 --min-seats 60 --free  # 当天整天空闲（自动抓全部页）
zzu-campus eas classrooms --account 2021000101 --all       # 抓取全部页（4 路并发，最多 40 页）
zzu-campus eas classrooms --account 2021000101 --building-name 南1 --free  # 按楼栋名称（子串）直接查
zzu-campus eas plan      --account 2021000101             # 培养方案完成情况
zzu-campus eas transcript --account 2021000101            # 完整成绩单（绩点 / 排名）
zzu-campus eas transcript --account 2021000101 --format html --output 成绩单.html   # 导出 HTML 打印件
zzu-campus mail send --account 2021000101 --to a@b.com --subject 标题 --body 正文 --dry-run
zzu-campus mail send --account 2021000101 --to a@b.com --subject 标题 --body 正文 --yes
zzu-campus eas ics --account 2021000101 -o 课表.ics --reminder 15   # 课表导出为日历（带课前提醒）
zzu-campus eas apps                                        # 教务页面清单（学业预警等）
zzu-campus eas elect probe   --account 2021000101            # 选课链路自检（SSO/JWT/学生 id/服务器时间）
zzu-campus eas elect rounds  --account 2021000101            # 当前开放的选课轮次
zzu-campus eas elect courses --account 2021000101 --round 1 --keyword 高等数学 --free  # 有名额的课
zzu-campus eas elect mine    --account 2021000101 --round 1   # 本轮已选
zzu-campus eas elect take    --account 2021000101 --round 1 --course 12345 --yes      # 选课
zzu-campus eas elect grab    --account 2021000101 --round 1 --keyword 毛概 --interval 600 --minutes 120  # 抢课
zzu-campus seat premises --account 2021000101 --day 2026-12-15   # 各馆剩余座位
zzu-campus seat seats    --account 2021000101 --area 3 --day 2026-12-15 --free  # 某房间空闲座位
zzu-campus seat book     --account 2021000101 --seat 5071 --segment 1924261 --day 2026-12-15 --yes  # 真下单

# 邮箱（复用 CAS 会话换取邮箱 sid）
zzu-campus mail unread --account 2021000101               # 未读数
zzu-campus mail list   --account 2021000101 --page 1      # 收件箱摘要
zzu-campus mail url    --account 2021000101               # 网页版免登录入口

# 业务系统单点登录
zzu-campus sso list                                        # 可跳转的系统
zzu-campus sso url library --account 2021000101            # 生成图书馆免登录地址

# 图书馆借阅（CAS 令牌换 uaslib 票据）
zzu-campus library borrow --account 2021000101             # 借阅历史（含未还）
zzu-campus library borrow --account 2021000101 --page 2 --size 50
zzu-campus library stats  --account 2021000101             # 借阅统计

# 体育场馆预约（只能约当天，默认只校验不下单）
zzu-campus sports venues --account 2021000101 --keyword 羽毛球   # 可约场馆
zzu-campus sports free   --account 2021000101 --venue <场馆ID>    # 当天空闲整点
zzu-campus sports book   --account 2021000101 --venue <场馆ID> --start 20:00 --end 21:00          # 只校验
zzu-campus sports book   --account 2021000101 --venue <场馆ID> --start 20:00 --end 21:00 --yes    # 真下单
zzu-campus sports mine   --account 2021000101                     # 我的预约
zzu-campus sports cancel --account 2021000101 --id <预约ID>       # 取消
```

统一身份认证密码默认在终端交互输入；受信任的本机自动化可用环境变量 `ZZU_CAS_PASSWORD` 传入（不落盘、不写日志）。

**会话存档**：登录成功后令牌写入 `~/.local/state/zzu-campus/session.json`（Windows 上 `HOME` 未设置时落在 `%USERPROFILE%\.local\state\zzu-campus\session.json`；权限 `0600`，可用 `ZZU_CAS_SESSION` 改路径），之后的命令直接复用，不再重复登录；令牌快过期时自动用密码重登。首次登录若触发短信 MFA，验证通过后会把本设备标记为受信任（`trustUsedAgent`），同一设备再登录不再要验证码。短信验证码可用 `ZZU_CAS_SMS_CODE` 非交互传入；`zzu-campus ac logout` 清除存档。

校方邮件服务器只下发叶子证书，仓库内置 DigiCert 中间证书补齐信任链，无需额外配置。

### 给 AI Agent 用：`--json`

任何命令加 `--json` 都会输出单行结构化 JSON，便于模型解析与编排：

```sh
$ zzu-campus status --json
{"detail":"网络已连通。","ok":true,"status":"online"}     # 退出码 0

$ zzu-campus discover --json
{"error":"未发现校园网认证重定向，当前可能已联网。","ok":false}  # 退出码 1

$ zzu-campus isps --json
[{"name":"校园网","suffix":""},{"name":"中国移动","suffix":"@cmcc"}]
```

约定：

- **`ok` 恒存在**：成功为 `true`，失败为 `false` 且带 `error`/`detail`。
- **退出码语义化**：在线 / 操作成功 `0`，需要认证（非在线）`2`，探测或参数失败 `1`。AI 可据此分支，无需解析文本。
- **账号支持运营商后缀**：`2021000101@cmcc`，登录时原样透传。
- **密码不落 JSON**：`--json` 输出永不包含密码或凭据；`login` 仍需交互终端输入。
- **扣款必须显式确认**：`card recharge` 非交互环境要带 `--yes`，交互终端要手输 `yes`；支付密码只在终端输入，不落盘。

### 当前范围

已实现：校园网认证全链路（探测 / 登录 / 下线 / 运营商 / 在线终端查询）、统一身份认证（含短信 MFA）、校园卡与电控（余额、账单、校园码、电费充值、网页收银台）、教务（学期 / 课表 / 课表日历导出 / 成绩 / 成绩单（含 HTML/CSV 导出） / 考试 / 空教室 / 培养方案 / 教务页面跳转）、邮箱（未读 / 收件箱 / 网页入口 / 发信 / 读正文 / 附件下载）、业务系统单点登录（图书馆、图书馆预约、请假、体育场馆预约、数字后勤、网上办事大厅、书记校长信箱、校园卡、邮箱）、体育场馆预约（查空闲 / 预约 / 我的 / 取消，默认只校验时段，加 `--yes` 才真实占位；平台只允许约当天整点）。

课表可以导出成 `.ics`：同一门课同一时段的多周排课合并成一条带 `RRULE` 的日历事件，停课周写进 `EXDATE`，时区固定 `Asia/Shanghai`，可直接导入系统日历或 Google 日历。学业预警与学籍只在教务单页应用里提供，这里用 `eas apps` / `eas app-url` 生成免登录页面地址，交给浏览器打开。成绩单可导出为自包含 HTML（可直接打印或另存 PDF）或 CSV：`eas transcript --format html|csv --output 文件`，桌面端「成绩单」页签也有「导出 HTML / 导出 CSV」按钮。邮件支持按 Coremail XT 的 `mbox:compose` 真实投递纯文本或 HTML 邮件（`mail send`，先 `--dry-run` 看摘要，再 `--yes` 投递；桌面端两次点击确认）。图书馆借阅走「统一身份认证令牌 → uaslib 票据 → findlib 会话」这条链路（`library borrow` / `library stats`，桌面端「借阅」页签）；uaslib 的本地登录只对图书馆自建账号开放，统一认证账号会被拒（`errorCode=206`），所以不要用学号 + 密码直连登录页。统一认证头像可导出（`ac portrait`，未设置时明确提示）。选课走学生端 `course-selection-api`：`eas elect probe` 自检登录链，`rounds/courses/mine` 只读，`take/drop` 两阶段确认，`grab` 轮询余量自动提交（`--dry-run` 可演练）。尚未实现：图书馆续借 / 预约、邮件草稿箱与附件上传、邮件附件发送、学业预警的结构化解析（只有页面入口）、选课志愿模式（多志愿排序投档）。协议规格整理在 [`docs/teishucan-libzzu-study.md`](docs/teishucan-libzzu-study.md)；竞品再见郑大（TeishuCan）的逐文件解剖见 [`docs/teishucan-anatomy.md`](docs/teishucan-anatomy.md)，其 307 个源文件的覆盖账本见 [`docs/teishucan-file-ledger.md`](docs/teishucan-file-ledger.md)。

### 搭配 Agent Skill

仓库提供 [`skills/zzu-campus/SKILL.md`](skills/zzu-campus/SKILL.md)，把上述命令封装成可直接挂载给 Claude Code / Codex 的技能，模型据此知道何时、如何调用 `zzu-campus`。参照抖音 `douyin-open-cli`、飞书 `lark-cli` 的做法：**CLI 全 JSON 返回 + 配套 Skill**，模型零适配即可读取与编排。

## 桌面端的快照缓存与错误分级

桌面端每个页面都直接打远端接口，网络一抖整块就白。现在读命令统一走一层快照缓存
（`src-tauri/src/cache.rs`）：同一登录会话内按数据域短期复用（未读 30 秒、成绩
15 分钟、课表 10 分钟、学期/培养方案 1 小时），抓取失败时回退到上一次成功快照，
所以断网时仍能看到上一次的数据；换账号或退出登录会立刻作废全部快照
（`DataCache::invalidate`）。手动点「刷新」时不走缓存（前端传 `force: true`）。

失败提示也做了分级（`grade_error`）：网络类错误提示「确认已连上校园网后重试」，
登录态类错误提示「到『统一认证』页重新登录」，其它错误原样透传，不再把
`error sending request for url (...)` 这种原文直接甩给用户。

`cache_stamps` 命令返回每个数据域最近一次成功抓取的时间戳，界面可用它显示数据新鲜度。

## MCP 服务器（给 AI Agent 直接调用）

`crates/zzu-mcp` 提供 stdio MCP 服务器，把上面的能力注册成 14 个只读工具：`zzu_status`、`zzu_devices`、`zzu_eas_semesters`、`zzu_eas_timetable`、`zzu_eas_grades`、`zzu_eas_exams`、`zzu_eas_classrooms`、`zzu_eas_plan`、`zzu_card_balance`、`zzu_card_energy`、`zzu_mail_unread`、`zzu_mail_list`、`zzu_library_borrow`、`zzu_sso_list`。Claude Code / Codex 这类客户端不必拼命令行，直接调用工具即可。

```sh
cargo build --release -p zzu-campus-mcp
claude mcp add zzu-campus -- "$PWD/target/release/zzu-campus-mcp"
```

- **与 CLI 共用会话**：先 `zzu-campus ac login --account <学号>` 登录一次，MCP 进程读同一份 `session.json`；也可以设置 `ZZU_CAS_ACCOUNT` / `ZZU_CAS_PASSWORD`（触发 MFA 时再给 `ZZU_CAS_SMS_CODE`）。
- **只读**：电费充值、发信、改密这类写操作不注册，避免模型误触真实扣款或真实投递。
- **适合长驻**：进程按行读 JSON-RPC，一次登录长期复用令牌，适合挂在编辑器里整天开着。

## 无桌面 Linux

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
cargo test -p zzu-campus -p zzu-campus-cli -p zzu-cas -p zzu-campus-mcp
cargo run -p zzu-campus-cli -- status --json
cargo run -p zzu-campus-desktop
cargo tauri build
```

### 实现结构

- `crates/campus`（`zzu-campus`）：校园网协议核心，分 `portal`（门户探测与 `a41.js` 解析）、`crypto`（XOR 查询编码）、`session`（重定向会话解析）、`client`（探测/登录/下线/运营商/在线终端）、`self_service`（`/Self` 自助服务，郑大未部署该路由，保留备将来）。
- `crates/zzu-cas`：郑州大学统一身份认证（CAS）客户端 —— RSA 加密登录、短信多因素认证（MFA）、设备信任、令牌管理与个人信息；`ecard`（校园卡余额、楼栋房间树、电量、账单、校园码、电费充值）、`eas` + `classroom` + `plan`（学期、课表、成绩、考试、空教室、培养方案、成绩单渲染）、`mail`（Coremail 未读、列表、读信、附件、发信）、`library`（uaslib 票据与 findlib 会话、借阅历史与统计）、`sso`（九类业务系统免登录地址）、`cashier`（网页充值下单、收银台渠道与支付动作）、`crypto`（SM2/SM4 报文加密）。
- `crates/cli`（`zzu-campus-cli`）：`zzu-campus` 命令行，含 `--json` 与语义化退出码；`ac`、`card`、`eas`、`mail`、`library`、`sports`、`sso`、`devices` 子命令对接统一身份认证、校园卡、教务、邮箱、图书馆与门户在线会话。
- `crates/zzu-mcp`（`zzu-campus-mcp`）：stdio MCP 服务器，把手写 JSON-RPC 2.0 的 `initialize` / `ping` / `tools/list` / `tools/call` 暴露给 AI Agent；21 个工具（14 个只读 + 7 个座位预约相关），复用 CLI 的会话存档，不注册任何扣款、发信或选课写操作；座位下单与取消必须显式 `confirm=true`。
- `src-tauri`：Tauri 2 桌面端（托盘、自动重连、开机自启，以及运营商、在线设备、统一认证、校园卡、教务、空教室、培养方案、成绩单、邮箱、借阅、服务共十二个面板）与静态 UI。
- `third_party/libzzu`：上游 [Illustar0/libzzu](https://github.com/Illustar0/libzzu) 的只读源码快照（MIT OR Apache-2.0，`v0.8.1` / `2f9428b`），仅作协议参照，已从工作区排除、不参与构建；详见 [`third_party/libzzu/VENDOR.md`](third_party/libzzu/VENDOR.md)。

测试用本地 stub 门户覆盖门户探测、认证参数（零 MAC、`jsVersion=4.2.2`、`terminal_type=3`）、XOR 编码、下线、运营商解析与连通性复验；`zzu-cas` 侧覆盖 RSA/SM2 报文、金额与日期校验、收银台支付动作解析（重定向与表单提交）、教务信封与课表归并、空教室分页、培养方案状态归一、Coremail 报文与会话过期、图书馆 HTML 解析、SSO 地址拼装、体育场馆 OIDC 取票与时段校验。安装包构建通过后，仍需在真实 `ZZU-WLAN` 上分平台验证掉线重登，并用小额金额验证一次真实充值链路。
