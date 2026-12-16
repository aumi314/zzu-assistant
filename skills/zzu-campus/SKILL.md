---
name: zzu-campus
description: Use when the user needs to check, restore, or manage Zhengzhou University (郑大 / ZZU) campus network authentication — running `zzu-campus` to read whether they are online, log back in when the session expired, log out the current terminal, discover the school portal address, or list ISP (carrier) account options; and when the user asks about their campus card balance, dorm electricity/电费, consumption bills, dynamic payment code, or electricity top-up under the ZZU unified authentication (CAS). Triggers include campus network disconnected, campus WiFi login expired, 空教室, 自习教室, 培养方案, 邮箱未读, 图书馆, 免登录跳转, "校园网", "认证", "重连", "登陆校园网", "郑大网络", "查认证状态", "校园卡", "卡余额", "宿舍电费", "电量", "账单", "付款码", "充电费", "教务", "课表", "成绩", "考试", "待考". All commands may be run with `--json` for structured output an agent can parse.
---

# zzu-campus — 郑州大学校园网认证（面向 AI Agent）

`zzu-campus` 是郑大校园网（Dr.COM eportal）的命令行客户端。它先探测强制门户，确认存在郑大认证跳转后才经校方 HTTPS 门户提交凭据；登录成功以真实连通性复验为准。所有命令都支持 `--json`，返回单行结构化 JSON，并带语义化退出码，可供 Agent 直接读写与编排。

For a plain status question, run `zzu-campus status --json` and report the result. Only log in, log out, or change credentials when the user asks for that action.

## 何时用哪个命令

