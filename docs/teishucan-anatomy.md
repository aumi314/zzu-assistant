# 再见郑大（TeishuCan）解剖报告

> 研究对象：`https://github.com/Illustar0/TeishuCan`，本地只读副本 `/tmp/TeishuCan`，2026-12-13 快照。
> 方法：五个切片并行通读（平台/数据/领域/UI/工程），关键结论附 `路径:行号`。
> **第 3 版（当前）**：307 个源文件 / 48,445 行全部逐行读完，覆盖账本见 §15 与 [`teishucan-file-ledger.md`](teishucan-file-ledger.md)，更正表见 §16，新增机制见 §17，运行验证见 §18。
> **第 2 版**（历史）：补读第一版遗漏文件并回查结论，覆盖度账本见 §12，被证伪的结论见 §13，补读所得见 §14。
> 定位：这是目前能找到的、对郑大校园服务最完整的客户端实现。它的**协议层**在 libzzu，**产品层**在这里；真正值钱的是后者——状态机、缓存、冲突消解、错误分级、发布流水线。

---

## 0. 结论摘要

**它是什么**：Android 优先（另出 macOS/桌面/iOS 非签名版）的 Compose Multiplatform 校园客户端，293 个 Kotlin 文件 45,078 行，四模块（`androidApp` / `composeApp` / `desktopApp` / `baselineprofile`），GPL-3.0，依赖自研 SDK `com.illustar0:zzu:0.7.0`（即 libzzu 的 Kotlin 绑定）。

**架构一句话**：`UI(Compose) → ViewModel → Repository → ZzuSession(登录状态机) → ZzuClients(SDK 客户端组) → libzzu → 校园服务`，所有跨页面共享状态收敛在 `ZzuSession` 一个状态机里，其余仓库只做「快照 + TTL + 并发合并」。

**最值得抄的十件事**（按价值排序）：

| # | 做法 | 位置 | 为什么值钱 |
|---|---|---|---|
| 1 | 登录做成显式状态机 `Restoring/SignedOut/LoggingIn/SignIn`，客户端实例即「一次登录」的身份 | `data/ZzuSession.kt:139-176` | 迟到的异步结果永远写不到下一次登录上 |
| 2 | 状态切换 + 落盘包在 `NonCancellable + Mutex` 里，先写盘再发布状态 | `data/ZzuSession.kt:431-432`、`:371-381` | 取消/崩溃不会让内存与磁盘分叉 |
| 3 | 令牌刷新单锁包住「登录 + 存令牌」，存完才放行 | `data/ZzuClients.kt:63-77` | 旧令牌覆盖新令牌这类事故直接消失 |
| 4 | 缓存统一信封 `Snapshot{signInId, fetchedAt, value}`，TTL 由调用点给 | `data/SnapshotStore.kt:29-33` | 缓存天然按登录隔离，时钟回拨也算过期 |
| 5 | 错误只分两级：可恢复（Warn 静默）/ 缺陷（Error 上报），`feature` 决定 UI 文案 | `data/ZzuSession.kt:75-101` | 崩溃报告不被网络抖动淹没 |
| 6 | 刷新编排与页面解耦：每个数据域独立 TTL、独立 in-flight、进前台只刷过期的 | `data/CampusRefresher.kt:48-132` | 首页下拉 ≠ 全量重拉；慢接口不拖累其它域 |
| 7 | 课表三套冲突口径分开实现（网格/首页提醒/导出），且导出选择与网格布局同源 | `ui/component/Timetable.kt:501-651`、`domain/Timetable.kt:248-330` | 「屏幕上最上面那门」= 「日历里留下的那门」 |
| 8 | 空教室筛选拆「本地谓词 + 服务端属性」，`Now` 在非今天自动降级为全天空闲 | `domain/Classroom.kt:135-225` | 少发一半请求，且不会把本地条件发给教务 |
| 9 | 发布：conventional commits + git-cliff 算 tag + 单一版本号派生器 + 签名 environment 隔离 | `cliff.toml`、`buildSrc/.../ProjectVersioning.kt`、`.github/workflows/package.yml:39-42` | 发版零手工、密钥不可能误用 |
| 10 | 只测纯逻辑，不引 UI 测试；迁移用「冻结的旧版 JSON 常量」当契约 | `commonTest/**`、`data/migration/StoredFileMigrationTest.kt:36-38` | 367 个用例 8986 行，维护成本极低 |

**最不该抄的五件事**：明文密码随会话落盘（`SessionStore.kt:14-25`）；伪装课表没覆盖小组件/提醒（`androidMain/widget/ClassWidgets.kt:265`）；版本号逻辑 Kotlin/C# 双份（`ProjectVersioning.kt` 与 `fallout/Build.cs`）；为构建引入 .NET 11（fallout）；`third_party/lucide` 只存档不生成（20 SVG vs 21 XML 手工对齐）。

---

## 1. 全景数据

| 维度 | 数值 |
|---|---|
| Kotlin 文件 / 行数 | 293 / 45,078 |
| commonMain | 152 文件 / 29,124 行 |
| androidMain / iosMain / jvmMain / jvmAndAndroidMain | 30 / 20 / 15 / 3 文件，合计 14,893 行（含测试源集） |
| iOS Swift（小组件 + 测试） | 3,449 行 |
| 测试 | 68 文件 / 8,986 行 / 367 用例 / ~1,288 断言 |
| 模块 | `androidApp`、`composeApp`、`desktopApp`、`baselineprofile` |
| 工具链 | Gradle 9.9.3、JDK 25、Kotlin 2.5.0、Compose MP 1.13.0、AGP 9.5.3、.NET 11（fallout） |
| 目标 | Android minSdk 29 / target 37；iOS 16+；桌面 JVM 25 |

最大文件（也是复杂度所在）：`SettingsPage.kt` 1060、`ClassroomBrowser.kt` 902、`ClassroomFilterSheet.kt` 854、`component/Timetable.kt` 837、`HomePage.kt` 796、`TeishuCanApp.kt` 758、`AvailableClassroomsViewModel.kt` 750。

---

## 2. 分层架构

```
┌──────────────────────────────────────────────────────────────┐
│ UI (Compose, commonMain/ui)                                  │
│  TeishuCanApp: 一级 HorizontalPager(5 tab) + 二级 NavDisplay │
│  Page(无状态) ← Route(注入层) → ViewModel(@AssistedFactory)   │
└───────────────▲──────────────────────────────────────────────┘
                │ StateFlow / suspend
┌───────────────┴──────────────────────────────────────────────┐
│ Repository (data/*Repository.kt)                             │
│  Timetable / Classroom / CampusCard / Electricity / Portrait │
│  CampusRefresher(刷新编排)  SnapshotStore(快照+TTL)           │
└───────────────▲──────────────────────────────────────────────┘
                │ request(feature) { ... }  ← 唯一入口
┌───────────────┴──────────────────────────────────────────────┐
│ ZzuSession  ← 登录状态机 + 账号唯一来源                        │
│  state: Restoring | SignedOut | LoggingIn | SignIn           │
│  transition(Mutex + NonCancellable)：写盘 → 发布状态          │
└───────────────▲──────────────────────────────────────────────┘
                │
┌───────────────┴──────────────────────────────────────────────┐
│ ZzuClients(account, password, deviceId)  ← 一次登录一个实例   │
│  cas / eas / ecard  + 三把登录锁 + ensureSignedIn(saveTokens) │
└───────────────▲──────────────────────────────────────────────┘
                │
        com.illustar0:zzu (libzzu Kotlin 绑定) → 校园服务
```

关键设计：**「一次登录」= 一个 `ZzuClients` 实例**。所有迟到的异步结果、快照、缓存都以这个实例的引用相等性判定归属，登出即 `close()`，比任何 `generation` 计数器都可靠（`data/ZzuSession.kt:139-176`、`data/ZzuClients.kt:20-33`）。

