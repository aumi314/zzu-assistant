# TeishuCan / libzzu 研究笔记与 zzu-assistant 对标
> 配套文档：`docs/teishucan-anatomy.md`（TeishuCan 产品层解剖：会话状态机、缓存、冲突消解、工程实践）。


> 研究对象：<https://github.com/Illustar0/TeishuCan>（再见郑大，Kotlin/Compose 跨平台客户端）
> 及其底层 Rust 库 `libzzu` / `zzu`（`com.illustar0:zzu`）。
> 目的：给接手 `zzu-assistant`（郑大校园网认证工具）提供技术对标与可落地改造路线。

---

## 1. 三仓关系与架构

```
            ┌─────────────────────────────┐
            │ TeishuCan（KMP + Compose）   │  UI/业务/提醒/桌面/移动
            │  androidApp / composeApp /  │
            │  desktopApp / iosApp        │
            └──────────────┬──────────────┘
                           │ 依赖 com.illustar0:zzu:0.7.0（KMP 绑定）
            ┌──────────────▼──────────────┐
            │ zzu-kotlin（KMP bindings）  │  JNA(android/jvm) + cinterop(apple)
            └──────────────┬──────────────┘
                           │ JNI/FFM/cinterop → C ABI
            ┌──────────────▼──────────────┐
            │ libzzu（Rust crate，cdylib+  │  导出 C ABI（libzzu.h）
            │ staticlib，crate name zzu） │  + 全平台预编译
            └──────────────┬──────────────┘
                           │ 进程内调用
            ┌──────────────▼──────────────┐
            │ zzu（异步 Rust 客户端库）    │  auth/eas/ecard/mail/network
            └─────────────────────────────┘
```

- **TeishuCan**：GPL-3.0，JetBrains Compose Multiplatform + Miuix 组件库，Metro DI，Ktor。功能面很宽（课表、空教室、校园卡、电控电费、教务、图书馆、邮箱、服务大厅、DeepLink、桌面小组件、上课提醒、App 自更新）。
- **libzzu**：MIT OR Apache-2.0。`crates/zzu` 是异步 Rust 库；`crates/libzzu` 用 cbindgen 导出 C ABI（`#![forbid(unsafe_code)]`，ABI 版本 5.1）。
- **zzu-kotlin**：Apache-2.0，KMP 绑定，maven 坐标 `com.illustar0:zzu`，各平台内置预编译原生库（Android 4 ABI 的 .so、JVM 内 mac/linux/win x86_64+aarch64、Apple 内嵌 .a）。

**对 zzu-assistant 的意义**：zzu-assistant 是纯 Rust（`crates/campus` + `crates/cli` + Tauri 2 桌面）。它最初只有「硬编码单点」的校园网认证，libzzu 的 `network` 模块（自动探测、XOR、运营商后缀、logout、自助服务）是这次重构的协议依据，CAS/教务/校园卡/电控/邮箱则被移植进 `crates/zzu-cas`。`crates/zzu/src/network.rs` 与 `auth.rs`/`eas/`/`ecard.rs`/`mail.rs` 都在 `third_party/libzzu` 里可查。

---

## 2. libzzu 概览

- workspace：`crates/zzu`（异步库）+ `crates/libzzu`（C ABI），resolver 3，edition 2024，`rust-toolchain = 1.99.1`。
- 依赖：reqwest 0.13（rustls/cookies/json/query/form/charset/gzip）、jiff 1（内置 tzdb）、rsa 0.10（pkcs1v15）、sm2 0.14、sm4 0.6、ecb 0.2、scraper 0.29、schemars 1、rust_decimal 1.43、icalendar 0.17、tokio 1（rt/sync/time/net）、base64/hex/pem/rand/regex/encoding_rs/serde/serde_path_to_error/thiserror 2/url。
- release profile：`opt-level="z"`、`lto=true`、`codegen-units=1`（体积优先，适合移动端打包）。
- feature 划分：`auth`（CAS）、`eas`（依赖 auth，+icalendar）、`ecard`（依赖 auth，+sm2/sm4/ecb/rust_decimal/scraper）、`mail`（依赖 auth）、`network`（**独立，不依赖 CAS**）、`schemars`。默认全开。
- 构建脚本：`dotnet run --project build -- Check` / `Package --platform <target>`（见 `build/platforms.json`，Cross.toml 处理交叉编译）。

### C ABI（libzzu.h / ABI.md）
- `zzu_abi_version() = (major<<16)|minor`；SDK 加载时校验 major 相等、minor≥。`#define ZZU_ABI_VERSION_MAJOR 5 / MINOR 1`。
- 句柄族：`ZzuRuntime`、`ZzuCasClient`、`ZzuEasClient`、`ZzuEcardClient`、`ZzuMailClient`、`ZzuPortalClient`、`ZzuSelfServiceClient`；`ZzuBuffer`（UTF-8 JSON，`zzu_buffer_free` 释放）、`ZzuCall`（取消用）。
- 每个客户端都有三件套：`zzu_<x>_new(...)`（本地构造，不联网）/ `zzu_<x>_free` / `zzu_<x>_call`（异步，回调在 `zzu-worker` 线程恰好一次）/ `zzu_<x>_call_blocking`（阻塞；禁止在回调线程调用，返回 `ZZU_INVALID_INPUT`）。
- 本地纯函数：`zzu_timetable_to_calendar`、`zzu_room_id_parse`、`zzu_recharge_order_checkout_url_for`。
- 状态码：0 OK / 1 INVALID_INPUT / 2 TRANSPORT / 3 HTTP / 4 DECODE / 5 AUTHENTICATION / 6 REMOTE / 7 NOT_FOUND / 8 CRYPTO / 9 RUNTIME / 10 PANIC / 11 UNKNOWN / 12 TIMEOUT / 13 CANCELLED / 14 UNKNOWN_METHOD。错误 JSON 结构 `{status,kind,message,cause,request{method,url,statusCode,errorCode,responseBody}}`。
- JSON 规范：camelCase 字段、snake_case 枚举；无返回值返回 `null`；空参数传 `NULL`+0 或 `"{}"`（禁 `"null"`）；金额为十进制字符串（元）；日期 `YYYY-MM-DD`；时刻 `HH:MM:SS`；带时区 `2026-10-26T08:00:00+08:00[Asia/Shanghai]`。
- 关键约束：**Android 上 `zzu_runtime_new` 必须传 `rootCertificatesPem`**（从 AndroidCAStore `system:` 别名拼 PEM），否则返回 `ZZU_INVALID_INPUT`。
- 会话策略：库内**不后台保活、不隐式重登**（避免挤掉手机端会话），由 SDK 显式 login/reauthenticate。EAS/Ecard/Mail/SelfService 用公平异步读写锁（写操作独占、查询共享）；panic 持锁 → poisoned，后续全返回 `ZZU_PANIC`。