| 用户意图 | 命令 | 只读 |
|---|---|---|
| 查是否联网 / 需不需要认证 | `zzu-campus status --json` | 是 |
| 认证过期，重新登录（需用户提供账号密码） | `zzu-campus login` | 否 |
| 注销当前终端的在线会话（换号 / 断开） | `zzu-campus logout --json` | 否（有副作用） |
| 查这个账号有几台设备在线 / 哪台占着名额 | `zzu-campus devices --account <学号> --json` | 是（需登录） |
| 只查本机当前会话 | `zzu-campus devices --ip <本机IP> --json` | 是 |
| 想知道当前门户地址（排查用） | `zzu-campus discover --json` | 是 |
| 列出运营商选项（移动 / 联通 / 电信） | `zzu-campus isps --json` | 是 |
| 统一身份认证登录（教务/校园卡/邮箱的前置总开关） | `zzu-campus ac login --account <账号>` | 否 |
| 查个人信息（姓名 / 身份 / 单位） | `zzu-campus ac info --account <账号>` | 是（需登录） |
| 查校园卡余额 | `zzu-campus card balance --account <账号>` | 是（需登录） |
| 查宿舍电量 / 电费 | `zzu-campus card energy --account <账号> [--room 12-301]` | 是（需登录） |
| 不知道房间号，先列楼栋房间 | `zzu-campus card rooms --account <账号> [--parent <编号>]` | 是（需登录） |
| 查消费/充值账单 | `zzu-campus card bill --account <账号> --from 2026-11-01 --to 2026-11-30` | 是（需登录） |
| 生成在线校园码（动态付款码） | `zzu-campus card code --account <账号>` | 否（含支付凭据） |
| 电费充值（真实扣款） | `zzu-campus card recharge --account <账号> --room <房间> --amount <元> --yes` | 否（扣款） |
| 查学期 / 课表 | `zzu-campus eas semesters` / `eas timetable --account <账号> [--week N]` | 是（需登录） |
| 查成绩 | `zzu-campus eas grades --account <账号> [--semester 2025-2026]` | 是（需登录） |
| 查待考安排 | `zzu-campus eas exams --account <账号>` | 是（需登录） |
| 查空闲教室（自习 / 找教室） | `zzu-campus eas classrooms --account <账号> [--date YYYY-MM-DD] [--free]` | 是（需登录） |
| 不知道可选条件，先看校区/楼栋/房型/节次 | `zzu-campus eas classroom-options --account <账号>` | 是（需登录） |
| 查培养方案完成情况 | `zzu-campus eas plan --account <账号> [--code 01]` | 是（需登录） |
| 查完整成绩单（绩点 / 排名） | `zzu-campus eas transcript --account <账号>` | 是（需登录） |
| 导出成绩单打印件 / 表格 | `zzu-campus eas transcript --account <账号> --format html --output 成绩单.html`（或 `--format csv`） | 是（需登录） |
| 发邮件（真实投递） | `zzu-campus mail send --account <账号> --to <收件人> --subject <主题> --body <正文> --dry-run`，确认后把 `--dry-run` 换成 `--yes` | 是（需登录，且不可撤销） |
| 导出课表到日历（.ics） | `zzu-campus eas ics --account <账号> -o 课表.ics --reminder 15` | 是（需登录） |
| 学业预警 / 学籍 / 校历等教务页面 | `zzu-campus eas apps` / `eas app-url <key> --account <账号>` | 否（含会话票据） |
| 导出统一认证头像 | `zzu-campus ac portrait --account <账号> --out avatar.png` | 是（需登录） |
| 查邮箱未读 / 收件箱 | `zzu-campus mail unread` / `mail list --page 1` | 是（需登录） |
| 查图书馆各馆剩余座位 | `zzu-campus seat premises --day YYYY-MM-DD` | 是（需登录） |
| 查某房间空闲座位 / 时段 | `zzu-campus seat seats --area 3 --day YYYY-MM-DD --free` / `seat slots --area 3` | 是（需登录） |
| 预约座位（真下单，占违约额度） | `zzu-campus seat book --seat 5071 --segment 1924261 --day YYYY-MM-DD --yes` | 否（有副作用） |
| 取消预约（需预约 id） | `zzu-campus seat cancel --id 6537425 --yes` | 否（有副作用） |
| 取网页版邮箱免登录入口 | `zzu-campus mail url --account <账号>` | 否（含会话票据） |
| 读邮件正文 / 看附件 | `zzu-campus mail read --account <账号> --id <邮件编号> [--out 正文.txt]` | 是（需登录） |
| 下载附件 | `zzu-campus mail download --account <账号> --id <邮件编号> --attachment <附件编号> [--out 保存路径]` | 是（需登录） |
| 列可免登录跳转的业务系统 | `zzu-campus sso list` | 是 |
| 生成某系统免登录地址（图书馆等） | `zzu-campus sso url <key> --account <账号>` | 否（含会话票据） |
| 查图书馆借阅记录 | `zzu-campus library borrow --account <账号> [--page 1 --size 20]` | 是（需登录） |
| 查图书馆借阅统计 | `zzu-campus library stats --account <账号>` | 是（需登录） |
| 查可预约体育场馆 | `zzu-campus sports venues --account <账号> [--keyword 羽毛球]` | 是（需登录） |
| 查场馆当天空闲整点 | `zzu-campus sports free --account <账号> --venue <场馆ID>` | 是（需登录） |
| 预约场馆（默认只校验） | `zzu-campus sports book --account <账号> --venue <场馆ID> --start 20:00 --end 21:00 [--yes]` | 是（`--yes` 才真实占位） |
| 查我的场馆预约 / 取消 | `zzu-campus sports mine --account <账号>` / `zzu-campus sports cancel --account <账号> --id <预约ID>` | 是（需登录） |

## 统一身份认证（CAS）

`zzu-campus ac` 一族命令对接郑大统一身份认证（`cas.s.zzu.edu.cn`）：

- `ac login --account <账号> [--device <设备ID>]`：账号密码走 RSA 加密提交；若账号/设备需要短信 MFA，会自动发送验证码并交互提示输入，随后完成登录并尽力返回个人信息。账号可带运营商后缀。
- `ac send-sms --account <账号>`：只输出脱敏安全手机号并发送短信验证码，供分步 MFA 流程使用。
- `ac info --account <账号>`：登录后查询个人信息（`--json` 输出 `uid/name/identityTypeName/organizationName` 等）。