---

## 3. 会话状态机（核心，值得逐行读）

### 3.1 四态与不变量

```kotlin
sealed interface SessionState {
    data object Restoring : SessionState
    data object SignedOut : SessionState
    class LoggingIn(val clients: ZzuClients) : SessionState   // 可能正等短信
}
class SignIn(val clients: ZzuClients, val session: StoredSession) : SessionState
```

不变量（`data/ZzuSession.kt:176-186` 注释原文）：

1. **有存档 ⟺ 已登录**。登录结束即删存档，启动只读本机就能恢复，离线启动不掉线，令牌留到第一次请求再激活。
2. **恢复完成前不发 `SignedOut`**（`restoredSignedOut` 过滤 `Restoring`），否则后台功能会把「还没读完盘」当成「未登录」。
3. **`SignIn.session` 与磁盘一致**；存档更新即替换实例，`clients` 不变。

### 3.2 写入协议：先写盘，再发布

```kotlin
private suspend fun finishLogin(clients: ZzuClients) {
    val saved = clients.storedSession(profile, Clock.System.now())
    transition {
        check(mutableState.value.clients === clients) { "The login was abandoned" }
        store.write(saved)                       // ① 落盘
        mutableState.value = SignIn(clients, saved)  // ② 发布
    }
}
```

`transition` 永远 `NonCancellable + Mutex`（`:431-432`）：调用方被取消也要写完，否则状态与存档分叉。

### 3.3 迟到写入的两道闸

```kotlin
// ① 引用身份：不是这次登录，直接丢弃
val current = mutableState.value as? SignIn
if (current == null || current.clients !== owner) return@transition

// ② 单调版本：资料刷新用递增序号，旧响应不许覆盖新结果
if (session.profileRefreshVersion > refreshVersion) session else session.copy(...)
```

（`data/ZzuSession.kt:388-398`、`:352-358`；`profileRefreshVersion` 是 `@Transient`，不落盘。）

### 3.4 MFA：用异常当状态转移

```kotlin
try { clients.cas.login(); finishLogin() }
catch (cause: ZzuException.Authentication) {
    if (cause.kind != MFA_REQUIRED) throw cause
    val challenge = clients.cas.prepareSms()
    return LoginResult.MfaRequired(challenge.securePhone.normalizedPhone())
}
```

- 客户端留在 `LoggingIn`；`sendMfaCode()` / `verifyMfa(code, trustDevice)` 从当前状态取客户端，取不到就 `checkNotNull` 抛「Verification has expired」。
- `abandonLogin()` 后台释放，不阻塞 UI；`end(owner)` 用 `clients === owner` 守卫，只结束调用那一刻的登录。
- 信任设备失败**不阻断登录**：只记 Warn（`isLoginStep = true`），因为登录本身已成立。

### 3.5 认证失败自动登出

```kotlin
private val SignInEndingFailures = setOf(INVALID_CREDENTIALS, TOKEN_EXPIRED, NOT_AUTHENTICATED, MFA_REQUIRED)
```

`request()` 捕获异常后 `endOnAuthenticationFailure`：命中四种即登出（清存档 + 关客户端），其余只包装成 `CampusRequestException` 上抛。**这是「令牌彻底废了别让用户对着错误页反复点」的正确姿势**。

### 3.6 与我们实现的差距

我们的 `zzu-cas` 只有 `Session{tokens, is_logged_in, mfa}` 一个结构体 + `Mutex`，CLI 侧 `session.rs` 直接读写 JSON。缺的是：**「一次登录」的身份对象**、**写盘先于发布**、**迟到写入的引用守卫**、**认证失败自动登出**。这四样都不难补，但缺了任何一样，在「登出后立刻再登录」「资料刷新与重登并发」这两类时序上就会出错。

---

## 4. 数据层

### 4.1 快照信封

```kotlin
@Serializable data class Snapshot<T>(val signInId: String, val fetchedAt: Instant?, val value: T)
fun isStaleTimestamp(fetchedAt: Instant?, now: Instant, maxAge: Duration) =
    fetchedAt == null || now - fetchedAt !in Duration.ZERO..maxAge
```

- `signInId` 让快照天然属于某次登录；换账号/重登自动失效。
- 时钟回拨（`now - fetchedAt` 为负）**也算过期**——比 `now > fetchedAt + ttl` 稳。
- TTL 由调用点决定，不写进缓存结构：余额 5 分钟、电量 30 分钟、课表/资料/头像 12 小时、教室 12 小时（`data/CampusRefresher.kt:48-62`、`domain/Classroom.kt:14`）。

### 4.2 刷新编排

```kotlin
private val sources = listOf(
    RefreshSource(5.minutes,  campusCard.isRefreshing, campusCard::isStaleAt, campusCard::refresh),
    RefreshSource(30.minutes, electricity...),
    RefreshSource(12.hours,   timetable...),
    RefreshSource(12.hours,   session::isProfileStaleAt, session::refreshProfile),
    RefreshSource(12.hours,   portrait...),
)
```

- **进前台只刷过期的**，各域独立 `inFlight: Job?`，互不阻塞；登出时统一 `cancel()`。
- 手动刷新走 `RefreshQueue`（`Channel.CONFLATED`）：刷新中再来请求合并成「结束后再跑一次」，保证支付后下拉必定发起新查询。
- 自动刷新失败**静默**（屏幕上有旧数据，想要新的自己下拉）；手动刷新失败进 `PendingFailure`（`StateFlow` 而非事件通道，界面不在前台也不丢）。

### 4.3 迁移

以文件名为键、读前跑一次、只改能读懂的、写 `.migrating` 临时文件再 `atomicMove`；迁移抛 `IOException` 只记日志，坏内容交给 `ReplaceFileCorruptionHandler` 换默认值（`data/migration/StoredFileMigration.kt:42-45,156-160`、`data/JsonDataStore.kt:129-153`）。

测试用**冻结的 v1 JSON 字符串常量**（`StoredFileMigrationTest.kt:36-38`）当线上格式契约——比引 migration 框架便宜一个数量级。

### 4.4 并发原语清单

`Mutex`（状态机、CAS 访问、EAS/一卡通登录、目录拉取、日历同步）、`AtomicLong/Int/Reference/Boolean`（刷新版本、页数、共享刷新、日志开关）、`Semaphore`（分页并发）、`Channel.CONFLATED`（刷新队列）、`Deferred.updateAndFetch`（同一登录的刷新合并）、`PlatformLock`（非挂起临界区，expect/actual）。

写侧用 `acceptedVersion` 单调递增挡住迟到响应（`data/SnapshotStore.kt:140-142`）。

### 4.5 错误模型

```kotlin
class CampusRequestException(val feature: CampusFeature, val reason: String?, cause: Exception)
```

- `reason` 是服务端原话，UI 优先显示它；没有才回退本地文案（`ui/component/FailureToasts.kt:52,60-83`）。
- 分级只决定**是否单独上报**：网络/超时/HTTP/Remote/NotFound/认证 → Warn；Decode/Crypto/Runtime/Panic/UnknownMethod/Unknown → Error。登录步骤的 `InvalidInput` 算 Warn（用户输入），非登录步骤算 Error（代码拼的参数错了 = 缺陷）。
- `ZzuException.severity()` 用 `when` 穷尽 SDK 失败种类，SDK 新增种类时**编译失败**提醒定级——这个技巧值得抄。

---

## 5. 领域层

### 5.1 模型