---

## 3. 校园网 Portal 协议（libzzu `network` 全实现）

这是 zzu-assistant 最该直接移植的部分，`crates/zzu/src/network.rs` 已把协议细节全部逆向清楚。

### 3.1 自动探测 `discover_portal_info()`
1. 用 **IPv4-only 解析器** GET `http://www.bilibili.com`（`Policy::limited(10)`，自建 Ipv4OnlyResolver 防 happy-eyeballs 走 IPv6 让 eportal 认错终端）。
2. 若最终 URL 已是 `https://www.bilibili.com` → 说明已联网，返回 `Error::remote("未发现校园网认证重定向，可能已经联网")`。
3. 从重定向 URL 的 query 取 `userip` / `wlanuserip` = 终端内网 IP。
4. GET `{origin}/a41.js`（UTF-8 失败退 GBK）：
   - 正则 `domainName` → 替换 host；
   - 正则 `enableHttps` / `epHTTPSPort|enHTTPSPort`（默认 802）/ `epHTTPPort`（默认 801）→ 拼 `portalServerUrl`。
5. 产出 `PortalInfo{auth_url, portal_server_url, user_ip}`。

### 3.2 登录 `login(account, password, encryption)`
- 路径 `GET {portalServerUrl}/eportal/portal/login`，query 参数：
  | 字段 | 值 |
  |---|---|
  | callback | `dr1003` |
  | login_method | `1` |
  | user_account | `,0,{account}`（融合宽带自己加 `@cmcc/@unicom/@telecom`） |
  | user_password | `STANDARD base64(password)`（Xor 时另做 XOR） |
  | wlan_user_ip | user_ip |
  | wlan_user_ipv6 | 空 |
  | **wlan_user_mac** | **`000000000000`**（libzzu 用固定值，**不是**跳转里的真实 MAC） |
  | wlan_vlan_id | `0` |
  | wlan_ac_ip / wlan_ac_name | 空 |
  | authex_enable | 空 |
  | jsVersion | **`4.2.2`** |
  | terminal_type | **`3`** |
  | lang | `zh-cn` |
  | encrypt | Xor 时为 `1`，否则省略 |
  | v | `rand(500..=10499)` |
- 解析 JSONP `dr1003({...})`，**成功判定 `result == 1`**。

### 3.3 下线 `logout()`
- 路径 `GET /eportal/portal/logout`，`callback=dr1004`，`user_account="drcom"`，`user_password="123"`，`ac_logout=1`，`register_mode=1`，其余同 login。
- **无需账号密码**即可下线当前 user_ip。

### 3.4 运营商列表 `isps()`
- `GET /eportal/portal/page/loadConfig` → `{program, page}` → `GET /eportal/extern/{program}/{page}/hipad.js`（GBK）→ 正则取 `bodyContent` → scraper 解析 `select[name=ISP_select] option`（跳过 `-1`）→ `{name, suffix}`。

### 3.5 XOR 加密 `encode_portal_field(user_ip, encryption, text)`
- key = user_ip 各字符的码位折叠 XOR；每个明文字符 → `{:02x}` 与 key 异或；字段 >512 报错。

### 3.6 自助服务 `SelfServiceClient`
- `GET /Self/login/` 拿 `checkcode` → `GET /Self/login/randomCode?t=` → `POST /Self/login/verify` 表单（账号密码+验证码）→ 判断 URL 是否含 `dashboard`。
- `online_devices` = `GET /Self/dashboard/getOnlineList?...`；`kick_device` = `GET /Self/dashboard/tooffline?sessionid=`；`logout` = `GET /Self/login/logout`。

### 3.7 zzu-assistant 的移植结果

§3.1–§3.5 的八项差异（动态探测、`4.2.2` / `terminal_type=3`、零 MAC、XOR、运营商、logout）已全部补齐，落点见 §7。仍与 libzzu 不同的是**在线设备查询**：zzu-assistant 走门户的 `online_list`（见 §3.8），libzzu 走 `/Self` 自助服务（实测两台门户的 `/Self/*` 均返回 nginx 404，即路由未部署，`self_service.rs` 保留但无法在线验证）。

### 3.8 在线会话查询（`online_list`）与多 AC 拓扑

门户脚本 `a41.js` 里 `checkStatus` 会调 `portal_api + 'online_list'`，这是**账号级**的在线终端列表，只传学号即可，不需要密码：