**令牌策略**：客户端不后台保活、不用缓存密码隐式重登（避免挤掉手机端 App 的登录态）；重登须显式触发。密码默认在交互终端输入；受信任的本机自动化可用环境变量 `ZZU_CAS_PASSWORD` 传入，程序不落盘、不写日志，`--json` 永不回传密码。

### 账号临时锁定（踩过）

CAS 对「短时高频登录」有风控：几分钟内连续二十来次登录（典型场景是循环调用每条都要重新取票的命令，例如 `sports`/`sso url`），会返回

```
401  <title>这个账户已经被锁住了。 - 郑州大学</title>
```

此时所有 `idToken` 换票都会失败，CLI 报 `access token missing`。**这是临时锁，按时间自动解除（实测约 5–30 分钟），不是封号**，不用改密码、不用找管理员。

处理方式：

1. 立刻停止重试——重试会延长锁窗口；
2. 不要 `ac logout`，已有 `~/.local/state/zzu-campus/session.json`（CAS 令牌）和 `sports_token.json`（OIDC 令牌）仍然可用；
3. 等 5–30 分钟后再跑一次；判断是否解除：`idToken` 换票应返回 `302` 且 `Location` 带 `?ticket=ST-...`，而不是 `401`；
4. 想立刻恢复可走统一身份认证「自助服务 / 忘记密码」重设一次密码（重设会清掉锁定计数）。

预防：一条命令只登录一次——批量查询用一次进程跑完（`--json` 批量读），不要 shell 里循环调 CLI；需要长时间连续调用时复用缓存的令牌，或直接用 `ZZU_SPORTS_TOKEN` 注入。

## 校园卡与电控（`card`）

`zzu-campus card` 一族命令复用同一套 CAS 登录（`--account` 必填，密码在交互终端输入）：

- `card balance`：卡余额，`--json` 返回 `{"ok":true,"action":"balance","balance":123.45}`。
- `card energy [--room 12-301]`：宿舍电量与电费；不给 `--room` 时用校园卡绑定的默认房间。返回 `room/roomName/remainingEnergy/unitPrice/electricityBalance/cardBalance/status`。
- `eas elect probe [--account 学号]`：选课链路自检（CAS→学生端→JWT→学生 id→服务器时间）。
- `eas elect rounds`：当前开放的选课轮次（id/名称/起止/状态）。
- `eas elect courses --round ID [--keyword K] [--free]`：本轮课程与余量（capacity/selected/remaining/timeText/conflict/chosen）。
- `eas elect mine --round ID`：本轮已选课程。
- `eas elect take --round ID --course 教学班ID [--yes]` / `eas elect drop ...`：选课 / 退课（两步：预检 → 提交 → 轮询结果）。
- `eas elect grab --round ID (--course ID,... | --keyword K) [--interval ms] [--minutes N] [--dry-run] [--yes]`：抢课循环，一有名额立即提交，成功即停；`--dry-run` 只演练不发请求。
- `card rooms [--parent <编号>]`：逐层列出楼栋 → 楼层 → 房间，返回 `{编号: 名称}`；确定房间号后再查电量或充值。
- `card bill --from YYYY-MM-DD --to YYYY-MM-DD [--kind consumption|recharge|subsidy] [--page N] [--size N]`：账单流水。上游不返回总数，返回条数少于 `--size` 即末页。
- `card code`：在线校园码（动态付款码）。**输出含实时支付凭据**，只回显给用户本人，不要写进日志、提交或聊天记录；默认 60 秒刷新。
- `card recharge --room <房间> --amount <元> --yes`：电费充值，**真实扣款**。

**扣款规则（务必遵守）**：