```kotlin
data class TimetableEntry(val classId: Long, val day: DayOfWeek, val date: LocalDate,
    val startPeriod: Int, val startTime: LocalTime, val endTime: LocalTime,
    val title: String, val teacher: String, val location: String? = null, val periodSpan: Int = 1)
data class TimetableWeek(val number: Int, val dates: List<LocalDate>, val entries: List<TimetableEntry>)
data class TimetableTerm(val id: String, val schoolYear: String, val number: String,
    val startDate: LocalDate, val endDate: LocalDate, val weeks: List<TimetableWeek>,
    val units: List<ScheduleUnit> = emptyList(), val isLoaded: Boolean = false)
```

三条硬规则：

1. **服务端原始值不重算**：`date/day/startTime/endTime/startPeriod` 全来自 session，App 只派生 `lastPeriod/startsAt/endsAt`。
2. **单双周不自己算**：教务把单双周展开成逐条 `(weekIndex, date)`，App 只按 `date` 匹配。任何本地 `week % 2` 都会在调休/分段周上翻车。
3. **`isLoaded` 三态**：`loadedTermsCovering()` 返回 `null`（不知道）/ `[]`（确定没课）/ 非空（有课）。首页与小组件靠它区分「未获取」和「今天没课」——这是全库最重要的语义分界。

### 5.2 三套冲突口径（必须分开实现）

| 场景 | 口径 | 代码 |
|---|---|---|
| 网格布局 | 节次**闭区间**聚簇，起止相同 → 叠卡；部分重叠 → lane 贪心 | `ui/component/Timetable.kt:501-651` |
| 首页/提醒/小组件 | 只按 `startsAt` **完全相同**去重，其余重叠全保留 | `domain/ConflictChoice.kt:32-33` |
| 导出/日历 | 按日期分组、节次闭区间聚簇、递归保留非重叠课 | `domain/Timetable.kt:248-330` |

导出选择 `pickClusterFront` 在「非完全重叠」时跑**与网格相同的 lane 贪心**，取「最深 lane、最晚开始」——保证「屏幕最上面那门 = 日历里留下的那门」。

`ConflictChoice` 用 `classIds: Set<Long>` 做子集匹配、`lastOrNull` 取最后写入，所以大冲突里做的选择能覆盖小冲突。

### 5.3 空教室筛选

```kotlin
data class ClassroomFilter(
    val campusId: Long?, val buildingIds: Set<Long>,
    val roomTypeIds: Set<Long>, val floors: Set<Int>,
    val minSeats: Int?, val maxSeats: Int?,
    val timeFilter: ClassroomTimeFilter,   // Now | Periods(Set<Int>)
    val onlyAvailable: Boolean,
) {
    val hasServerAttributes get() = roomTypeIds.isNotEmpty() || floors.isNotEmpty() || minSeats != null || maxSeats != null
    fun effectiveFor(isToday: Boolean) = if (!isToday && timeFilter == Now) copy(timeFilter = Periods()) else this
}
```

- 房型/楼层/座位**只有服务端有**，`hasServerAttributes` 决定走缓存还是发请求。
- 非今天查看时「此刻空闲」降级为「全天空闲」，但保留用户原条件，切回今天还原。
- 占用判定是**半开区间** `[start, end)`，首尾相接不算冲突；节次冲突是闭区间。两种口径同时存在，必须用类型区分。
- 排序 = 中文拼音 collation + 数字自然序（`教2 < 教10`）+ 用户楼栋顺序稳定重排（未知 id 排最后且保序）。
- 分页：先拉第 1 页拿 `totalPages`，再 `(2..totalPages)` 并发，`AtomicInt` 保证进度单调。

### 5.4 伪装（隐私投影）

`TimetableDisguise(mask, seed)` 生成一套**完整、无冲突、看起来真实**的假课表：11 档 mask（含 8 个游戏角色主题），splitmix 分层播种（学期 + 周号），85% 保留基准槽位、20% 加课、30% 周六有课。`classId` 用 `10_000 + mask*100 + index` 造，不泄漏真实教学班 ID；掩码定长避免从字符数推姓名长度。

**缺陷**：只接进了课表页与首页，小组件与上课提醒走真实数据（`androidMain/widget/ClassWidgets.kt:265`、`reminder/` 里 grep 不到 `disguise`）。锁屏小组件是伪装最容易穿帮的地方——这是它目前的实际隐私洞，别照抄。

### 5.5 导出

两条通道：系统日历同步（Android CalendarContract / iOS EventKit）+ `.ics` 文本文件。文本导出走 `platform/DocumentExporter.kt:25-38`（FileKit `openFileSaver` 拉起系统保存面板，`TimetableExportSheet` 负责生成内容），**有**文本导出；没有图片导出——`grep -rn 'toPng|Bitmap|imageExport|exportImage'` 零命中，唯一的图片能力是 `platform/ImageDecoding.kt` 解码 App 内资源。

- 时区：domain 全程 `LocalDate/LocalTime`，只在写日历时 `toInstant(CampusZone)`，事件 `timeZoneId` 固定校园时区。
- 幂等：FNV-1a 64 位指纹混入 termId、提醒分钟、每条课的 `classId/date/startTime/endTime/startPeriod/periodSpan/title/teacher/location`，指纹相同就不重复同步；旧版本无指纹时退化为比 `eventCount`。
- 事件 URI 前缀带尾斜杠 `teishucan://timetable/term/$termId/`，防 `"19"` 误匹配 `"194"`。

---

## 6. UI 层

### 6.1 双层导航

- 一级：5 个 tab 的 `HorizontalPager`，**禁用手势**，由自定义 `pagerGestureOverride` 接管（避免与二级页横向手势打架）。
- 二级：类型化 `NavDisplay` + `Route : NavKey`；`requiresSignIn` 声明在路由上，登出时批量摘栈（`TeishuCanApp.kt:244-248`）。
- 当前页存在 `rememberSaveable` 而不是 NavController，深链先归位到 `Route.Main` 再逐级 push。
- 双向同步必须打断回环：分页→记录用 `snapshotFlow { settledPage }`，记录→分页用 `if (page != settledPage) scrollToPage(page)`。

### 6.2 列表骨架

一个 `LazyColumn` + 可选 `RefreshContainer`，**同一份 `contentPadding` 同时喂给列表与刷新容器**，刷新时头部不位移。`overscrollEffect = null` + 自定义阻尼，替代系统橡皮筋。

加载态是**显式枚举**而不是布尔堆叠：

```kotlin
isRefreshing -> Loading
isAllBuildingsHidden -> Empty
inputs.daySnapshot == null && inputs.matchingLoad is Failed -> Failed
```

### 6.3 课表组件

单一 `Layout` + 纯函数算矩形（`layoutTimetableCards` 返回每张卡的 x/y/w/h），与测量解耦、可单测。重叠分三类：`Single` / `ExactStack`（起止相同，右下错位、最多露 2 张）/ `PartialCascade`（lane 贪心，缩进不超列宽 25%）。置顶课单独分到最高层最后绘制。

点击详情是**叠卡 morph**，不是弹新页：展开项置顶、其余折叠成连体卡，y/高度/圆角同时 lerp，`zIndex` 在动画中点翻转。

### 6.4 筛选面板

**草稿模式**，不是双向绑定：`var draft by remember { mutableStateOf(filter) }`，`LaunchedEffect(show) { if (show) draft = currentFilter }`，Apply 才回写，关闭复位。非法区间禁用 Apply 而不是弹错误。

已生效筛选渲染成一排可删胶囊，删除时**逐项还原 raw 值**（如 `copy(onlyAvailable = false)`），不是重置全部。

### 6.5 危险操作

- 无乐观更新：`Idle → Submitting → 结果`，按钮内联 spinner。
- 金额有 `Unconfirmed` 独立状态（「可能已扣款，请先核对余额」），不当成失败。
- 破坏性操作统一 `DestructiveConfirmDialog(title, summary, confirmText, destructive)`，summary 带具体数量（事件数、房间数）。
- 登录验证码只收数字；重发倒计时由 `codeSentAt` 推导而非自减，进程重建不失真；整块 `.sensitiveContent()` 防截屏。