```
GET {portal}/eportal/portal/online_list?callback=dr1005&user_account=<学号>
    &user_password=&wlan_user_mac=&wlan_user_ip=<base64(本机IP)>&wlan_user_ipv6=
    &jsVersion=4.2.2&lang=zh
→ dr1005({"result":1,"msg":"获取用户在线信息成功！","list":[{"online_session":54220,
   "online_time":"2026-12-13 16:44:10","online_ip":"10.166.210.200","online_mac":"901057d0877f",
   "time_long":"9455","uplink_bytes":"1341667","downlink_bytes":"1447274",
   "nas_ip":"...","user_account":"202510010119","is_bind_mac":"1","is_owner_ip":"0"}],"total":1})
```

与 `GET /drcom/chkstatus` 的区别：`chkstatus` 的 `olno` / `olmac` **只统计本机 IP 的会话**（一直为 1），不能用来数设备。

**关键：每个 AC 只报自己网段的会话。** 校内至少两台 AC：

| 门户 | 地址 | 管辖网段（实测） |
|---|---|---|
| portal0 | `172.16.0.114`（:802 https / :801 http） | `10.166.x` |
| portal1 | `172.16.4.14` | `10.172.x` |

- 从 `10.166.210.200` 查 portal1 的 `online_list` 返回 `{"result":0,"msg":"获取用户在线信息数据为空！"}`，查 portal0 正常；从 `10.172.4.66` 则相反（portal1 返回 302，portal0 直接 `000` 超时）。
- 因此单台机器只能看到自己所在 AC 的会话。`zzu-campus devices` 会遍历所有可达 AC 并合并去重，但**跨网段的终端仍要在那个网段的机器上查**。
- 2026-12-13 实测：同一账号 3 台设备分布两 AC（`10.166.209.105` iPad、`10.166.210.200` 本机在 portal0；`10.172.4.66` 在 portal1），三台同时在线未被踢——配额更可能是按 AC 各算，而不是账号级 3 台。
- AC 由所连 AP 决定，客户端选不了：换 AC 只能换位置/换 AP。
- 踢线未打通：`/eportal/portal/{offline,kick,tooffline,offline_session,logout}` 都返回 ThinkPHP「页面错误」异常页。
- 排障：本机若跑 Clash / mihomo 等 TUN 代理，去往 `10.166.x`、`172.16.x` 的请求会被劫持成 `000`/空响应，curl 要加 `--noproxy '*'`；`portal0.zzu.edu.cn` 在本机 DNS 可能解析为空，用 IP 直连。

---

## 4. CAS 统一身份认证（libzzu `auth`）

### 4.1 常量
- `CAS_URL = https://cas.s.zzu.edu.cn`；`AUTHX_URL = https://authx-service.s.zzu.edu.cn`；`APP_AGENT = "SWSuperApp/1.1.1()"`。
- INFO `…/personal/api/v1/personal/me/user`；EMAIL `https://service.s.zzu.edu.cn/portalApi/api/open/email/login`。
- SSO 目标：PRESIDENT_MAILBOX / ECARD(`host=11&org=2`) / LIBRARY / LIBRARY_RESERVATION(`order.lib…/v4/login/cas`) / LEAVE / SPORTS_VENUE / DIGITAL_LOGISTICS / ONLINE_SERVICE_HALL。

### 4.2 登录流程
1. `tokens.is_reusable()`：user_token exp > now+900s 且 refresh_token 未过期，则直接复用。
2. `detect_mfa`：`POST /token/mfa/detect`，带 **RSA 加密**（PKCS1v15 + `"__RSA__"+base64`）的 username/password + device_id → 若 `need && !verified` 返回 `MfaRequired`。
3. `public_key`：`GET /token/jwt/publicKey`（UA `okhttp/3.12.1`）。
4. `POST /token/password/passwordLogin?app_id=com.supwisdom.zzu&os_type=android&geo=&device_id=&client_id=&mfa_state=`，body = 加密凭据。
5. 响应 `data.code` 取 `id_token`(userToken)、`refresh_token`；校验 JWT。密码错误靠响应 body `message=="Bad credentials"` 判 `InvalidCredentials`。

### 4.3 短信 MFA
- `prepare_sms`：`GET /token/mfa/initByType/securephone?state=` → `{gid, secure_phone, attest_server_url}`。
- `send_sms`：`POST {attest}/api/guard/securephone/send` body `{gid}`。
- `verify_sms`：`POST {attest}/api/guard/securephone/valid` body `{gid, code}`，返回 `status==2` 视为通过；然后需再 `login`。

### 4.4 SSO 跳转
- Email：带 `Cookie: X-Id-Token` + header 请求 `EMAIL_URL` 取 `Location`；网关有偶发无响应节点，用**阶梯对冲**（1500ms 间隔最多 4 次并发补发）。
- Library/Leave/SportsV/DigitalLogistics/OnlineServiceHall：本地拼 `{CAS}/cas/login?service=&idToken=`。
- PresidentMailbox/Ecard：拼 `token=`；UndergradEas：拼 `idToken=`。

### 4.5 其它
- `user_info` → `PersonalInfo{uid,name,identity_type_name,identity_type_id,organization_name,organization_id}`。
- `set_device_trust(device_id, trusted)` → `PUT …/trustUsedAgent`（响应字段拼写是 `acknowleged`）。
- `logout()` 仅清本地会话。

---

## 5. 教务 / 校园卡 / 邮箱（产品扩张参考）

