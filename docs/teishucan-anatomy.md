# 再见郑大（TeishuCan）解剖报告

> 研究对象：`https://github.com/Illustar0/TeishuCan`，本地只读副本 `/tmp/TeishuCan`，2026-12-13 快照。
> 方法：五个切片并行通读（平台/数据/领域/UI/工程），逐文件核对，关键结论附 `路径:行号`。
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

只有两条通道：系统日历同步（Android CalendarContract / iOS EventKit）+ `.ics`。没有图片/文本导出。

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

- **Android（Glance）**：内容全由应用统一提供（`stateDefinition = null`），刷新走 `setExactAndAllowWhileIdle` 精确闹钟，按 `agenda.nextChangeAt` 排下一次；接 `BOOT_COMPLETED/MY_PACKAGE_REPLACED/TIME_SET/LOCALE_CHANGED`，用 `goAsync()` + 应用级作用域。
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

- **没有 UI 测试**（零 `createComposeRule`、无 `androidTest` 源集），改为把布局算法抽成纯函数测（`TimetableLayoutTest` 13 用例）。
- 网络层只有更新链路可测（Ktor `MockEngine`）；校园 API 在外部 SDK，本仓库不测——合理边界。
- 三个最有价值的用例：v1 快照迁移（防升级后课表空白）、强制刷新取消旧请求（防切日期串数据）、SHA-256 不符删半包（防装到截断 APK）。

### 8.2 静态检查

只有 detekt，没有 ktlint/spotless；格式交给 IDE 的 `KOTLIN_OFFICIAL`。`config/detekt/detekt.yml` 每条放宽都写了理由（Composable 免复杂度限制、`ignorePrivate`、`TooGenericExceptionCaught` 关闭），这是该文件最有价值的部分。

### 8.3 构建与发布

- CI 单 job：`dotnet fallout Check` = detekt×3 + lintDebug + testAndroidHostTest + jvmTest。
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

*本报告基于 2026-12-13 的仓库快照；上游仍在演进，引用行号可能漂移，以函数名为准。*