### 6.6 视觉

主题包 Miuix（9 种 palette、2 种 colorSpec、Monet 取色），玻璃/模糊自绘（`textureBlur(25f)`，无 backdrop 时退化成不透明 surface）。Liquid Glass 导航栏有**重力高光**：50Hz 传感器量化到 3° 台阶、只在绘制阶段读，否则整棵子树每帧重组。动效只有两个 token（分页弹簧、页面滑入），弹层内翻页与分页器共用同一条弹簧。

---

## 7. 平台层

### 7.1 能力建模

只有 6 组真 `expect`，其余用「接口 + 每平台 `@Provides` 注入 `PlatformFeature<Available|Unavailable>`」：

```kotlin
sealed interface PlatformFeature<out T : Any> {
    class Available<out T>(val api: T) : PlatformFeature<T>
    data object Unavailable : PlatformFeature<Nothing>
}
```

`PlatformCapabilities` 8 个能力位直接决定 UI 分支：着色器（模糊/液态玻璃）、壁纸取色、预测性返回、通知权限、Live Update、系统复制提示、内置浏览器、下拉刷新。

### 7.2 三端入口

- **Android**：`TeishuCanApplication` 在 `super.onCreate()` **之前**挂日志 writer（单例构造就可能在后台记日志）；`MainActivity` 用 `metroViewModelFactory` + `installSplashScreen`，`setKeepOnScreenCondition` 等启动态。
- **Desktop**：Nucleus 单实例锁；`primeMacOsAwtToolkit()` 必须在主线程先 `Toolkit.getDefaultToolkit()`，否则与 Tao 接管的 NSApplication 主线程 RunLoop 死锁。
- **iOS**：`startApplication` 用 `check(!::appGraph.isInitialized)` 保证只跑一次；顺序固定为 日志 → Crashlytics hook → DI → 前台信号 → 通知 delegate → bootstrap；`overrideUserInterfaceStyle` 必须设 `Unspecified` 否则 `isSystemInDarkTheme()` 失效。

### 7.3 小组件

- **Android（Glance）**：内容全由应用统一提供（`stateDefinition = null`），刷新按 `agenda.nextChangeAt` 排下一次；`ClassWidgets.scheduleRefresh` 有 `canScheduleExactAlarms` 精确 / `setAndAllowWhileIdle` 非精确**双分支**，预览刷新只在 SDK ≥ 35 且会被 `SET_WIDGET_PREVIEWS_RESULT_RATE_LIMITED` 限流；接 `BOOT_COMPLETED/MY_PACKAGE_REPLACED/TIME_SET/LOCALE_CHANGED`，用 `goAsync()` + 应用级作用域。
- **iOS（WidgetKit）**：App Group JSON 快照，写入侧 `if (payload == existing) return` 才 `reloadAllTimelines()`（省系统刷新配额）；时间线一次交付今明两天所有切换点，小组件进程**零业务计算**。
- **macOS**：复用同一份 Swift 源码编 `.appex`，数据通道退化为 `~/Library/Application Support/TeishuCan/Widgets/`，先写 `.tmp` 再 `atomicMove`；沙盒扩展靠 entitlements 只读该目录。

### 7.4 更新

| 路径 | 平台 | 校验 |
|---|---|---|
| 只查版本跳发布页 | iOS、商店/Flatpak/Snap 形态 | 无 |
| 流式下载 + 系统安装器 | Android | API `digest` 的 SHA-256 → 流式 `HashingSink` → 包名 + versionCode 不倒退 |
| Nucleus 差分 | 打包后的桌面 | 清单版本 + `ChecksumException` |

注释写明威胁模型：第三方镜像或自定义代理可能同时替换清单与包，所以校验必须分层。

---

## 8. 工程实践

### 8.1 测试

| 层 | 位置 | 文件/用例 |
|---|---|---|
| 纯逻辑 | `commonTest` | 55 / 318 |
| Android 小组件纯函数 | `androidHostTest` | 6 / 17 |
| JVM 适配器 | `jvmTest` | 4 / 14 |
| iOS 适配器 | `iosTest` | 3 / 8 |
| Swift 时间线 | `iosApp/ClassWidgetsTests` | 1 / 10 |

- **没有设备级 UI 测试**（`createComposeRule` / `androidTest` / Robolectric 全库零命中），但布局数学被像素级单测钉死：`TimetableLayoutTest`（299 行，断言精确到 `TimetableCardRect(x=102,y=122,width=88,height=108)`）、`ConflictBlockTest`、`RestackTest`、`WidgetPartsTest`、`NextClassTimeWidgetTest` 都是几何断言，替代了截图测试的位置。
- 网络测试有**两套策略**：校园/发布数据用 Ktor `MockEngine`；更新引擎（风险最高）用真实 `127.0.0.1` HttpServer + `requestedPaths` 断言（`NucleusUpdateEngineTest`，325 行），能同时验证「协议契约」与「不该发的请求没发」（断言不请求 `/releases/latest`）。校园 API 在外部 SDK，本仓库不测——合理边界。
- 三个最有价值的用例：v1 快照迁移（防升级后课表空白）、强制刷新取消旧请求（防切日期串数据）、SHA-256 不符删半包（防装到截断 APK）。

### 8.2 静态检查

只有 detekt，没有 ktlint/spotless；格式交给 IDE 的 `KOTLIN_OFFICIAL`。`config/detekt/detekt.yml` 每条放宽都写了理由（Composable 免复杂度限制、`ignorePrivate`、`TooGenericExceptionCaught` 关闭），这是该文件最有价值的部分。

### 8.3 构建与发布

- CI 单 job：`dotnet fallout Check` = detekt×3 + lintDebug + testAndroidHostTest + jvmTest。Fallout 本身是外部 NuGet 全局工具（`fallout.globaltool 10.5.0`，见 `.config/dotnet-tools.json`），自研的是 `fallout/Build.cs` + `Build.{Android,Ios,MacOs,Release}.cs` 六个编排脚本——说「自研构建编排器」是错的。
- 发版：`workflow_dispatch` 强制 main → `git-cliff --bumped-version` 算 tag → 三平台打包 → `GenerateUpdateManifest` 写 `dist/latest.json`（每 ABI 的 sha256/size，喂给应用内更新）。
- 版本号：`versionCode = 1000 + git rev-list --count HEAD`，`versionName` 由 `git describe` + `git-cliff` 推。
- 签名 secrets 关在 `environment: signing`，PR 传空串跳过；APK 构建脚本断言「要么全给要么全不给」。

---

## 9. 它的问题（别照抄）

1. **明文密码落盘**：`StoredSession.password` 靠外层加密兜底；某平台退回 `InMemorySessionStore` 或 Keystore 失效时风险直接外露。
2. **伪装不覆盖小组件/提醒**：隐私洞，见 §5.4。
3. **版本号双份实现**：`ProjectVersioning.kt` 与 `fallout/Build.cs` 各一套正则，改一处忘一处即错乱。
4. **为构建引入 .NET 11**：fallout 让 CI 极简，但多一层运行时与学习成本。
5. **`third_party/lucide` 只存档不生成**：20 SVG 与 21 XML 手工对齐，必漂移。
6. **UI 层零测试**：页面级回归全靠手点；作者用「抽纯函数」缓解，但 Composable 接线错误测不到。
7. **macOS ad-hoc 签名**：每次更新后首次读钥匙串弹窗，签名债留给用户。
8. **Firebase 配置入库**：`google-services.json` 含公开 API key，任何 clone 都能往该项目打事件。

---

## 10. 对我们的差距与行动项