| 模块 | base | 关键方法 | 要点 |
|---|---|---|---|
| **EAS 教务** | `https://jwxt.zzu.edu.cn` | semesters / current_semester / timetable{semesterId?,includeExperiments?} / transcript / exams / program_completion / classroom_catalog / classroom_occupancies(page…) | 课程模型 `Course{id,code,name_zh,credits,…}`、`PeriodInfo`；空教室分页并发（默认 8，整校约 1658 间，注意 15s 时限）；`zzu_timetable_to_calendar` 导出 .ics |
| **Ecard 校园卡/电控** | `https://ecard.v.zzu.edu.cn/server` | login / balance / payment_code / transactions / locations / energy_account / remaining_energy / recharge_energy / create_recharge_order / payment_channels / prepare_payment | **SM2+SM4** 加密：随机 SM4 key，SM2 公钥加密 key（header `X-Sm4-Key`），响应 SM4 解密；会话 45 分钟阈值；电控 room 格式 `area-building--level-room` |
| **Mail 邮箱** | `https://mail.v.zzu.edu.cn/coremail/s/json` | login(换 sid) / webmail_url / unread_count / messages{page,pageSize} | Coremail JSON 协议 `func=mbox:listMessages`；sid 会话 20 分钟并自动重试一次；读信跳网页版 |

---

## 6. 对 zzu-assistant 的落地改造路线

### P0：把校园网链路做全（移植 network.rs）——✅ 已落地
1. 在 `crates/campus` 新增 `portal.rs`，移植 discover / login / logout / isps / XOR / SelfService。
2. `CampusClient` 改为：先 `discover()` 拿 portal 地址与 user_ip，再 login；失败回退旧的硬编码地址做兼容。
3. 参数对齐 libzzu：`jsVersion=4.2.2`、`terminal_type=3`、`wlan_user_mac=` 可配置（默认跳转 MAC 或 `000000000000`）。
4. 桌面 UI 增加：运营商选择、手动下线、在线设备列表、踢设备。
5. 保留 Zeroize 凭据、系统凭据库、REJECTION_COOLDOWN 等既有优点。

### P1：接入 CAS（可选，为多服务铺路）——✅ 已落地
- 把 libzzu `auth.rs` 的 RSA 登录 + MFA 流程移植为 `crates/campus` 的 `cas` 模块；凭据同样进凭据库。
- 提供 `user_info` 展示姓名/院系，替代纯学号展示。

### P2：功能扩张（按需求取舍）——已落地空教室 / 培养方案 / 邮箱 / SSO / 图书馆借阅 / 体育场馆预约，余学业预警（仅单页应用入口）
- 校园卡余额、宿舍电量（高频刚需，复用 ecard SM2/SM4）；课表（复用 eas + .ics 导出）。

### 工程注意
- reqwest 升到 0.13 + rustls（与 libzzu 对齐）；edition 2024 / toolchain 1.99 已是 zzu-assistant 现状。
- Linux/macOS 的 `--interface` 绑定源地址能力 libzzu 用 `sourceAddress: user_ip|system` 表达，移植时保留 zzu-assistant 现有 `.interface()` 作为 system 模式。
- 若走「直接依赖 libzzu C ABI」而非移植源码：zzu-assistant 作为 Rust 项目更适合**直接移植源码**（同语言、免 FFI、可裁剪 feature），不建议为单一 campus 模块引入 C ABI 层。

## 7. 落地进度对照（截至 2026-12-13）

| 能力 | 状态 | 代码位置 | 验证方式 |
|---|---|---|---|
| portal 自动探测（a41.js → domainName/端口） | ✅ | `crates/campus/src/portal.rs` | 本地 stub server 单测 |
| 强制门户识别 + 登录（4.2.2 / terminal_type=3 / MAC 可配） | ✅ | `crates/campus/src/client.rs` | stub server 单测（21 项） |
| XOR 加密登录 | ✅ | `crates/campus/src/crypto.rs` | 单测 |
| 运营商列表 isps() | ✅ | `crates/campus/src/portal.rs` | stub server（GBK hipad.js） |
| 下线 logout | ✅ | `crates/campus/src/client.rs` | stub server + 线上实跑 |
| 自助服务踢设备（`/Self`） | ⬜ 未打通 | `crates/campus/src/self_service.rs` | 两台门户的 `/Self/login/`、`/Self/dashboard/getOnlineList` 均 nginx 404（路由未部署）；eportal 的 kick 路由返回 ThinkPHP 异常页 |
| 在线终端查询（`online_list`，多 AC 合并） | ✅ | `crates/campus/src/client.rs` | 线上实跑：2026-12-13 查到两 AC 共 3 台设备 |
| CAS 登录 + RSA + 短信 MFA | ✅ | `crates/zzu-cas/src` | stub server 单测（crate 合计 80 项） |
| 校园卡余额 / 账单 / 校园码 | ✅ | `crates/zzu-cas/src/ecard.rs` | stub server（SM2/SM4 夹具） |
| 宿舍电量 / 电费充值（两阶段确认） | ✅ | `crates/zzu-cas/src/ecard.rs` | stub server + 桌面端实跑 |
| 学校收银台充值（微信/支付宝） | ✅ | `crates/zzu-cas/src/cashier.rs` | 表单解析单测 |
| 桌面端（Tauri）十二个面板 + 托盘 | ✅ | `src-tauri`、`ui` | 真机 UI Automation 冒烟 |
| CLI（status/login/logout/discover/isps/devices/ac/card/eas/mail/library/sso/watch） | ✅ | `crates/cli/src/main.rs` | 非交互路径实跑 |
| 教务 EAS（学期 / 课表 / 成绩 / 考试） | ✅ | `crates/zzu-cas/src/eas.rs` | 响应信封与解析单测（9 项） |
| 空教室（可选条件 + 分页 + 全量并发抓取） | ✅ | `crates/zzu-cas/src/classroom.rs` | 分页解析 / 座位串化 / 时钟归一等单测（6 项） |
| 培养方案（按类别并发 + 模块树） | ✅ | `crates/zzu-cas/src/plan.rs` | 模块树 / 学分 / 状态归一等单测（4 项） |
| 邮箱（Coremail JSON，未读 / 收件箱 / 网页入口 / 正文 / 附件下载 / 发信） | ✅ | `crates/zzu-cas/src/mail.rs` | 会话换票 / 信封 / 摘要 / 读信 / 附件切片解码 / 发信回执单测（12 项）；真号下载 jpg + 两个 zip 校验通过 |
| 图书馆 / 预约 / 请假等 SSO 跳转 | ✅ | `crates/zzu-cas/src/sso.rs` | 跳转地址拼装单测（4 项） |
| 图书馆借阅历史与统计（uaslib 票据 → findlib 会话） | ✅ | `crates/zzu-cas/src/library.rs` | 登录跳转 / 页面解析 / 统计单测（7 项）；真号实跑 |
| 体育场馆预约（Infoplus OIDC + GraphQL） | ✅ | `crates/zzu-cas/src/sports.rs` | OIDC 取票 / 时段校验 / 日期换算单测（3 项）；真号实跑 `venues`/`free`/`book`(dry-run)/`mine` |