1. 未经用户明确同意，不要执行 `card recharge`；执行前先把「房间 + 金额 + 从卡余额扣款」讲清楚。
2. 非交互环境必须显式 `--yes`；交互终端会要求输入 `yes` 二次确认。
3. 校园卡支付密码只在交互终端输入，**不要索取、不要代填、不要落盘**。
4. 若返回错误提示支付结果未知，**不要自动重试**；先 `card balance` 或 `card bill` 核对是否已扣款，再决定下一步。
5. 金额上限 1000 元，最多两位小数。

## 教务（`eas`）

`zzu-campus eas` 一族复用同一套 CAS 会话（`--account` 必填，密码在交互终端输入；`--device` 可固定设备 ID，避免重复触发 MFA）：

- `eas semesters`：可见学期，按 id 倒序，`--json` 返回 `[{id,code,nameZh,schoolYear,startDate,endDate,weekIndices}]`。
- `eas timetable [--semester <id>] [--week N] [--experiments]`：课表。不给 `--semester` 取当前学期，`--week` 只留该教学周，`--experiments` 附带实验课。返回 `classId/courseName/teacher/place/weekIndex/weekday/startUnit/endUnit/startTime/endTime/state` 等。
- `eas grades [--semester <关键词>]`：成绩，可按学期名称关键词过滤，返回 `courseName/credits/score/gp/studyType`。
- `eas exams`：待考安排，已排定的在前，返回 `date/startTime/endTime/place/seatNumber`。

- `eas classroom-options`：空教室查询的可选条件，返回 `campuses/buildings/roomTypes/floors/units`（节次含起止时间）。
- `eas classrooms [--date YYYY-MM-DD] [--campus N] [--buildings 1,2] [--building-name 南1] [--room-types 3] [--floors 2,3] [--min-seats N] [--max-seats N] [--free] [--all] [--page N] [--size N]`：空教室查询，日期缺省为东八区今天。`--free` 只保留当天整天空闲的教室（自动抓取全部页，返回的 `totalItems` 为过滤后的条数）；`--all` 抓取全部页（4 路并发，最多 40 页，超过时自动放大每页条数），适合一次给出候选清单。`--building-name` 按楼栋名称子串匹配（可配合 `--campus` 限定校区），省去先查 `eas classroom-options` 的楼栋编号。返回 `items[{id,name,campus,buildingId,occupations[{activityName,startTime,endTime}]}]` 与 `totalItems/totalPages`。
- `eas plan [--code 01]`：培养方案完成情况，按培养类别展开模块树与课程，返回 `cultivateCode/cultivateName/requiredCredits/passedCredits/takingCredits/progressPercent/modules[]`。
- `eas transcript --format text|json|html|csv [--output PATH]`：完整成绩单，按学期归并（最新在前），返回 `gpa/rank{rank,total}/earnedCredits/semesters[{id,code,name,startDate,credits,gpa,courses[{courseCode,courseName,credits,score,gradePoint,passed,retake,state}]}]`；`html` / `csv` 走本地渲染，输出自包含打印页或 RFC 4180 表格。未完成评教的课程 `score/gradePoint/passed` 为空，不要当成挂科。
- `eas ics`：把课表导出成 iCalendar 文本，多周同一时段合并为一条 `RRULE` 事件，停课周进 `EXDATE`；`-o` 写文件，缺省打印到标准输出；`--reminder <分钟>` 写 `VALARM` 课前提醒，`--calendar-name` 改日历名（缺省用学期名）。桌面端「导出日历」按钮写到系统下载目录。
- `eas apps`：教务单页应用清单（`student_status`、`academic_warnings`、`grades`、`school_calendar` 等 10 项）。`eas app-url <key>` 生成带 `idToken` 的地址，**含会话票据**，只回显给用户本人。

课表与成绩均为只读查询，不涉及扣款；`weekday` 为 1–7（周一至周日），`weekIndex` 为教学周序号。