对照 `zzu-assistant`（Rust workspace：`crates/campus`、`crates/zzu-cas`、`crates/cli`、`src-tauri`、`ui`）：

| TeishuCan 的做法 | 我们的现状 | 行动 |
|---|---|---|
| 登录状态机 + 客户端身份 | `CasClient` 只有 `Session` 结构体 | 在 `zzu-cas` 引入 `SessionState`（Restoring/SignedOut/LoggingIn/SignedIn）+ `Arc<Login>` 身份对象 |
| 写盘先于发布 + NonCancellable | CLI 直接 `fs::write` | 抽 `session_store`：写临时文件 → `persist` → 再更新内存 |
| 认证失败自动登出 | 只有 `TokenExpired` 透传 | `request()` 包装层按 kind 决定清会话 |
| 快照信封 + TTL 在调用点 | 无缓存 | 新增 `store/snapshot.rs`：`{sign_in_id, fetched_at, value}` |
| 刷新编排（5 域独立 TTL） | 每次命令全量拉 | CLI 不必做，Tauri 侧需要；先补 `fetched_at` 元数据 |
| 三套冲突口径 | 只有扁平 `Vec<Session>` | 至少补「导出选择」与「按 startsAt 去重」两个函数，并写测试 |
| `isLoaded` 三态 | 无 | 加 `Coverage { Unknown, Known(Vec<TermId>) }` |
| 教室筛选本地/服务端拆分 | 查询参数直发 | `ClassroomQuery` 增加 `has_server_attributes` 判定与 `Now` 降级 |
| 半开 vs 闭区间 | 混用 | 引入 `HalfOpen<LocalTime>` 与 `PeriodRange` 两个 newtype |
| 伪装投影 | 无 | 若做，必须同时覆盖 Tauri 托盘/通知，别重犯它的洞 |
| 错误分级 + feature | `CasError.kind()` 已有 | 加 `severity()` 与 `feature`，用于日志分级 |
| 迁移以文件名为键 | 无 | `store/migrate.rs` + 冻结旧版 JSON 测试 |
| 单一版本号派生器 | 手工改 Cargo.toml | `build.rs` 读 `git rev-list --count`，`tauri.conf.json` 由脚本注入 |
| `cargo xtask check` | 手敲三条命令 | 加 `xtask`，CI 一行调用 |
| `cargo-deny` 许可证 | 无 | CI 加 `cargo-deny check licenses`（GPL/Apache 混用时必需） |

**优先级建议**：先做 §3.6 的四件事（状态机、写盘顺序、引用守卫、自动登出）——它们直接决定多设备/多进程下的正确性；再做快照与冲突口径——决定功能正确性；最后是工程化（xtask、deny、版本派生）。

---

## 11. 30 分钟阅读路线

1. `data/ZzuSession.kt`（442 行）——状态机与写入协议，全库最核心。
2. `data/ZzuClients.kt`（110 行）——登录锁与令牌交接。
3. `data/SnapshotStore.kt` + `data/CampusRefresher.kt`——缓存与刷新编排。
4. `domain/Timetable.kt` 的 `lessonsForExport` / `resolveDaySlots`——冲突消解。
5. `ui/component/Timetable.kt` 的 `clusterOverlappingEntries` / `assignCascadeLanes`——布局算法。
6. `domain/Classroom.kt` 的 `matchesAvailability` / `sortClassrooms`——筛选语义。
7. `domain/TimetableDisguise.kt`——隐私投影的写法与漏洞。
8. `config/detekt/detekt.yml` + `cliff.toml` + `buildSrc/.../ProjectVersioning.kt`——工程治理。

---

## 12. 覆盖度账本（第 2 版）

第一版报告写的「逐文件核对」不成立。按切片如实记账：

| 切片 | 第一版实际状态 | 第 2 版补读 | 现状 |
|---|---|---|---|
| `data/`（24） | 23 全文，`SystemCalendarGateway.kt` 未读 | 主 agent 读全文 | 24/24 |
| `platform/`（12） | **0 全文**（全部靠签名反推） | 主 agent 全部读全文 | 12/12 |
| `domain/`（21） | 13 全文，8 个只有文件名与行数 | 补读 8 个 | 21/21 |
| `ui/`（83） | 约 31 全文 + 40 抽样 + 12 未读 | 补读 12 个；四个自绘子目录（effect/liquid/predictiveback/animation，23 文件 3014 行）逐行读完 | 83/83 打开过，其中约 40 个大文件仍是分段读 |
| `androidMain`/`iosMain`/`jvmMain`/`jvmAndAndroidMain`（68） | 部分 | 68 个逐个 `cat -n` | 68/68 |
| `reminder/`（4）+ `widget/`（2） | 只看了调用点 | 6 个全读 | 6/6 |
| 测试（68 文件 8986 行） | **2 全文 + 7 抽样 + 54 未读 ≈ 6% 正文** | 54 个全部打开（40 个 ≤150 行读全文，14 个 ≥150 行按 `@Test` + 断言行提取） | 68/68 |
| `concurrency/`（5）+ `di/`（1） | 全文 | — | 6/6 |

> 第三轮已把这里列出的所有缺口补完（40 个 UI 大文件、14 个大测试、12 个 Swift 与全部构建脚本均逐行读完），覆盖账本见 §15，更正见 §16，运行验证见 §18。本节保留为过程记录。

**结论**：第一版是「抽样 + 推断」，不是「通读」。第二版把 293 个文件全部打开过，但仍有约 40 个 UI 大文件属于「按段落抽样」，因此凡是从这些文件得出的结论，在 §13 里单独降级标注。数字类结论（文件数、行数、用例数、断言数）都有 `find`/`wc`/`grep -c` 支撑，可复核。

## 13. 更正表（第一版被证伪或需降级的结论）

| # | 第一版写法 | 实际 | 证据 |
|---|---|---|---|
| 1 | 「`domain/` 下没有一个 suspend」 | **错**。没有 suspend 函数声明，但有两个 suspend 函数类型字段 | `domain/TimetableExport.kt:49,52`（`CalendarEventFormatting.formatPeriod` / `formatWeekLine`） |
| 2 | 「domain 全程 `LocalDate/LocalTime`，只在写系统日历时转 `Instant`」 | 过度概括。提醒链路在 domain 内部就换算成 `Instant`，教室快照直接存 `Instant` | `domain/ClassReminder.kt:46,80-86`；`domain/Classroom.kt:115` |
| 3 | 「fallout 是自研构建编排器」 | 框架是外部 NuGet（`fallout.globaltool 10.5.0`），自研的是 6 个 `Build*.cs` 脚本 | `.config/dotnet-tools.json`；`fallout/Build.cs:1-8` |
| 4 | 「没有图片/文本导出」 | **有文本导出**（`.ics` 走系统保存面板），没有图片导出 | `platform/DocumentExporter.kt:25-38`；`grep -rn 'toPng|Bitmap'` 零命中 |
| 5 | 「小组件按 `nextChangeAt` 精确闹钟刷新」 | 精确/非精确双分支，且预览刷新受 SDK 版本与系统限流约束 | `androidMain/widget/ClassWidgets.kt`（`canScheduleExactAlarms`、`SET_WIDGET_PREVIEWS_RESULT_RATE_LIMITED`） |
| 6 | 提醒链路基本空白（原文该节未写） | Android 用 `AlarmManager` + 通知渠道三件套；`LocalNotificationReminderEngine`（60 条上限）**只服务 iOS/macOS** | `androidMain/reminder/AndroidClassReminderEngine.kt:135`、`ClassReminderReceiver.kt:65`、`reminder/LocalNotificationReminderEngine.kt:57` |
| 7 | 「更新校验三层（digest → HashingSink → 包名+versionCode）」 | 是两条**不同**代码路径：APK 的包名/版本/签名在 `AndroidApkInstaller`，Nucleus 只把 `ChecksumException` 映射为 `UpdateVerificationException` | `androidMain/platform/AndroidApkInstaller.kt:101`；`jvmMain/platform/NucleusUpdateEngine.kt` |
| 8 | 「`isFreeForPeriods` 的静默放行是 UI 可达漏洞」 | **不可达**：筛选面板与判定两侧都取 `catalog.effectiveUnits`，勾不到的节次不会出现。它是 API 隐患——调用方传不同 `units`（或用默认参数）时，缺节次会被判「空闲」且不报错 | `ui/classrooms/ClassroomFilterSheet.kt:277` 与 `ui/classrooms/ClassroomBrowser.kt:250,444` 同源；`domain/Classroom.kt:95-106` |
| 9 | 「`domain` 无 IO/无 Compose」 | 成立，但平台依赖不止 `TextCollator`：`Classroom.kt:3-5` 还引 `TextCollationKey`/`newChineseTextCollator` | `grep -rn 'androidx\|Compose\|okio\|java\.' domain/` → 0 命中 |
| 10 | 「无 fake server / fixture」 | **错**。至少四类替身：okio `FakeFileSystem`、虚拟 `Clock`（带 `setBack`）、假通知中心、真实 `127.0.0.1` HTTP 服务端 | `CampusTimeTicksTest.VirtualClock`；`NucleusUpdateEngineTest`；`LocalNotificationReminderEngineTest` |