#### 体育场馆（Infoplus）协议笔记

- 取票链：`cas/login?service=<yy-sys>?service=init&idToken=` → `/cas/a/login` → `yy-sys/?service=init&ticket=ST-…` → `/sso/oauth2/authorize?response_type=id_token%20token&client_id=RWrcThSSk9FKVR3ESxa6&…` → `/sso/login?x_started=true` → CAS → 回到 `authorize` → `/yy-sys/oidc-callback?…#access_token=…`，**token 在最后一条 Location 的 fragment 里**。
- GraphQL：`POST /bus/graphql/apps_yy_sys`，`Authorization: Bearer <access_token>`；场馆列表 `findResourcesAllByAccount(first,offset)`，可约校验 `checkResourceBookDateAndBookTime(resourceId,bookDate,bookStartTime,bookEndTime,checkSource:"1")`，下单 `saveAppointmentInformationAll(...)`，我的预约 `findAppointmentInformationAllForSelf`，取消 `deleteAppointmentInformation(id)`。
- 限制：`date` 必须是 UTC+8 当日 0 点的毫秒数；只能约当天整点；`findResourcesTimeSlot…` 恒空，所以空闲用逐小时校验探测。
- **风控**：CAS 对短时高频登录返回 `401 这个账户已经被锁住了。`，实测约 5–30 分钟自动解除；因此 `sports.rs` 把 access_token 落盘缓存（`~/.local/state/zzu-campus/sports_token.json`，25 分钟）并支持 `ZZU_SPORTS_TOKEN` 注入，避免每条命令重新登录。
| 桌面端空教室 / 培养方案 / 成绩单 / 邮箱 / 借阅 / 服务 / 在线设备面板 | ✅ | `src-tauri/src/app.rs`、`ui` | 编译 + `cargo check -p zzu-campus-desktop` |
| 成绩单（按学期归并 + 绩点排名） | ✅ | `crates/zzu-cas/src/transcript.rs` | 归并 / 未评教屏蔽 / 重修去重 / 排名校验单测（4 项） |
| 教务页面跳转（学业预警、学籍、校历等 10 项） | ✅ | `crates/zzu-cas/src/sso.rs` | 标识往返与地址拼装单测（2 项） |
| 课表导出日历（RRULE + EXDATE + 时区） | ✅ | `crates/zzu-cas/src/calendar.rs` | 合并 / 断周 / 折行 / 转义单测（4 项） |
| 成绩单导出（HTML 打印件 / CSV） | ✅ | `crates/zzu-cas/src/transcript.rs`、`crates/cli/src/main.rs`、`src-tauri/src/app.rs` | HTML 转义 / CSV 引号 / HTML、CSV 渲染单测（2 项） |
| 邮件发信（Coremail `mbox:compose`，纯文本 / HTML） | ✅ | `crates/zzu-cas/src/mail.rs`、`crates/cli/src/main.rs`、`src-tauri/src/app.rs` | 草稿校验 / 请求体 / 回执解析单测（4 项）；无真号验证 |
| 统一认证头像（`portrait`） | ✅ | `crates/zzu-cas/src/portrait.rs` | MIME 校验 / 空响应 / base64 往返单测（5 项） |
| 图书馆借阅（借阅历史 / 统计） | ✅ | `crates/zzu-cas/src/library.rs`、`crates/cli/src/main.rs`、`src-tauri/src/app.rs` | 票据地址拼装 / 错误码表 / 分页校验单测（3 项）；链路：CAS `idToken` → `cas/t/login?origService&origCasSecret` → `uaslib/cas/zzuCas/login` → `findlib` 会话 |

### 图书馆（uaslib + findlib）协议笔记

- `findlib.zzu.edu.cn` 是 ERSP 单页应用，登录按钮跳 `https://uaslib.zzu.edu.cn/cas/login?service=<transition?targetUrl=...>`（不带 `casSecret`）。
- uaslib 是「CAS 代理商」：`/cas/login` 是本地账号表单（`execution` + `_eventId=submit` + `username` + SM2 密文密码 + `service` + `casSecret`），`/cas/dummylogin/login` 才是统一认证入口。
- 统一认证账号在本地表单上会被拒：密码正确时返回 `errorCode=206`（登录类型不匹配），密码错误返回 `201`。**不要把 206 当密码错误。**
- 正确链路：`GET https://cas.s.zzu.edu.cn/cas/t/login?service=<enc https://uaslib.zzu.edu.cn/cas/zzuCas/login>&origService=<enc findlib transition>&origCasSecret=fagf1345hs&idToken=<CAS 令牌>` → 302 到 `uaslib/cas/zzuCas/login?ticket=ST-...` → 种下 uaslib 会话 → 302 到 `findlib/transition` → 种下 findlib 会话。
- 会话确认与数据接口：`GET /clcnsearch/primo/counters?lang=zh_CN`、`POST /clcnsearch/primo/listUserLoanhistory`（form `accountid/pageNo/pageSize/starttime/endtime`）、`POST /clcnsearch/primo/loanHistoryTime`；未登录一律 `{"code":-1,"msg":"系统异常","data":null}`。
- 错误码表（登录页 `ERROR_MESSAGES`）：201 用户名或密码错误、202 禁用、203 锁定、204 密码过期、205 内部异常、206 登录类型不匹配、208 三分钟内错误过多、209 调用学校 API 异常。