## 邮箱与业务系统（`mail` / `sso`）

`zzu-campus mail` 用 CAS 的 `userToken` 换取 Coremail 的 `sid`（会话 20 分钟，过期自动重换一次）：

- `mail unread`：收件箱未读数。
- `mail list [--page N] [--size N]`：收件箱摘要，按到达时间倒序，返回 `from/subject/receivedTime/isRead/hasAttachment/summary`。
- `mail url`：网页版邮箱免登录地址。**含会话票据**，只回显给用户本人。
- `mail read --id <编号>`：读单封邮件，返回主题 / 发件人 / 收件人 / 时间 / 正文 / 附件清单（附件含 id、文件名、类型、大小）；`--out` 把正文落盘（HTML 优先，缺省纯文本）。
- `mail download --id <编号> --attachment <附件编号>`：下载附件（走 `mbox:getMessageData` 取原始报文后按偏移切片解码），缺省按附件原名保存到当前目录，`--out` 指定路径。
- `mail send --to <收件人> --subject <主题> --body <正文>`：先用 `--dry-run` 打印摘要（收件人/主题/字数/正文类型），确认无误再带 `--yes` 真实投递；非交互环境没有 `--yes` 会直接报错。这是不可撤销的对外动作，务必先预览。返回 `{messageId}`（可能为空）。
- **TLS**：`mail.v.zzu.edu.cn` 只返回叶子证书，链上缺 DigiCert 中间证书；`MailClient` 已内置 `certs/digicert-basic-ov-g2-cn.pem`（有效期至 2032-12-14）作为额外根，无需调用方处理。

`zzu-campus sso` 生成带 `idToken` 的免登录跳转地址：

- `sso list`：可跳转的系统与 key（library / library-reservation / leave / sports-venue / digital-logistics / online-service-hall / president-mailbox / ecard / email）。
- `sso url <key> --account <账号>`：输出该系统的免登录地址。**含会话票据**，只回显给用户本人，不要写进日志或聊天记录。

## 图书馆借阅（`library`）

`zzu-campus library` 用 CAS 的 `userToken` 走「`cas/t/login?origService&origCasSecret` → `uaslib/cas/zzuCas/login`」换出 uaslib 会话，再落到 `findlib`：

- `library borrow [--page N] [--size N]`：借阅历史（含未还），返回 `items[].bookTitle/author/loanDate/returnTime` 与 `page/pageSize/total`；`returnTime` 为 `-` 表示未还。
- `library stats`：借阅统计（`loanHistoryTime` 原样返回）。

注意：uaslib 的本地登录只对图书馆自建账号开放，用学号直连登录页会被拒（`errorCode=206`，登录类型不匹配），必须走上面的令牌链路。

## 体育场馆预约（`sports`）

`zzu-campus sports` 走 `yxxxh.zzu.edu.cn` 的 Infoplus 平台：先由 CAS 的 `userToken` 换 OIDC `access_token`（隐式流，需跟随多跳），再打 GraphQL 端点 `/bus/graphql/apps_yy_sys`。

- `sports venues [--keyword 羽毛球]`：可预约场馆（id / 名称 / 余量 / 位置）。
- `sports free --venue <ID> [--date YYYY-MM-DD] [--from 8 --to 22]`：逐小时探测空闲时段；平台**只允许约当天**，空档以整点为单位。
- `sports book --venue <ID> --start HH:MM --end HH:MM`：默认 dry-run 只校验，回显服务端 `code` 与原因（冲突 / 超次数 / 不在开放时段）；加 `--yes` 才真正下单（占用名额，不可自动撤销）。
- `sports mine` / `sports cancel --id <ID>`：我的预约与取消。

说明：令牌缓存在 `~/.local/state/zzu-campus/sports_token.json` 约 25 分钟；可用 `ZZU_SPORTS_TOKEN` 临时注入。取票失败会重试 3 次（间隔 3 秒、每次独立 cookie 会话）。**不要在 shell 里循环调用这些命令**——每条都是一次完整登录，会触发 CAS 账号临时锁定，详见上文「账号临时锁定」。