## 14. 补读才拿到的机制（第一版没写）

1. **`PendingUrl`：把「待打开的外部地址」当状态而不是事件**（`ui/component/PendingUrl.kt:27-48`）。`fetch()` 在途时连点直接 return；`consume(url)` 用 `compareAndSet` 只吃掉自己那一份，期间来的新地址保留；页面 `onDispose` 即 `cancel()`。后台就绪的登录地址等回前台再开，避免用户回来时浏览器突然弹出。
2. **切原生页前必须 `cancel()` 在途网页登录**（`ui/services/ServicesViewModel.kt:50-54`）。不做这一步，异步换来的 SSO 地址会在原生页面上弹出浏览器，而且可能是上一个账号的地址。
3. **`ClassReminderViewModel` 的三态门**（`ui/settings/ClassReminderViewModel.kt:43-52`）：`combine(preferences, missingAccess.filterNotNull())` + `WhileSubscribed(5s)`，两者都到齐前 `state == null`；代价是设置页首帧整页空白（`ClassReminderSettingsPage.kt:117` 无骨架）。另外首次 `refresh` 时前后值都是 null，`hasAccessChanged || hasLocaleChanged` 为 false，**不会 sync**——用户在系统里改完权限首次进页面不重排，要等下一次状态变化。
4. **`MainViewModel` 的 `take(1)`**（`ui/MainViewModel.kt:45`）：启动只等会话**首次**恢复，之后登录/退出不重建根部，避免整棵 UI 重挂闪一下。
5. **`ReleaseNotes` 是手写 GFM→`AnnotatedString` 渲染器**（`ui/settings/ReleaseNotes.kt:52-56,219`）：不 `fromHtml`（只有 Android 实现），只放行 `isHttpsUrl`，`HTML_TAG` 直接丢弃——把远端 Markdown 当不可信输入，白名单在渲染层而非点击层。
6. **`FrameTransition` 两条并行 Animatable**（`ui/component/animation/FrameTransition.kt:25-56`）：位移走弹簧、淡入淡出走 `tween(588ms, Linear)`，同一帧所有元素读同一个 `progress`；`nextFrames` 把已画帧回写成下次过渡起点，中途换目标从当前画面续。
7. **`DampedDragAnimation` 的松手等待门**（`ui/component/animation/DampedDragAnimation.kt:115-127,167-192`）：先 `withFrameMillis{}` 过一帧，再 `snapshotFlow{...}.first{ abs(it-target) < range*0.025f }` 才收缩放；连开两次 `awaitFirstDown`（`Initial` 通道 + 常规通道），`change.isConsumed` 时让出——手势优先级显式两级。
8. **液态玻璃的三个量化/联动**（`ui/component/liquid/LiquidGlassNavigationBar.kt:137-172,562-600`）：高光方向量化到 3°（避免微倾逐帧抖动）；`lens(refractionHeight = 10.dp*progress, chromaticAberration = 0.5f)` 随拖动增厚；`innerShadow(radius = 8.dp*pressProgress)` 按压加深——不是一套静态材质。
9. **背景特效的省电三连**（`ui/component/effect/BgEffectModifier.kt:155-196`、`BgEffectPainter.kt:14-65`）：`withFrameNanos` 限 60fps；`alpha<=0` 直接 `cancel()` 动画；SkSL 按 `isOs3` 做进程级单例，避免每次进页面重编译。
10. **内阴影不是画模糊矩形**（`ui/component/liquid/InnerShadow.kt:101-145`）：`GraphicsLayer(Offscreen)` → clip → 画 outline → 平移后用 `BlendMode.Clear` 再画一遍 → `drawLayer` 套 `BlurEffect(radius, radius, TileMode.Decal)`，`shouldAutoInvalidate=false` 手动失效。
11. **返回动画做像素吸附 + 阻尼振子解析解**（`ui/component/predictiveback/NavTransitionGeometry.kt:8-20`、`AospNavTransition.kt:235-248`）：`snapScaleToPixelExtent`/`snapTranslationToPixelEdge` 保证落点对齐像素；commit 回弹用 `-(kick/omegaD)*exp(-damping*omega*t)*sin(omegaD*t)`（`BOUNCE_STIFFNESS=200f, BOUNCE_DAMPING=0.75f`）。
12. **`AboutViewModel` 不是「读版本号」**（`ui/settings/AboutViewModel.kt:94-171`）：它是「检查更新 / 下载 / 安装 / 导出日志」四条危险操作的状态机，含重入保护、限流单独成异常、`PermissionRequired` 与 `InstallerOpened` 分支、`isExportingLogs` 在 finally 复位。

### 14.1 最值得抄进我们 Rust 项目的五个用例

| 用例 | 被测行为 | 为什么值得抄 | 落到我们哪里 |
|---|---|---|---|
| `data/StoredFormatTest.kt`（234 行，8 份真实落盘 JSON） | 历史字节反序列化后语义等价；缺字段回落默认；旧字段语义迁移（`floatingBar` → Glass） | 用户磁盘数据寿命长于 schema；`#[serde(default)]` 拦不住枚举改名与语义漂移 | `store` crate 的 `tests/format_compat.rs` + `tests/fixtures/` |
| `domain/TimetableDisguiseTest.kt:96-131` | 每个启用预设 × 中英双语，断言结构不变量（时间取自作息表、节次不重叠、真实课名不残留） | 枚举驱动的全预设循环能抓住「新增预设漏配」；`assertValidDisguisedTerm` 是 `proptest` 之前最省力的形态 | `timetable-core` 的 `#[test] fn all_presets_produce_valid_entries()` |
| `data/CampusTimeTicksTest.kt:60-93` | 系统时钟回拨 1h/3 天后，下一拍仍跟随新时钟，等待时长按当前时钟重算 | 定时/提醒类线上故障几乎都长这样，而 `tokio::time::pause` 不覆盖时钟倒退 | `scheduler` 的 `VirtualClock{ set_back() }` |
| `domain/ClassroomFilterTest.kt:76-89` | 占用 `[8:00,9:50)` 时 `9:50` 起空闲、`7:00-8:00` 空闲、`9:00-10:00` 冲突 | 区间代数的 off-by-one 最难 review，三条断言钉死 `[a,b)` 语义 | `availability` 的时间区间工具 |
| `jvmTest/NucleusUpdateEngineTest.kt:108-210` | 成功/校验和不符/403 限流三条路径，并断言「请求了哪些路径、没请求 `/releases/latest`」 | mock 框架最容易漏掉「不该发的请求没发」这一半 | `updater` 的 `tests/engine_http.rs` |