**空教室 / 培养方案 / 邮箱已落地**：三者当初被判定为「独立大模块、无账号无法验证」而搁置，2026-12 用真实账号跑通后已补齐（见 §7）。剩下的只有学业预警与学籍——教务只在单页应用里提供，`eas apps` / `eas app-url` 生成免登录入口交给浏览器。

**验证状态**：截至 2026-12-14，真实账号已跑通校园网登录 / 在线终端 / CAS 登录（含短信 MFA）/ 课表 / 成绩 / 成绩单 / 空教室 / 培养方案 / 邮箱读信与附件下载 / 图书馆借阅 / 体育场馆查询与时段校验（未真实下单）。仍未用真号验证的：电费充值（真实扣款）、`mail send` 真实投递、图书馆续借与预约。首次验证电控时优先看 `crates/zzu-cas/src/ecard.rs` 的字段映射（尤其 `energy_account` 的 `unitPrice` / `electricityBalance` 在不同房间类型下可能缺失）。


## 8. TeishuCan 应用层（2026-12-13，`66bc562`）

协议层（libzzu）在 §3–§6 已经吃透，但「应用层怎么用这些协议」是另一回事。这一节记录通读 TeishuCan 源码后的结论。

### 8.1 技术形态

- Kotlin Multiplatform + Compose Multiplatform + Miuix 界面，`commonMain` 下 152 个 Kotlin 文件，`androidApp` / `desktopApp` / `iosApp` 三个壳。
- 业务协议**不在应用里**：依赖 `com.illustar0:zzu:0.7.0`（libzzu 的 Kotlin 封装，经 C ABI 调用 Rust）。我们 vendored 的是 libzzu `v0.8.1`，比它新一个版本。
- 分层：`data/`（各业务仓库 + 快照/缓存/更新/会话）→ `domain/`（模型与纯函数）→ `ui/`（页面与 ViewModel），DI 用 Metro（`@SingleIn(AppScope::class)`）。

### 8.2 原生解析 vs 只开网页

| 能力 | TeishuCan | zzu-assistant |
|---|---|---|
| CAS 登录 / 短信 MFA / 设备信任 | 原生 | 原生 |
| 头像 | 原生（`cas.portrait()`） | 原生（`ac portrait`） |
| 课表 / 学期 | 原生 | 原生 |
| 空教室 | 原生（自定义楼栋 + 筛选 + 分页并发） | 原生（筛选 + 全量并发） |
| 校园卡余额 / 充值 | 原生 | 原生 |
| 电费（多表、层级选择、充值三态） | 原生 | 原生（单房间 + 两阶段确认） |
| 成绩 / 考试 / 成绩单 | **只开网页** | 原生解析 + 成绩单 HTML/CSV |
| 培养方案 / 学籍 / 学业预警 / 校历 / 开课 / 教室课表 | **只开网页** | 培养方案原生；其余开网页 |
| 邮箱 | 只开网页 | 原生（未读 / 列表 / 读信 / 附件 / 发信） |
| 图书馆借阅 | 只开网页 | 原生（历史 / 统计） |
| 课表导出 | 系统日历同步 | `.ics` 导出 + 系统日历同步不需要 |
| CLI / JSON / Agent 接口 | 无 | 全部子命令 `--json` |

结论：TeishuCan 是「手机端体验优先」，把难啃的解析留给网页；zzu-assistant 是「Agent 优先」，必须把数据解析成 JSON，所以成绩/考试/邮箱/借阅这些它跳过的，我们反而必须自己做。

### 8.3 值得借鉴的应用层设计

1. **桌面小组件**：今日课程、下一节课、下节课倒计时、节次条四种，`ClassWidgetRefreshReceiver` 定时刷新。
2. **上课提醒**：15/30/45/60 分钟四档，分「在路上」（15 分钟）与「即将上课」两个阶段，`AlarmManager` + 通知渠道，按 `(classId, startsAt)` 去重。
3. **系统日历幂等同步**：按学期把课程写进系统日历，用 fingerprint 判断是否需要重同步，支持整学期删除；比导出 `.ics` 再手动导入省事，但依赖平台日历权限。
4. **离线快照**：课表 / 空教室 / 校园卡 / 电量 / 头像五类快照落盘，带体积统计与一键清理，不碰登录会话。
5. **应用自更新**：GitHub Release 作为更新源，下载后校验，安装结果分成功 / 拒绝 / 未确认三态。
6. **课表伪装**（`TimetableDisguise`）：按周生成一张假课表（随机块、`******` / `▇▇▇▇▇` 打码、固定种子），用于不想被旁人看见真实课表的场景。
7. **隐私遮罩 / 深链接**：金额与学号可按设置打码；`AppDeepLink` 支持从外部跳到指定页。
8. **多电表**：楼 → 层 → 房间三级选择，可添加多块表并自定义名称，首页显示剩余电量合计。

### 8.4 协议层唯一漏掉的东西：头像

`GET https://authx-service.s.zzu.edu.cn/personal/api/v1/personal/me/portrait`，头 `X-Id-Token: <userToken>`，成功直接返回图像字节（`Content-Type: image/*`）；`404` / `204` / 空内容表示没设置头像。已移植为 `zzu_cas::Portrait` 与 `zzu-campus ac portrait`（`--out` 落盘，`--json` 只输出媒体类型与字节数）。