## 门户与 AC

郑大校内有多台认证设备（AC），各自维护自己网段的在线会话表：`172.16.0.114`（portal0）管 `10.166.x`，`172.16.4.14`（portal1）管 `10.172.x`。`devices` 会遍历所有可达 AC 并合并，但**跨网段的终端只有在该网段的机器上才查得到**——从 A 网段查 B 的 AC 会得到 `获取用户在线信息数据为空`。回答「几台在线」时要说清楚这一点，不要把某个 AC 的条数当成账号总数。

`/drcom/chkstatus` 的 `olno` 只统计本机 IP，不是设备总数。

## 结构化输出约定

- **`ok` 恒存在**：成功 `true`；失败 `false` 且带 `error` 或 `detail`。
- **退出码**：`0` = 在线 / 操作成功；`2` = 需要认证（非在线）；`1` = 探测或参数失败。据此分支，不必解析文本。
- **`status` 命令的 `status` 字段**：`online` / `login_required` / `other_portal` / `unavailable`。
- **账号可带运营商后缀**：如 `2021000101@cmcc`，登录时原样透传。
- **永不回传密码**：`--json` 输出不含任何凭据；`login` 默认交互输入，非 TTY 自动化由调用方用 `ZZU_CAS_PASSWORD` 提供，助手不得把它写进脚本、日志或提交。

## 典型调用

```sh
# 只读检查
zzu-campus status --json
# → {"detail":"网络已连通。","ok":true,"status":"online"}           退出码 0
# → {"detail":"郑大校园网需要认证。","ok":true,"status":"login_required"} 退出码 2

# 已联网时 discover 会报“未发现认证重定向”
zzu-campus discover --json
# → {"error":"未发现校园网认证重定向，当前可能已联网。","ok":false}   退出码 1

# 运营商列表
zzu-campus isps --json
# → [{"name":"校园网","suffix":""},{"name":"中国移动","suffix":"@cmcc"}]
```

## 引导用户的规则

1. **先 status 再动作**：在 `login` / `logout` 之前先 `status --json` 确认确实是 `login_required`，避免无谓操作。
2. **login 默认需要用户在场**：`login` 会交互提示输入账号和密码；受信任的本机自动化可改用 `ZZU_CAS_PASSWORD`，但不得回显或转存该值。
3. **logout 有副作用**：注销会把当前终端踢下线，先向用户确认意图。
4. **被拒冷却**：后台 `watch` 模式在门户拒绝登录后会冷却一小时；手动 `login` 不受此限，可立即重试。
5. **多网卡**：Linux / macOS 若探测到错误出口，用 `--interface <网卡名>` 指定真正连接校园网的接口。

## 走 MCP 而不是命令行（可选）

装了桌面端或自己编译过 `zzu-campus-mcp` 时，客户端可以直接挂 MCP 服务器，不必拼命令行：

```sh
claude mcp add zzu-campus -- "$HOME/myproject/zzu-assistant/target/release/zzu-campus-mcp"
```

工具名与命令一一对应（`zzu_status`、`zzu_devices`、`zzu_eas_*`、`zzu_card_*`、`zzu_mail_*`、`zzu_library_borrow`、`zzu_sso_list`），全部只读；充值与发信不注册，需要时仍回到 CLI 走两次确认。MCP 进程与 CLI 共用 `session.json`，所以先 `zzu-campus ac login --account <学号>` 登录一次即可。

## 平台备注

- Windows / macOS / Linux 均可用 CLI。`--interface` 仅 Linux / macOS 支持。
- 桌面端（Tauri）用于人机交互：托盘、自动重连、开机自启，凭据存系统凭据库。
- 无桌面 Linux 用 `watch` 子命令配合 systemd 用户服务与 `systemd-creds` 加密凭据。