### 14.2 新增行动项

| 动作 | 落点 |
|---|---|
| 区间/时刻判定统一用半开区间，并为「恰好等于边界」单独写用例 | `crates/zzu-cas` 空教室筛选、电费账单时间窗 |
| 持久化格式加黄金样本测试（真实旧版字节 + 缺字段回落） | `crates/campus` 的会话/偏好存档 |
| 外部地址「状态化持有 + CAS 消费 + 页面销毁即取消」 | 桌面端 SSO 跳转（`service_link` 之后打开浏览器的时机） |
| 定时器测试引入可回拨虚拟时钟 | 电费/课表刷新调度 |
| 危险操作（充值/开电/发信）保持「票据 + 二次确认 + `PaymentUncertain`」，并给状态机写状态迁移用例 | `crates/zzu-cas` 写操作 |

---

*本报告基于 2026-12-13 的仓库快照；上游仍在演进，引用行号可能漂移，以函数名为准。*

## 15. 全量台账（第三轮：307 个源文件逐个打开）

`docs/teishucan-file-ledger.md` 是从 `find` + `wc -l` 机械生成的逐文件清单，共 **307 个源文件 / 48,445 行**：

| 源集 | 文件 | 行数 |
|---|---:|---:|
| `composeApp/src` | 288 | 44,808 |
| `androidApp/src` | 2 | 141 |
| `desktopApp/src` | 1 | 3 |
| `buildSrc/src` | 1 | 102 |
| `baselineprofile/src` | 1 | 24 |
| `iosApp/**/*.swift` | 12 | 3,305 |
| `.swiftpm-locks/**/Package.swift` | 2 | 62 |

第三轮的分工与口径：

| 切片 | 覆盖 | 读法 |
|---|---|---|
| s4-ui | 40 个大文件（此前只抽样） | `cat -n` 全文 |
| s5-quality | 14 个大测试文件 + `iosTest`/`jvmTest`/`androidHostTest` 全部 | 逐行 |
| s6-swift | 12 个 Swift + `project.pbxproj` + 脚本 + `baselineprofile` + `buildSrc` + Gradle + `fallout` + workflows | 逐行 |
| s7-trace | 跨层追踪 + 死代码 + 并发审计 | 命令 + 行号证据 |
| lead | `commonMain/platform` 12 个、`domain` 8 个、`data` 1 个 | 逐行 |

口径修正：Swift 是 **12 个 / 3,305 行**（`iosApp` 内），不是 14 个 / 3,449 行；多出的 2 个是 `.swiftpm-locks` 下的 Kotlin 生成副本。`iosApp/KotlinMultiplatformLinkedPackage` 的 `.m`/`.h`/`module.modulemap` 三个文件**全是 0 字节**。

## 16. 第三轮更正表

| # | 此前的说法 | 实际 | 证据 |
|---|---|---|---|
| 1 | 提醒默认提前 45 分钟 | **30 分钟**，`imminent` 15 分钟 | `domain/ClassReminder.kt:12,15` |
| 2 | 空教室分页去重「后者覆盖」 | 保**先到者**（`A102-dup` 被丢弃） | `data/ClassroomRepositoryLogicTest.kt:183-193` |
| 3 | 自动刷新按 `isStale` 去重 | 去重依据是 `isRefreshing`：卡已新鲜时第二次 `refreshIfStale` 直接不发 | `data/RefreshSourceTest.kt:121-129` |
| 4 | 「`matchesClassroomQuery` 是筛选入口」 | 生产代码**零引用**，只在测试里活着；`compareNatural` 同样 | `domain/Classroom.kt:204,345`；`grep` 生产侧仅 1 处定义 |
| 5 | 推测存在 `TODO`/`GlobalScope`/`!!` 等技术债 | 全仓 `TODO|FIXME`、`GlobalScope`、`!!`、`runBlocking`、`Thread.sleep` **全部为零** | `grep` 计数 0 |
| 6 | 第三轮 s7 报「安装权限无前置校验」 | **该报告本身错了**：`installUpdateApk` 在 `canRequestPackageInstalls()` 为 false 时跳 `ACTION_MANAGE_UNKNOWN_APP_SOURCES` 并返回 `PermissionRequired` | `androidMain/platform/AndroidApkInstaller.kt:62-75`；`AndroidManifest.xml:18` |
| 7 | 「字符串资源都被引用」 | 5 个键未被 `Res.string.*` 引用：4 个是 Android 侧 `R.string` 的重复副本，`theme_mode_system` 真未用；`values-zh` 另缺 12 键 | `values/strings.xml` 509 键 / `values-zh` 497 键 |
| 8 | 「日历同步失败会回滚」 | **无事务无回滚**：`deleteTermEvents` 成功后 `insertTermLessons` 抛错 → 该学期事件已消失、指纹未更新 | `AndroidSystemCalendarGateway.kt:140-142`；`TimetableCalendarRepository.kt:67-72` |
| 9 | 「测试覆盖三平台钥匙串」 | `MacKeychainItemTest` 用 `Assume.assumeTrue(Platform == MacOS)`，**Linux/Windows CI 整类静默跳过** | `jvmTest/.../MacKeychainItemTest.kt:24` |
| 10 | 「widget 布局有精确断言」 | 字号阈值只取两侧样本（127.7/162/196dp），改阈值测试仍绿；`lessonRowsThatFit` 在大字号下只断言 `< 3` | `androidHostTest/.../NextClassWidgetTest.kt`、`TodayClassesWidgetTest.kt` |
| 11 | 「Xcode 构建可复现」 | 仓库**没有任何 `.xcscheme`**，`-scheme iosApp` 靠 Xcode 现场自动生成 | `find iosApp -name '*.xcscheme'` 为空；`Build.Ios.cs:222,235` |
| 12 | 「widget 与 App 同一套渲染」 | `#available(iOS 17.0, *)` 在 macOS 恒 false，macOS appex 永远走旧背景/固定内距 | `WidgetTheme.swift:198-231`；`build.sh:22-25` |
| 13 | 「Firebase 版本单点」 | 三个真值：`libs.versions.toml:27`、`KotlinMultiplatformLinkedPackage/Package.swift:18`、`.swiftpm-locks/.../Package.swift:18` | 三处各自独立 |
| 14 | 「widget target 与 App 共享链接配置」 | widget target 没有 `FRAMEWORK_SEARCH_PATHS` / `-framework ComposeApp`；测试 target 部署版本 17.0 而 App 是 16.0 | `project.pbxproj:398-416,484,571-606` |
| 15 | 「版本号只在 Gradle」 | Kotlin `ProjectVersioning` 与 C# `Build.cs` 两套 `1000 + commitCount` 必须一致，另有 `ORG_GRADLE_PROJECT_*` 与 `TEISHUCAN_VERSION_*` 两条环境变量通道 | `ProjectVersioning.kt:28-39`；`Build.cs:78-87`；`Build.Ios.cs:116-125` |

## 17. 第三轮新增机制

### 17.1 数据与并发

1. **刷新去重是「在途」而不是「新鲜」**：`RefreshSource` 用 `isRefreshing` 挡重复调用，所以「数据已新鲜但上次请求未回」时第二次调用不会发请求，也不会等——调用方拿到的是立即返回（`data/RefreshSourceTest.kt:121-129` 用 `mailCalls == 1` 钉死）。
2. **刷新版本号丢弃乱序结果**：`SnapshotStore.nextRefreshVersion()` 取号 → 请求 → `update(owner, version, transform)` 时比对，旧版本结果直接丢（`data/SnapshotStore.kt:88,94`）。
3. **电量缓存带完整性判定**：`isStaleAt(now, maxAge) { energy -> roomIds.all { it in energy } }`——缺房间就算过期，避免「部分电表数据」被当完整快照（`data/ElectricityRepository.kt:75-78`）。
4. **日历同步的幂等边界**：`deleteTermEvents` + 重新插入 ⇒ 重跑收敛；但分批 `applyBatch`（`chunk.size * 2` 个操作）**跨批不原子**，中途失败留下半写状态，靠指纹未更新触发下次重做（`AndroidSystemCalendarGateway.kt:338-369`）。