### 8.5 没有照搬的部分

小组件、上课提醒、系统日历同步、自更新、课表伪装都属于「手机/桌面客户端产品层」，依赖各平台通知、日历、安装器权限；zzu-assistant 的桌面端是 Tauri，手机端尚未开工，这些等手机端立项时再按平台能力重做，协议侧不需要新接口。


## 9. 应用层深挖（2026-12-13 第二轮）

§8 只到「有什么功能」。这一节看**怎么组织这些功能**，因为那才是我们缺的：`commonMain` 152 个文件里，`ui/` 78 个、`data/` 25 个、`domain/` 22 个、`concurrency/` 5 个、`platform/` 12 个、`reminder/` 4 个、`widget/` 2 个；`commonTest` 55 个测试文件。

### 9.1 会话与失败模型

- `data/ZzuSession.kt` 把登录状态做成 `sealed interface SessionState`（`SignedOut` / `Restoring` / `SignedIn` / `RestoringFailed`），`clients: ZzuClients?` 由状态自己持有——没有登录就没有客户端，避免「拿着空令牌发请求」。
- 失败按**场景**归因：`enum class CampusFeature { Account, Profile, Timetable, Classrooms, CampusCard, Electricity, Services }`，`CampusRequestException(feature, reason, cause)` 把「哪个功能失败」和「校园服务原话」一起带出来，界面只显示 `reason`。
- 失败按**可恢复性**分级（`campusFailureSeverity`）：`Transport/Timeout/Http/Remote/NotFound` 与 `Authentication`（`UNKNOWN` 除外）、登录步骤里的 `InvalidInput` 记 `Warn`；`Decode/Crypto/Runtime/Panic/UnknownMethod` 与登录之外的 `InvalidInput` 记 `Error` 并单独上报。判据是「重试或改输入能不能恢复」。
- 每次调用包一层 `logged("CAS login") { ... }`，日志里只有 `Started` 没有 `Finished` 就是卡在那一步——排查线上卡死很实用。

### 9.2 三个刷新原语

| 类 | 作用 | 关键点 |
|---|---|---|
| `RefreshTracker` | 单个数据源「正在刷新」 | 用**活跃计数**而不是布尔，重叠的自动刷新与手动刷新都结束才回 false |
| `RefreshQueue` | 刷新期间到达的请求合并成结束后再跑一次 | `Channel(CONFLATED)`，支付后的刷新能补一次新查询 |
| `PendingFailure` | 最近一次等待提示的失败 | 用状态保存而非事件：界面不在前台时发生的失败，回前台再提示；`acknowledge` 只清同一条 |

`refreshAll` 用 `supervisorScope` 同时跑多个刷新、互不影响，全部结束后抛第一个失败——这比 `try_join!` 更接近「首页五块数据各自独立」的真实需求。

### 9.3 偏好面（`AppPreferences`）

15 个字段，分四组：启动页（`StartDestination`）、外链方式（应用内 Custom Tabs / 系统浏览器）、诊断（崩溃上报、文件日志）、教室楼栋顺序与隐藏、更新（自动检查、角标、GitHub 通道 `Official/Proxy7ed/Custom`）、隐私（`PrivacyMask`、头像打码、课表随机化种子）。

值得抄的两条：**楼栋顺序 + 隐藏**（`classroomBuildingOrder` / `hiddenClassroomBuildingIds`）和**外链通道可配**（GitHub 直连/代理/自定义，但检查更新始终直连以保 SHA-256 可信）。

### 9.4 日历同步的内容指纹

`calendarSyncFingerprint(termId, lessons, reminderMinutes)` 用 FNV-1a 64 位哈希（`0xcbf29ce484222325` / `1099511628211`）算一次同步的指纹，存进 `TimetableExportSettings.syncedTermFingerprints`。下次同步时指纹相同就跳过，不同才重写——比我们「整学期删了重建」省事，也不会在用户手动改过日历后误删。

### 9.5 导出偏好

`TimetableExportReminder { None, 10, 15, 30 }` + `onlyPinned`（只导出置顶课程）+ 自定义日历名/颜色。我们只导 `.ics`，所以只取了前两项里对 `.ics` 有意义的部分。

### 9.6 国际化

`AppLanguage { System, English, Chinese }`，用 `languageTag` 空串表示跟随系统，`fromLanguageTags` 只看主语言子标签（`zh-Hans-CN` → `zh`）。资源按 Compose 的 `stringResource` 组织。我们目前是纯中文硬编码，桌面端要国际化得先抽一层文案表——这是产品层欠账，不是协议层。

### 9.7 发布与更新

- 版本号在 `gradle.properties`，`ReleaseNotes.kt` 在应用内展示更新说明。
- 自更新走 GitHub Release：`GithubReleaseSource` 拉 `releases/latest`，`GithubPackageUpdateEngine` 下载并校验 SHA-256，安装结果三态 `Succeeded / Rejected / Unconfirmed`。
- CI 用 GitHub Actions 出 Android APK/AAB、桌面 MSI/DMG、iOS 归档，签名材料走 secrets。

### 9.8 本轮采纳的东西

只取了一条，因为它对 `.ics` 直接有效：**课前提醒**。

```sh
zzu-campus eas ics --account <账号> --output timetable.ics --reminder 15 --calendar-name 我的课表
```

`IcsOptions { calendar_name, reminder_minutes }`，每个 `VEVENT` 里写 `BEGIN:VALARM / ACTION:DISPLAY / DESCRIPTION:<课程名> / TRIGGER:-PT15M / END:VALARM`；`reminder_minutes` 为 `None` 或 `0` 时不写；`calendar_name` 为空白时回退学期名。新增 2 个单测（写提醒 + 空白回退），zzu-cas 87 项。

其余（刷新原语、失败分级、指纹同步、偏好面、国际化）都属于客户端产品层，等桌面端把「五块数据各自刷新」的需求做实了再按需移植；协议侧没有对应改动。

## 10. 选课子系统（course-selection，2026-12-14 实测）

选课**不在** `eams-micro-server` 里，是独立的 Supwisdom 学生端 SPA，须单独走一条登录链。

```text
CAS(idToken) → https://jwxt.zzu.edu.cn/student/sso/login
             → /student/for-std/course-select（内联 var url='.../?token=JWT'）
             → https://jwxt.zzu.edu.cn/course-selection-api
```

- 学生端 SPA 是 EAMS `5.5.11.X`（Vue + Thymeleaf）；直接 `POST /student/login` 会被拒（`请通过统一身份认证门户登录`），必须用 service=`/student/sso/login` 的 CAS 跳转。
- 鉴权：`Authorization: <JWT>`（无 `Bearer`）。JWT 只含 `iss=supwisdom`、`exp`、`username=学号`。
- 学生内部 id ≠ CAS accountId：`GET /api/v1/student/course-select/multiple-students` → `data[{id:465580, code:"学号"}]`；用错 id 会 `UnauthorizedDataAccessException: 选课学生和登录用户不符`。
- 端点（`S=/api/v1/student/course-select`）：`getCurrentDateTime`、`open-turns/{studentId}`、`query-condition/{turnId}`、`{studentId}/turn/{turnId}/select`、`major-plan/{turnId}/{studentId}`、`{studentId}/program-completion`、`selected-lessons/{turnId}/{studentId}`、`repaired-courses/{turnId}/{studentId}`、`addable-course-packs/{turnId}`、`status/{turnId}/{studentId}`、`unsigned-courses/{studentId}/{semesterId}`、`simplest-lessons/{turnId}`、`timetable-layout/{turnId}`、`std-count?lessonIds=`；写路径 `POST add-predicate` → `GET predicate-response/{studentId}/{requestId}`（PENDING 轮询）→ `POST add-request` → `GET add-drop-response/{studentId}/{requestId}`，退课同构（`drop-predicate`/`drop-request`）。
- 响应信封 `{result:0, message, data}`。
- **验证状态**：2026-12-14 用真号跑通「CAS→学生端→JWT→学生 id→服务器时间」，`open-turns` 返回空（非选课期）；写路径只能按 SPA 反推字段实现，需在窗口期实测。
- 实现：`crates/zzu-cas/src/elect.rs`（`EasClient::{elect_probe, elect_rounds, elect_courses, elect_mine, elect_take, elect_drop}`）；CLI `eas elect {probe,rounds,courses,mine,take,drop,grab}`。

## 11. 图书馆座位预约（2026-12-14 实测）

- 站点：`http://order.lib.zzu.edu.cn`（图书馆空间预约，H5 前端 `h5/index.html#/...`，接口前缀 `/v4/`）。
- **加密**：请求体 `{"aesjson": <base64>}`（`/v4/login/user` 例外，明文 `{"cas": code}`）；响应 `data` 字段可能是 base64 密文。算法 AES-128-CBC / PKCS7，IV `ZZWBKJ_ZHIHUAWEI`，key = `YYYYMMDD` + 其反串（当天日期，18 位中取 16 字节）。
- **登录链**（必须手工维护 cookie，否则死循环 302）：
  1. `GET /v4/login/cas` → 302 `https://cas.s.zzu.edu.cn/cas/a/login?service=http%3A%2F%2Forder.lib.zzu.edu.cn%2Fv4%2Flogin%2Fcas`，带 `Cookie: X-Id-Token=<CAS token>` + `X-Id-Token`，并记下 `Set-Cookie: PHPSESSID`；
  2. CAS 回跳 `.../v4/login/cas` → 302 `http://order.lib.zzu.edu.cn/h5/index.html#/cas/?cas=<32hex>`；
  3. `POST /v4/login/user {"cas": code}` → 顶层 `member.token` 即站点令牌（`member` 缺失说明 code 已用过或已过期）。
- 之后所有请求带 `Authorization: bearer<token>`（无空格）、`X-Requested-With: XMLHttpRequest`。
- 端点（均已实测）：
  - `POST /v4/index/peizhi` → 配置（`login:4`、`cas_url`、`change_seat` 等），AES 密文；
  - `POST /v4/space/premises` / `areas` / `list`（座位表）/ `slots`（时段）；
  - `POST /v4/member/collect`：`type=1` 是**收藏**（`space_id/space_name/area_id/segment`，无预约 id），`type=2` 空，`type=3` 报 201；
  - `POST /v4/member/collecttime`：可约日期与时段；
  - `POST /v4/space/submit {"space_id","segment","day"}`：下单，成功返回 `code 0`；
  - `POST /v4/space/cancel {"id": <预约 id>}`：取消。
- **未解**：「我的已约座位」列表端点未找到（`collect` 只回收藏，`/v4/space/appointment` 等 12 条猜测路径全是 SPA 200 空体）；H5 的已约卡片由前端状态渲染，取消需要该 id。当前实现以「下单返回」与 H5 页面为准。
- 规则：预约后须当日 08:00 前入馆签到，否则记违约；`space_id` 是座位主键（如 5071），`space_name` 是房间内编号（如 `002`）。
- 实现：`crates/zzu-cas/src/seat.rs`（`SeatClient`：`premises/areas/slots/seats/favorites/book/cancel`）；CLI `seat {premises,areas,slots,seats,bookings,book,cancel}`；MCP 7 个 `zzu_seat_*` 工具（写操作需 `confirm=true`）。