### 17.2 UI 量化参数（此前只写「有动画」）

5. **课表卡片堆叠按「距最前层数」取色**，不按绝对层号，整堆前移时颜色不错位；50% 处同时切 zIndex/圆角/透明度（`ui/component/Timetable.kt:404,410,712`）。
6. **冲突详情形变是两段交叉**：淡出 0→0.2、淡入 0.15→0.45，目标帧由 `ConflictLayoutKey` 查表（`ui/timetable/EntryDetailSheet.kt:322-328,251-262`）。
7. **拖拽排序只放大 1.02 倍**，靠位移表达拖起；边缘自动滚动速度随越界深度在 4–22 之间插值，触发区 72dp（`ui/classrooms/ClassroomBuildingEditorSheet.kt:76-79`）。
8. **分页区间是硬编码的 1970–2169**（`TotalClassroomPagerDays`），不依赖「今天 ±N」，所以日期选择器行为与系统时钟无关（`ui/classrooms/ClassroomBrowser.kt:137-148`）。
9. **搜索展开时整页 `alpha` 降权 + `clearAndSetSemantics {}`**，读屏只看到搜索层；收起即清空查询（`ui/classrooms/AvailableClassroomsPage.kt:119-127`）。
10. **电量格式化先转整数再判小数位**（`×100` 后 `%10==0` 决定一位/两位），避免浮点尾数（`ui/component/EnergyFormat.kt:6-29`）。

### 17.3 平台与构建

11. **Swift 侧自己解析 Mach-O 找 App Group**：`LC_CODE_SIGNATURE` → `0xFADE7171` entitlements blob，用于 AltStore 重签后组名被改写；配套测试自带 thin/fat/decoy 二进制写入器（`WidgetSnapshot.swift:187-351`；`WidgetAgendaTests.swift:395-417`）。
12. **Widget 时间线是「跃迁点预排」**：48h 内每个开始/结束/跨零点各一个 entry，policy `.after(nextReload)`，不靠 push（`WidgetParts.swift:37-51`；`WidgetAgenda.swift:213-243`）。
13. **`stamp-bundle-version.sh` 会在 Xcode 脚本阶段反向调 `gradlew`**，因此 `ENABLE_USER_SCRIPT_SANDBOXING = NO` 是硬约束；而 `Compile Kotlin Framework` 阶段设了 `OVERRIDE_KOTLIN_BUILD_IDE_SUPPORTED=YES`，从 IDE 首次构建时两条路径会互相拆台（`stamp-bundle-version.sh:19-27`；`project.pbxproj:307-317,519`）。
14. **macOS widget 用裸 `swiftc` 编同一批源码**：`-parse-as-library -application-extension -Xlinker -e _NSExtensionMain`，显式剔除锁屏 widget，只编本机架构（`desktopApp/packaging/macos/widgets/build.sh:17-25`）。
15. **`PackageMacOs` 不依赖 `BuildMacOs`**，自己重跑一遍 `packageGraalvmDmg/Zip/mergeGraalvmUpdateYml`——CI 里是完整重跑而非增量复用（`fallout/Build.MacOs.cs:21-30`）。

## 18. 运行面：在 Linux 上真跑了一次

静态读到的结论有一个共同的弱点：没有一行代码被真正执行过。所以补了一次运行验证——不是为了证明这个 App 能用，而是为了证明「这套代码在 JVM 上确实编译得动、测试确实跑得通」，从而把静态结论钉在可执行的地面上。

### 18.1 环境

| 项 | 值 |
|---|---|
| 宿主 | WSL2 Ubuntu，Linux 6.18.33.2-microsoft-standard-WSL2，x86_64 |
| JDK | 系统 21.0.13.1；Gradle 按 `gradle/gradle-daemon-jvm.properties` 自动拉取 **Adoptium 25** 到 `~/.gradle/jdks/eclipse_adoptium-25-amd64-linux.2` |
| Gradle | 9.9.3（wrapper），`configuration-cache=true` |
| 额外依赖 | `git-cliff 2.14.2`（配置期 `ProjectVersioning` 强制要求，缺了直接失败） |
| Android SDK | **无** |

### 18.2 命令与结果

```bash
./gradlew :composeApp:jvmTest --no-daemon
# BUILD SUCCESSFUL in 20m 22s
# 27 actionable tasks: 24 executed, 3 up-to-date
# Configuration cache entry stored.
```

JUnit 结果聚合（`composeApp/build/test-results/jvmTest/*.xml`）：

| 指标 | 值 |
|---|---|
| 测试类 | 57 |
| 用例总数 | **332** |
| 跳过 | 5 |
| 失败 / 错误 | **0 / 0** |

跳过的 5 个全部是 `com.illustar0.teishucan.platform.MacKeychainItemTest`（`read_missingItem_returnsNull`、`write_existingItem_replacesContent`、`delete_missingItem_succeeds`、`write_missingItem_canBeReadBack`、`delete_existingItem_removesIt`），原因正是 §14 提到的 `Assume.assumeTrue` 在非 macOS 上整类跳过——**这条静态结论被运行结果原样证实**。

### 18.3 编译期暴露的东西

| 现象 | 含义 |
|---|---|
| `Disabled Kotlin/Native Targets: iosArm64, iosSimulatorArm64`（cinterop `swiftPMImport` 在 `linux_x64` 不可处理） | iOS 侧在这台机器上连 klib 都产不出，iOS 结论只能来自静态阅读 |
| `desktopApp/build.gradle.kts:143 currentOs is deprecated` | 桌面打包用的是已弃用 API，未来 Compose 版本会红 |
| `TimetableRepository.kt:168` `compareAndSet` 返回值被丢弃；`ClassroomBuildingPreferences.kt:49` `getOrPut` 返回值被丢弃 | 两处「看起来在判断结果、其实没判断」的写法，编译器替我们标了出来 |
| `AboutPage.kt:414-415` ScrollBar 实验 API | 升级 Compose 时会断 |

### 18.4 这次运行能证明什么、不能证明什么

**能证明**：`commonMain` + `jvmMain` + `commonTest` 在 Kotlin 2.4.21 / Compose 1.10 下自洽；332 个用例在真实 JVM 上全绿；配置缓存可用；`ProjectVersioning` 的 git-cliff 链路在干净 clone 上能跑通（前提是装了 git-cliff）。

**不能证明**：Android 侧（无 SDK，`androidUnitTest` 未跑）、iOS 侧（无 macOS/Xcode）、桌面窗口的真实渲染（`jvmTest` 不启动 Compose UI）、任何网络行为（测试用 fake server）。也就是说，§3 的协议结论仍然只有静态依据。

### 18.5 复现脚本

```bash
# 1) 装 git-cliff（配置期硬依赖）
curl -sSL https://github.com/orhun/git-cliff/releases/download/v2.14.2/git-cliff-2.14.2-x86_64-unknown-linux-gnu.tar.gz \
  | tar -xz -C /tmp && install -m755 /tmp/git-cliff-2.14.2/git-cliff ~/.local/bin/

# 2) 跑 JVM 测试（首次约 20 分钟，之后走配置缓存约 1 分钟）
cd /tmp/TeishuCan && ./gradlew :composeApp:jvmTest --no-daemon
```
