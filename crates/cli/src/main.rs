use std::{
    io::{self, IsTerminal},
    process::ExitCode,
};

use clap::{Parser, Subcommand};
use serde_json::json;
use zzu_campus::{CampusClient, Credentials, NetworkState, PortalEncryption, discover_portal_info};

use std::path::PathBuf;

mod session;

#[cfg(target_os = "linux")]
use std::{env, fs, time::Instant};
#[cfg(target_os = "linux")]
use zeroize::Zeroizing;
#[cfg(target_os = "linux")]
use zzu_campus::{CHECK_INTERVAL, CampusError, REJECTION_COOLDOWN};

#[derive(Parser)]
#[command(
    name = "zzu-campus",
    version,
    about = "郑州大学校园网认证工具（面向人与 AI Agent）"
)]
struct Arguments {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[arg(
        long,
        global = true,
        help = "绑定网络接口，例如 wlp2s0（Linux / macOS）"
    )]
    interface: Option<String>,
    #[arg(long, global = true, help = "以结构化 JSON 输出，便于 AI Agent 解析")]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    #[command(about = "检查网络和郑大认证状态")]
    Status,
    #[command(about = "需要认证时，交互输入账号并登录")]
    Login,
    #[command(about = "注销当前终端在线会话（无需账号密码）")]
    Logout,
    #[command(about = "探测当前网络的郑大认证门户地址")]
    Discover,
    #[command(about = "查询门户提供的运营商选项")]
    Isps,
    #[command(about = "统一身份认证（CAS）：登录、MFA、个人信息")]
    Ac {
        #[command(subcommand)]
        command: AcCommand,
    },
    #[command(about = "校园卡与电控：余额、电量、房间、账单、校园码、电费充值")]
    Card {
        #[command(subcommand)]
        command: CardCommand,
    },
    #[command(about = "教务（EAS）：学期、课表、成绩、考试、空教室、培养方案")]
    Eas {
        #[command(subcommand)]
        command: EasCommand,
    },
    #[command(about = "校园邮箱：未读数、收件箱摘要、网页版入口")]
    Mail {
        #[command(subcommand)]
        command: MailCommand,
    },
    #[command(about = "单点登录：生成各业务系统的免登录地址")]
    Sso {
        #[command(subcommand)]
        command: SsoCommand,
    },
    #[command(about = "图书馆：借阅历史与借阅统计")]
    Library {
        #[command(subcommand)]
        command: LibraryCommand,
    },
    #[command(about = "图书馆座位：场馆、房间、时段、座位、预约与取消（默认只校验不下单）")]
    Seat {
        #[command(subcommand)]
        command: SeatCommand,
    },
    #[command(about = "体育场馆：查询空闲时段与预约（默认只校验不下单）")]
    Sports {
        #[command(subcommand)]
        command: SportsCommand,
    },
    #[command(about = "列出该账号的在线终端（IP、MAC、上线时间、流量）")]
    Devices {
        #[arg(long, help = "账号（学号）；缺省只查本终端")]
        account: Option<String>,
        #[arg(long, help = "本终端 IP；缺省自动探测")]
        ip: Option<String>,
    },
    #[cfg(target_os = "linux")]
    #[command(about = "定期检查，使用 systemd 服务凭据自动重登")]
    Watch,
    #[cfg(target_os = "linux")]
    #[command(about = "交互输入账号并生成加密的 systemd 用户凭据")]
    EncryptCredential { file: PathBuf },
}

#[derive(Subcommand)]
enum AcCommand {
    #[command(about = "登录统一身份认证；如触发短信 MFA 会提示输入验证码")]
    Login {
        #[arg(long, help = "账号，例如 2021000101 或 2021000101@cmcc")]
        account: String,
        #[arg(long, help = "设备 ID，缺省为本机标识")]
        device: Option<String>,
    },
    #[command(about = "清除本地会话存档（下次调用需要重新登录）")]
    Logout,
    #[command(about = "输出脱敏安全手机号并发送短信验证码（登录前置步骤）")]
    SendSms {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
    },
    #[command(about = "查询个人信息（需要先登录）")]
    Info {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
    },
    #[command(about = "导出统一身份认证个人中心的头像")]
    Portrait {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
        #[arg(long, help = "保存路径；缺省写入当前目录 avatar.<扩展名>")]
        out: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum CardCommand {
    #[command(about = "查询校园卡余额")]
    Balance {
        #[arg(long, help = "统一身份认证账号")]
        account: String,
        #[arg(long, help = "设备 ID，缺省为本机标识")]
        device: Option<String>,
    },
    #[command(about = "查询宿舍电量与电费（缺省使用校园卡绑定的房间）")]
    Energy {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
        #[arg(long, help = "房间号，例如 12-301")]
        room: Option<String>,
    },
    #[command(about = "列出楼栋 / 楼层 / 房间，用于确定房间号")]
    Rooms {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
        #[arg(long, help = "上级编号，缺省为顶层")]
        parent: Option<String>,
    },
    #[command(about = "查询账单流水")]
    Bill {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
        #[arg(long, help = "起始日期 YYYY-MM-DD")]
        from: String,
        #[arg(long, help = "截止日期 YYYY-MM-DD")]
        to: String,
        #[arg(long, help = "类别：consumption / recharge / subsidy")]
        kind: Option<String>,
        #[arg(long, default_value_t = 1)]
        page: u32,
        #[arg(long = "size", default_value_t = 30)]
        size: u32,
    },
    #[command(about = "生成在线校园码（动态付款码，含支付凭据，勿写入日志）")]
    Code {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
    },
    #[command(about = "电费充值（真实扣款；必须带 --yes 确认）")]
    Recharge {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
        #[arg(long, help = "房间号，例如 12-301")]
        room: String,
        #[arg(long, help = "充值金额（元，最多两位小数）")]
        amount: f64,
        #[arg(long, help = "确认扣款，跳过交互确认")]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum EasCommand {
    #[command(about = "网上选课：探测 / 轮次 / 课程 / 抢课 / 退课")]
    Elect {
        #[command(subcommand)]
        command: ElectCommand,
    },
    #[command(about = "列出可见学期（最新在前）")]
    Semesters {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
    },
    #[command(about = "查询课表（缺省为当前学期）")]
    Timetable {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
        #[arg(long, help = "学期 ID，缺省为当前学期")]
        semester: Option<i64>,
        #[arg(long, help = "只看某一教学周")]
        week: Option<u32>,
        #[arg(long, help = "包含实验课排课")]
        experiments: bool,
    },
    #[command(about = "导出课表为 iCalendar（.ics）文件")]
    Ics {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
        #[arg(long, help = "学期 ID，缺省为当前学期")]
        semester: Option<i64>,
        #[arg(long, help = "写入文件；缺省打印到标准输出")]
        output: Option<std::path::PathBuf>,
        #[arg(
            long,
            value_name = "MINUTES",
            help = "课前提醒分钟数（如 10/15/30），缺省不写提醒"
        )]
        reminder: Option<u32>,
        #[arg(long, value_name = "NAME", help = "日历名称，缺省用学期名")]
        calendar_name: Option<String>,
    },
    #[command(about = "查询成绩（可按学期名过滤）")]
    Grades {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
        #[arg(long, help = "学期名称包含的关键词，例如 2025-2026-2")]
        semester: Option<String>,
    },
    #[command(about = "查询待考安排")]
    Exams {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
    },
    #[command(about = "查询教室查询的可选条件（校区、楼栋、房型、楼层、节次）")]
    ClassroomOptions {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
    },
    #[command(about = "空教室查询（缺省查今天）")]
    Classrooms {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
        #[arg(long, help = "日期 YYYY-MM-DD，缺省为今天（东八区）")]
        date: Option<String>,
        #[arg(long, help = "校区编号")]
        campus: Option<i64>,
        #[arg(long, value_delimiter = ',', help = "楼栋编号，逗号分隔")]
        buildings: Vec<i64>,
        #[arg(
            long,
            value_delimiter = ',',
            help = "楼栋名称（子串匹配），如 南1；与 --buildings 并用取并集"
        )]
        building_name: Vec<String>,
        #[arg(long, value_delimiter = ',', help = "房型编号，逗号分隔")]
        room_types: Vec<i64>,
        #[arg(long, value_delimiter = ',', help = "楼层，逗号分隔")]
        floors: Vec<i32>,
        #[arg(long, help = "最少座位数")]
        min_seats: Option<u32>,
        #[arg(long, help = "最多座位数")]
        max_seats: Option<u32>,
        #[arg(long, help = "只显示当天整天空闲的教室（自动抓取全部页）")]
        free: bool,
        #[arg(long, help = "抓取全部页（4 路并发，最多 40 页）")]
        all: bool,
        #[arg(long, default_value_t = 1)]
        page: u32,
        #[arg(long, default_value_t = 44)]
        size: u32,
    },
    #[command(about = "培养方案完成情况")]
    Plan {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
        #[arg(long, help = "只看某个培养类别代码，例如 01")]
        code: Option<String>,
    },
    #[command(about = "完整成绩单（按学期归并，含累计绩点与专业年级排名）")]
    Transcript {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
        #[arg(
            long,
            default_value = "text",
            help = "输出格式：text / json / html / csv"
        )]
        format: String,
        #[arg(long, help = "html/csv 写入文件；缺省或 - 表示打印到标准输出")]
        output: Option<String>,
    },
    #[command(about = "列出教务单页应用（学业预警、学籍等只能开页面）")]
    Apps,
    #[command(about = "生成教务单页应用的免登录地址")]
    AppUrl {
        #[arg(help = "页面标识，见 `eas apps`")]
        app: String,
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
    },
}

/// 体育场馆子命令。
#[derive(Subcommand)]
enum SportsCommand {
    #[command(about = "列出可预约场馆（可按关键词过滤）")]
    Venues {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
        #[arg(long, help = "按名称过滤，例如 羽毛球 / 乒乓球")]
        keyword: Option<String>,
    },
    #[command(about = "扫描某天整点空闲时段")]
    Free {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
        #[arg(long, help = "场馆 ID（venues 输出）")]
        venue: String,
        #[arg(long, help = "日期 YYYY-MM-DD；缺省今天（UTC+8）")]
        date: Option<String>,
        #[arg(long = "from", default_value_t = 8)]
        from_hour: u32,
        #[arg(long = "to", default_value_t = 22)]
        to_hour: u32,
    },
    #[command(about = "预约场馆；缺省只校验时段，加 --yes 才真正下单")]
    Book {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
        #[arg(long)]
        venue: String,
        #[arg(long, help = "日期 YYYY-MM-DD；缺省今天（UTC+8）")]
        date: Option<String>,
        #[arg(long, help = "开始时间 HH:MM")]
        start: String,
        #[arg(long, help = "结束时间 HH:MM")]
        end: String,
        #[arg(long, help = "确认下单（真实占用名额）")]
        yes: bool,
    },
    #[command(about = "查看我的场馆预约")]
    Mine {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
    },
    #[command(about = "取消一条预约")]
    Cancel {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
        #[arg(long, help = "预约 ID")]
        id: String,
    },
}

/// 选课子命令。
#[derive(Subcommand)]
enum ElectCommand {
    #[command(about = "探测选课接口是否可用（选课窗口期才有响应）")]
    Probe {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
    },
    #[command(about = "列出选课轮次")]
    Rounds {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
    },
    #[command(about = "列出某一轮的课程与余量")]
    Courses {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
        #[arg(long, help = "轮次 ID")]
        round: String,
        #[arg(long, help = "按课程名/代码/教师过滤")]
        keyword: Option<String>,
        #[arg(long, help = "只看还有名额的")]
        free: bool,
    },
    #[command(about = "查看已选课程")]
    Mine {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
        #[arg(long)]
        round: String,
    },
    #[command(about = "选一门课")]
    Take {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
        #[arg(long)]
        round: String,
        #[arg(long)]
        course: String,
        #[arg(long, help = "跳过确认")]
        yes: bool,
    },
    #[command(about = "退一门课")]
    Drop {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
        #[arg(long)]
        round: String,
        #[arg(long)]
        course: String,
        #[arg(long, help = "跳过确认")]
        yes: bool,
    },
    #[command(about = "抢课：轮询余量，一有名额立刻提交")]
    Grab {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
        #[arg(long)]
        round: String,
        #[arg(long, value_name = "ID", help = "目标课程 ID，可重复或逗号分隔")]
        course: Vec<String>,
        #[arg(long, help = "关键词：命中且有名额的课程都抢")]
        keyword: Option<String>,
        #[arg(long, help = "轮询间隔毫秒，缺省 800")]
        interval: Option<u64>,
        #[arg(long, help = "最长运行分钟数，缺省 60")]
        minutes: Option<u64>,
        #[arg(long, help = "只演练不发请求")]
        dry_run: bool,
        #[arg(long, help = "跳过确认")]
        yes: bool,
    },
}

/// 邮件子命令。
#[derive(Subcommand)]
enum MailCommand {
    #[command(about = "查询收件箱未读数")]
    Unread {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
    },
    #[command(about = "列出收件箱摘要（按到达时间倒序）")]
    List {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
        #[arg(long, default_value_t = 1)]
        page: u32,
        #[arg(long, help = "每页封数，缺省 20")]
        size: Option<u32>,
    },
    #[command(about = "打印网页版邮箱入口（含会话凭据，勿外传）")]
    Url {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
    },
    #[command(about = "读取单封邮件的正文与附件列表")]
    Read {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
        #[arg(long, help = "邮件编号（列表里的 id）")]
        id: String,
        #[arg(long, default_value_t = 1, help = "所在文件夹编号，收件箱为 1")]
        folder: i64,
        #[arg(
            long,
            value_name = "PATH",
            help = "把正文写入文件；HTML 优先，缺省纯文本"
        )]
        out: Option<PathBuf>,
    },
    #[command(about = "下载邮件附件")]
    Download {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
        #[arg(long, help = "邮件编号")]
        id: String,
        #[arg(long, default_value_t = 1, help = "所在文件夹编号")]
        folder: i64,
        #[arg(long, help = "附件编号（读取邮件时可看到）")]
        attachment: i64,
        #[arg(
            long,
            value_name = "PATH",
            help = "保存路径；缺省用附件原名写入当前目录"
        )]
        out: Option<PathBuf>,
    },
    #[command(about = "发送邮件（真实投递；先 --dry-run 预览，再 --yes 确认）")]
    Send {
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
        #[arg(long, value_delimiter = ',', help = "收件人，可重复或用逗号分隔")]
        to: Vec<String>,
        #[arg(long, value_delimiter = ',', help = "抄送，可重复或用逗号分隔")]
        cc: Vec<String>,
        #[arg(long, help = "邮件主题")]
        subject: String,
        #[arg(long, help = "正文文本")]
        body: Option<String>,
        #[arg(long, value_name = "PATH", help = "从文件读取正文，- 表示标准输入")]
        body_file: Option<String>,
        #[arg(long, help = "正文按 HTML 发送")]
        html: bool,
        #[arg(long, help = "只打印发送摘要，不投递")]
        dry_run: bool,
        #[arg(long, help = "跳过交互确认，直接投递")]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum LibraryCommand {
    #[command(about = "分页查看借阅历史（含未还）")]
    Borrow {
        #[arg(long, help = "学号")]
        account: String,
        #[arg(long, help = "设备 ID，缺省为本机标识")]
        device: Option<String>,
        #[arg(long, default_value_t = 1, help = "页码，从 1 开始")]
        page: u32,
        #[arg(long, default_value_t = 20, help = "每页条数")]
        size: u32,
    },
    #[command(about = "借阅统计")]
    Stats {
        #[arg(long, help = "学号")]
        account: String,
        #[arg(long, help = "设备 ID，缺省为本机标识")]
        device: Option<String>,
    },
}

#[derive(Subcommand)]
enum SeatCommand {
    #[command(about = "场馆/楼栋列表（含总座位与空闲数）")]
    Premises {
        #[arg(long, help = "学号")]
        account: String,
        #[arg(long, help = "设备 ID，缺省为本机标识")]
        device: Option<String>,
        #[arg(long, help = "日期 YYYY-MM-DD，缺省为今天")]
        day: Option<String>,
    },
    #[command(about = "某场馆下的房间列表")]
    Areas {
        #[arg(long, help = "场馆 ID，见 seat premises")]
        premises: String,
        #[arg(long, help = "学号")]
        account: String,
        #[arg(long, help = "设备 ID，缺省为本机标识")]
        device: Option<String>,
        #[arg(long, help = "日期 YYYY-MM-DD，缺省为今天")]
        day: Option<String>,
    },
    #[command(about = "某房间可预约时段的 segment（下单必需）")]
    Slots {
        #[arg(long, help = "房间 ID，见 seat areas")]
        area: String,
        #[arg(long, help = "学号")]
        account: String,
        #[arg(long, help = "设备 ID，缺省为本机标识")]
        device: Option<String>,
    },
    #[command(about = "某房间在某时段的座位")]
    Seats {
        #[arg(long, help = "房间 ID，见 seat areas")]
        area: String,
        #[arg(long, help = "日期 YYYY-MM-DD，缺省为今天")]
        day: Option<String>,
        #[arg(long, default_value = "07:30", help = "开始时间 HH:MM")]
        start: String,
        #[arg(long, default_value = "22:30", help = "结束时间 HH:MM")]
        end: String,
        #[arg(long, help = "学号")]
        account: String,
        #[arg(long, help = "设备 ID，缺省为本机标识")]
        device: Option<String>,
    },
    #[command(about = "当前预约")]
    Bookings {
        #[arg(long, help = "日期 YYYY-MM-DD，缺省为今天")]
        day: Option<String>,
        #[arg(long, default_value = "07:30", help = "开始时间 HH:MM")]
        start: String,
        #[arg(long, default_value = "22:30", help = "结束时间 HH:MM")]
        end: String,
        #[arg(long, help = "学号")]
        account: String,
        #[arg(long, help = "设备 ID，缺省为本机标识")]
        device: Option<String>,
    },
    #[command(about = "提交预约（不加 --yes 只校验，不真正下单）")]
    Book {
        #[arg(long, help = "座位 ID，见 seat seats")]
        seat: String,
        #[arg(long, help = "时段 segment，见 seat slots")]
        segment: String,
        #[arg(long, help = "日期 YYYY-MM-DD，缺省为明天")]
        day: Option<String>,
        #[arg(long, default_value = "07:30", help = "开始时间 HH:MM")]
        start: String,
        #[arg(long, default_value = "22:30", help = "结束时间 HH:MM")]
        end: String,
        #[arg(long, help = "确实提交预约")]
        yes: bool,
        #[arg(long, help = "学号")]
        account: String,
        #[arg(long, help = "设备 ID，缺省为本机标识")]
        device: Option<String>,
    },
    #[command(about = "取消预约")]
    Cancel {
        #[arg(long, help = "预约 ID，见 seat bookings")]
        id: String,
        #[arg(long, help = "确实取消")]
        yes: bool,
        #[arg(long, help = "学号")]
        account: String,
        #[arg(long, help = "设备 ID，缺省为本机标识")]
        device: Option<String>,
    },
}

#[derive(Subcommand)]
enum SsoCommand {
    #[command(about = "列出可跳转的业务系统")]
    List,
    #[command(about = "生成指定业务系统的免登录地址")]
    Url {
        #[arg(help = "业务标识，见 `sso list`")]
        service: String,
        #[arg(long)]
        account: String,
        #[arg(long)]
        device: Option<String>,
    },
}

#[tokio::main]
async fn main() -> ExitCode {
    let args = Arguments::parse();
    let json = args.json;
    match run(args).await {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(2),
        Err(error) => {
            if json {
                println!("{}", json!({ "ok": false, "error": error.to_string() }));
            } else {
                eprintln!("{error}");
            }
            ExitCode::FAILURE
        }
    }
}

async fn run(args: Arguments) -> Result<bool, Box<dyn std::error::Error>> {
    let json = args.json;
    #[cfg(target_os = "linux")]
    if let Command::EncryptCredential { file } = args.command {
        return encrypt_credential(file);
    }
    if let Command::Ac { command } = args.command {
        return run_ac(command, json).await;
    }
    if let Command::Card { command } = args.command {
        return run_card(command, json).await;
    }
    if let Command::Eas { command } = args.command {
        return run_eas(command, json).await;
    }
    if let Command::Mail { command } = args.command {
        return run_mail(command, json).await;
    }
    if let Command::Sso { command } = args.command {
        return run_sso(command, json).await;
    }
    if let Command::Library { command } = args.command {
        return run_library(command, json).await;
    }
    if let Command::Sports { command } = args.command {
        return run_sports(command, json).await;
    }
    if let Command::Seat { command } = args.command {
        return run_seat(command, json).await;
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let interface = args.interface.as_deref();
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let interface = None;

    // 需要认证服务器的命令先探测门户；探测失败降级到固定地址。
    let portal = match args.command {
        Command::Discover => {
            let info = discover_portal_info().await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&info)?);
            } else {
                println!("认证页面：{}", info.auth_url);
                println!("认证服务器：{}", info.portal_server_url);
                println!("终端 IP：{}", info.user_ip);
            }
            return Ok(true);
        }
        Command::Status
        | Command::Login
        | Command::Logout
        | Command::Isps
        | Command::Devices { .. } => discover_portal_info().await.ok(),
        Command::Ac { .. } => unreachable!("Ac 已在前面返回"),
        Command::Card { .. } => unreachable!("Card 已在前面返回"),
        Command::Eas { .. } => unreachable!("Eas 已在前面返回"),
        Command::Mail { .. } => unreachable!("Mail 已在前面返回"),
        Command::Sso { .. } => unreachable!("Sso 已在前面返回"),
        Command::Library { .. } => unreachable!("Library 已在前面返回"),
        Command::Sports { .. } => unreachable!("Sports 已在前面返回"),
        Command::Seat { .. } => unreachable!("Seat 已在前面返回"),
        #[cfg(target_os = "linux")]
        Command::Watch | Command::EncryptCredential { .. } => None,
    };

    let client = CampusClient::with_portal(portal.as_ref(), interface)?;

    #[cfg(target_os = "linux")]
    if matches!(args.command, Command::Watch) {
        let directory = env::var_os("CREDENTIALS_DIRECTORY")
            .ok_or("请通过带有 campus-login 凭据的 systemd 用户服务运行 watch。")?;
        let path = PathBuf::from(directory).join("campus-login");
        let secret = Zeroizing::new(
            fs::read_to_string(path).map_err(|_| "无法读取 campus-login 服务凭据。")?,
        );
        let credentials = Credentials::from_json(&secret)?;
        watch(client, credentials).await;
        return Ok(true);
    }

    if let Command::Isps = args.command {
        let isps = client.isps().await?;
        if json {
            println!("{}", serde_json::to_string_pretty(&isps)?);
        } else if isps.is_empty() {
            println!("门户未提供运营商选项（普通校园网账号可直接登录）。");
        } else {
            for isp in isps {
                println!("{}  {}", isp.name, isp.suffix);
            }
        }
        return Ok(true);
    }

    if let Command::Devices { account, ip } = &args.command {
        let ip = match ip {
            Some(ip) => Some(ip.clone()),
            None => discover_portal_info()
                .await
                .ok()
                .map(|info| info.user_ip.to_string()),
        };
        let sessions = client
            .online_sessions(account.as_deref(), ip.as_deref())
            .await?;
        if json {
            println!("{}", serde_json::to_string_pretty(&sessions)?);
        } else if sessions.is_empty() {
            println!("没有在线终端。");
        } else {
            println!("{} 台终端在线：", sessions.len());
            for session in &sessions {
                println!(
                    "  {}  {}  自 {} 起  {}  上行 {} / 下行 {}{}",
                    session.ip,
                    session.mac,
                    session.online_since,
                    format_duration(session.online_seconds),
                    human_bytes(session.uplink_bytes),
                    human_bytes(session.downlink_bytes),
                    if session.is_owner {
                        "  （本机）"
                    } else {
                        ""
                    },
                );
            }
            println!("  注：门户按 AC 分表，其他楼段/网段的终端不出现在本表。");
        }
        return Ok(true);
    }

    let state = client.probe().await?;

    if let Command::Logout = args.command {
        let NetworkState::LoginRequired(session) = &state else {
            if json {
                println!(
                    "{}",
                    json!({ "ok": true, "action": "logout", "skipped": true })
                );
            } else {
                println!("当前无需认证，无需注销。");
            }
            return Ok(true);
        };
        let reply = client.logout(session, PortalEncryption::Plain).await?;
        if json {
            println!("{}", serde_json::to_string_pretty(&reply)?);
        } else {
            println!("注销结果：{}", reply.message);
        }
        return Ok(reply.is_success);
    }

    if matches!(
        (&args.command, &state),
        (Command::Login, NetworkState::LoginRequired(_))
    ) {
        let credentials = prompt_credentials()?;
        match client.probe().await? {
            NetworkState::LoginRequired(session) => {
                client
                    .authenticate(session, &credentials, PortalEncryption::Plain)
                    .await?;
                if json {
                    println!(
                        "{}",
                        json!({ "ok": true, "action": "login", "online": true })
                    );
                } else {
                    println!("校园网认证成功，已验证连通性。");
                }
                return Ok(true);
            }
            state => return Ok(print_state(&state, json)),
        }
    }
    Ok(print_state(&state, json))
}

fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

fn format_duration(seconds: u64) -> String {
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    if hours > 0 {
        format!("{hours}h{minutes:02}m")
    } else {
        format!("{minutes}m")
    }
}

fn print_state(state: &NetworkState, json: bool) -> bool {
    let (status, message) = match state {
        NetworkState::Online => ("online", "网络已连通。"),
        NetworkState::LoginRequired(_) => ("login_required", "郑大校园网需要认证。"),
        NetworkState::OtherPortal => ("other_portal", "当前网络使用其他认证门户。"),
        NetworkState::Unavailable => ("unavailable", "当前网络未通过连通性检查。"),
    };
    if json {
        println!(
            "{}",
            json!({ "ok": true, "status": status, "detail": message })
        );
    } else {
        println!("{message}");
    }
    matches!(state, NetworkState::Online)
}

fn prompt_credentials() -> Result<Credentials, Box<dyn std::error::Error>> {
    if !io::stdin().is_terminal() {
        return Err("请输入账号密码时，请使用交互终端。".into());
    }
    eprint!("校园网账号：");
    let mut account = String::new();
    io::stdin().read_line(&mut account)?;
    let password = rpassword::prompt_password("校园网密码：")?;
    Ok(Credentials::new(account.trim().to_owned(), password)?)
}

/// 本机稳定标识，用作 CAS 设备 ID 的后缀。
fn hostname_id() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "device".to_owned())
}

async fn run_ac(command: AcCommand, json: bool) -> Result<bool, Box<dyn std::error::Error>> {
    use zzu_cas::CasError;

    let prompt_password = || -> Result<String, Box<dyn std::error::Error>> {
        if let Ok(value) = std::env::var("ZZU_CAS_PASSWORD")
            && !value.is_empty()
        {
            return Ok(value);
        }
        if !io::stdin().is_terminal() {
            return Err("输入密码时请使用交互终端，或通过 ZZU_CAS_PASSWORD 提供密码。".into());
        }
        Ok(rpassword::prompt_password("统一身份认证密码：")?)
    };

    match command {
        AcCommand::Login { account, device } => {
            let (client, mfa_hint) = cas_login(account.clone(), device).await?;
            let info = client.user_info().await.ok();
            if json {
                println!(
                    "{}",
                    serde_json::json!({
                        "ok": true,
                        "action": "login",
                        "account": account,
                        "mfa": mfa_hint,
                        "profile": info,
                    })
                );
            } else {
                match &info {
                    Some(p) => println!("已登录：{}（{}）", p.name, p.organization_name),
                    None => println!("已登录统一身份认证。"),
                }
            }
            Ok(true)
        }
        AcCommand::Logout => {
            session::StoredSession::clear();
            if json {
                println!("{}", serde_json::json!({"ok": true, "action": "logout"}));
            } else {
                println!("已清除本地会话存档。");
            }
            Ok(true)
        }
        AcCommand::SendSms { account, device } => {
            let device_id = device.unwrap_or_else(|| format!("zzu-assistant({})", hostname_id()));
            let password = prompt_password()?;
            let client = zzu_cas::CasClient::new(account, password, device_id)?;
            client.detect_mfa().await?;
            let challenge = client.send_sms().await?;
            if json {
                println!("{}", serde_json::to_string(&challenge)?);
            } else {
                println!(
                    "短信已发送至 {}",
                    challenge
                        .secure_phone
                        .unwrap_or_else(|| "已绑定手机".into())
                );
            }
            Ok(true)
        }
        AcCommand::Info { account, device } => {
            let device_id = device.unwrap_or_else(|| format!("zzu-assistant({})", hostname_id()));
            let password = prompt_password()?;
            let client = zzu_cas::CasClient::new(account, password, device_id)?;
            match client.login().await {
                Ok(()) => {}
                Err(CasError::Authentication {
                    kind: zzu_cas::AuthErrorKind::MfaRequired,
                    ..
                }) => {
                    let code = sms_code(&client).await?;
                    client.verify_sms(code.trim()).await?;
                    client.login().await?;
                }
                Err(error) => return Err(error.into()),
            }
            let info = client.user_info().await?;
            if json {
                println!("{}", serde_json::to_string(&info)?);
            } else {
                println!("姓名：{}", info.name);
                println!("身份：{}", info.identity_type_name);
                println!("单位：{}", info.organization_name);
            }
            Ok(true)
        }
        AcCommand::Portrait {
            account,
            device,
            out,
        } => {
            let (client, _) = cas_login(account, device).await?;
            match client.portrait().await? {
                Some(portrait) => {
                    let path = out.unwrap_or_else(|| {
                        PathBuf::from(format!("avatar.{}", portrait.extension()))
                    });
                    std::fs::write(&path, &portrait.bytes)?;
                    if json {
                        println!(
                            "{}",
                            json!({
                                "ok": true,
                                "mediaType": portrait.media_type,
                                "byteLen": portrait.byte_len(),
                                "path": path,
                            })
                        );
                    } else {
                        println!(
                            "头像：{}（{} 字节）→ {}",
                            portrait.media_type,
                            portrait.byte_len(),
                            path.display()
                        );
                    }
                }
                None => {
                    if json {
                        println!("{}", json!({ "ok": true, "portrait": null }));
                    } else {
                        println!("该账号没有设置头像。");
                    }
                }
            }
            Ok(true)
        }
    }
}

/// 取得短信验证码：优先读环境变量，其次发短信并等待终端输入。
async fn sms_code(client: &zzu_cas::CasClient) -> Result<String, Box<dyn std::error::Error>> {
    if let Ok(value) = std::env::var("ZZU_CAS_SMS_CODE")
        && !value.trim().is_empty()
    {
        return Ok(value.trim().to_owned());
    }
    let challenge = client.send_sms().await?;
    let phone = challenge
        .secure_phone
        .unwrap_or_else(|| "已绑定手机".into());
    eprint!("短信已发送至 {phone}，请输入验证码：");
    let mut code = String::new();
    io::stdin().read_line(&mut code)?;
    Ok(code.trim().to_owned())
}

/// 交互输入统一身份认证密码并完成登录；如触发短信 MFA，会提示输入验证码。
///
/// 返回客户端与本次已发送短信的手机号（未触发 MFA 时为 `None`）。
///
/// 流程照抄 TeishuCan 的 `ensureSignedIn`：先用存档令牌，失效了才用密码；
/// 密码登录若被要求 MFA，验证通过后把设备标为受信任，之后同一设备不再要验证码。
async fn cas_login(
    account: String,
    device: Option<String>,
) -> Result<(zzu_cas::CasClient, Option<String>), Box<dyn std::error::Error>> {
    use zzu_cas::CasError;

    let stored = session::StoredSession::load(&account);
    let device_id = device
        .or_else(|| stored.as_ref().map(|saved| saved.device_id.clone()))
        .unwrap_or_else(|| session::device_id_for(&account));

    if let Some(saved) = &stored {
        let client = zzu_cas::CasClient::new(account.clone(), String::new(), device_id.clone())?;
        client.set_tokens(saved.tokens.clone()).await?;
        if client.login().await.is_ok() {
            let _ = session::persist(&client, &account).await;
            return Ok((client, None));
        }
    }

    let password = match std::env::var("ZZU_CAS_PASSWORD") {
        Ok(value) if !value.is_empty() => value,
        _ if io::stdin().is_terminal() => rpassword::prompt_password("统一身份认证密码：")?,
        _ => {
            return Err("非交互环境请通过环境变量 ZZU_CAS_PASSWORD 提供统一身份认证密码。".into());
        }
    };
    let client = zzu_cas::CasClient::new(account.clone(), password, device_id.clone())?;
    let mut mfa_phone = None;
    match client.login().await {
        Ok(()) => {}
        Err(CasError::Authentication {
            kind: zzu_cas::AuthErrorKind::MfaRequired,
            ..
        }) => {
            let code = sms_code(&client).await?;
            client.verify_sms(code.trim()).await?;
            client.login().await?;
            let _ = client.set_device_trust(&device_id, true).await;
            mfa_phone = Some("短信验证码".to_owned());
        }
        Err(error) => return Err(error.into()),
    }
    let _ = session::persist(&client, &account).await;
    Ok((client, mfa_phone))
}

/// 完成统一身份认证并返回校园卡客户端。
async fn card_client(
    account: String,
    device: Option<String>,
) -> Result<zzu_cas::EcardClient, Box<dyn std::error::Error>> {
    let (cas, _) = cas_login(account, device).await?;
    Ok(zzu_cas::EcardClient::new(cas)?)
}

fn parse_transaction_kind(
    text: &str,
) -> Result<zzu_cas::TransactionKind, Box<dyn std::error::Error>> {
    match text {
        "consumption" | "1" => Ok(zzu_cas::TransactionKind::Consumption),
        "recharge" | "2" => Ok(zzu_cas::TransactionKind::Recharge),
        "subsidy" | "3" => Ok(zzu_cas::TransactionKind::Subsidy),
        other => {
            Err(format!("未知的账单类别：{other}（可选 consumption / recharge / subsidy）").into())
        }
    }
}

async fn run_card(command: CardCommand, json: bool) -> Result<bool, Box<dyn std::error::Error>> {
    match command {
        CardCommand::Balance { account, device } => {
            let client = card_client(account, device).await?;
            let balance = client.balance().await?;
            if json {
                println!(
                    "{}",
                    json!({ "ok": true, "action": "balance", "balance": balance })
                );
            } else {
                println!("校园卡余额：{balance:.2} 元");
            }
            Ok(true)
        }
        CardCommand::Energy {
            account,
            device,
            room,
        } => {
            let client = card_client(account, device).await?;
            let account = client.energy_account(room.as_deref()).await?;
            if json {
                println!("{}", serde_json::to_string(&account)?);
            } else {
                match &account.room_name {
                    Some(name) => println!("房间：{}（{}）", account.room, name),
                    None => println!("房间：{}", account.room),
                }
                println!("剩余电量：{:.2} 度", account.remaining_energy);
                if let Some(price) = account.unit_price {
                    println!("电价：{price:.2} 元/度");
                }
                if let Some(balance) = account.electricity_balance {
                    println!("电费余额：{balance:.2} 元");
                }
                if let Some(balance) = account.card_balance {
                    println!("卡余额：{balance:.2} 元");
                }
                if let Some(status) = &account.status {
                    println!("表计状态：{status}");
                }
            }
            Ok(true)
        }
        CardCommand::Rooms {
            account,
            device,
            parent,
        } => {
            let client = card_client(account, device).await?;
            let nodes = client.locations(parent.as_deref().unwrap_or("")).await?;
            if json {
                println!("{}", serde_json::to_string(&nodes)?);
            } else if nodes.is_empty() {
                println!("该层级下没有可选节点。");
            } else {
                for (id, name) in nodes {
                    println!("{id}\t{name}");
                }
            }
            Ok(true)
        }
        CardCommand::Bill {
            account,
            device,
            from,
            to,
            kind,
            page,
            size,
        } => {
            let kind = kind.as_deref().map(parse_transaction_kind).transpose()?;
            let client = card_client(account, device).await?;
            let rows = client
                .transactions(&from, &to, kind, page, Some(size))
                .await?;
            if json {
                println!("{}", serde_json::to_string(&rows)?);
            } else if rows.is_empty() {
                println!("该区间没有账单记录。");
            } else {
                for row in &rows {
                    let refund = if row.is_refund { "（退款）" } else { "" };
                    println!(
                        "{}  {:+8.2}  {}  {}{}",
                        row.time, row.amount, row.merchant_name, row.summary, refund
                    );
                }
            }
            Ok(true)
        }
        CardCommand::Code { account, device } => {
            let client = card_client(account, device).await?;
            let code = client.payment_code().await?;
            if json {
                println!("{}", serde_json::to_string(&code)?);
            } else {
                println!("{}", code.code);
                println!(
                    "余额 {:.2} 元，{} 秒后刷新。",
                    code.balance, code.refresh_seconds
                );
            }
            Ok(true)
        }
        CardCommand::Recharge {
            account,
            device,
            room,
            amount,
            yes,
        } => {
            if !amount.is_finite() || amount <= 0.0 {
                return Err("充值金额必须大于 0。".into());
            }
            let summary = format!("从校园卡余额扣 {amount:.2} 元，充入房间 {room} 的电费账户");
            if !yes {
                if !io::stdin().is_terminal() {
                    return Err("非交互环境需要加 --yes 明确确认扣款。".into());
                }
                eprint!("即将{summary}。输入 yes 确认：");
                let mut reply = String::new();
                io::stdin().read_line(&mut reply)?;
                if reply.trim() != "yes" {
                    if json {
                        println!(
                            "{}",
                            json!({ "ok": false, "action": "recharge", "cancelled": true })
                        );
                    } else {
                        println!("已取消，未发生扣款。");
                    }
                    return Ok(false);
                }
            }
            let client = card_client(account, device).await?;
            if !io::stdin().is_terminal() {
                return Err("输入校园卡支付密码时请使用交互终端。".into());
            }
            let password = rpassword::prompt_password("校园卡支付密码：")?;
            let result = client.recharge_energy(&password, amount, &room).await?;
            if json {
                println!("{}", serde_json::to_string(&result)?);
            } else {
                println!(
                    "充值成功：房间 {} 已充入 {:.2} 元。",
                    result.room, result.amount
                );
            }
            Ok(true)
        }
    }
}

/// 完成统一身份认证并返回教务客户端。
async fn eas_client(
    account: String,
    device: Option<String>,
) -> Result<zzu_cas::EasClient, Box<dyn std::error::Error>> {
    let (cas, _) = cas_login(account, device).await?;
    Ok(zzu_cas::EasClient::new(cas)?)
}

const WEEKDAYS: [&str; 7] = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];

/// 上游课表里的正常状态（未完成 / 已结束等），打印时不额外标注。
fn is_normal_state(state: &str) -> bool {
    matches!(
        state.trim(),
        "正常" | "未完成" | "已结束" | "已完成" | "pending" | "completed"
    )
}

fn weekday_name(weekday: Option<u8>) -> String {
    weekday
        .and_then(|day| WEEKDAYS.get(usize::from(day).wrapping_sub(1)))
        .copied()
        .unwrap_or("周?")
        .to_string()
}

#[allow(clippy::needless_return)]
async fn run_eas(command: EasCommand, json: bool) -> Result<bool, Box<dyn std::error::Error>> {
    match command {
        EasCommand::Elect { command } => return run_elect(command, json).await,
        EasCommand::Semesters { account, device } => {
            let client = eas_client(account, device).await?;
            let semesters = client.semesters().await?;
            if json {
                println!("{}", serde_json::to_string(&semesters)?);
            } else if semesters.is_empty() {
                println!("没有查询到可见学期。");
            } else {
                for semester in &semesters {
                    let range = match (&semester.start_date, &semester.end_date) {
                        (Some(start), Some(end)) => format!("{start} ~ {end}"),
                        _ => "日期未知".to_string(),
                    };
                    println!(
                        "{}  {}（{}，{} 周）",
                        semester.id,
                        semester.name_zh,
                        range,
                        semester.week_indices.len()
                    );
                }
            }
            Ok(true)
        }
        EasCommand::Timetable {
            account,
            device,
            semester,
            week,
            experiments,
        } => {
            let client = eas_client(account, device).await?;
            let mut sessions = client.timetable(semester, experiments).await?;
            if let Some(target) = week {
                sessions.retain(|session| session.week_index == Some(target));
            }
            if json {
                println!("{}", serde_json::to_string(&sessions)?);
            } else if sessions.is_empty() {
                println!("没有符合条件的课程。");
            } else {
                let mut last_week: Option<u32> = None;
                for session in &sessions {
                    if session.week_index != last_week {
                        last_week = session.week_index;
                        match last_week {
                            Some(week) => println!("\n第 {week} 周"),
                            None => println!(),
                        }
                    }
                    let units = match (session.start_unit, session.end_unit) {
                        (Some(start), Some(end)) => format!("{start}-{end}节"),
                        _ => "节次未知".to_string(),
                    };
                    let clock = match (&session.start_time, &session.end_time) {
                        (Some(start), Some(end)) => format!("{start}-{end}"),
                        _ => String::new(),
                    };
                    let mut line = format!(
                        "  {} {units} {clock} {}",
                        weekday_name(session.weekday),
                        session.course_name
                    );
                    if let Some(place) = &session.place {
                        line.push_str(&format!(" @{place}"));
                    }
                    if let Some(teacher) = &session.teacher {
                        line.push_str(&format!(" {teacher}"));
                    }
                    if let Some(state) = &session.state
                        && !is_normal_state(state)
                    {
                        line.push_str(&format!(" [{state}]"));
                    }
                    println!("{}", line.trim_end());
                }
            }
            Ok(true)
        }
        EasCommand::Ics {
            account,
            device,
            semester,
            output,
            reminder,
            calendar_name,
        } => {
            let client = eas_client(account, device).await?;
            let options = zzu_cas::IcsOptions {
                calendar_name,
                reminder_minutes: reminder,
            };
            let text = client.timetable_ics_with(semester, &options).await?;
            match output {
                Some(path) => {
                    std::fs::write(&path, &text)?;
                    println!("已写入 {}（{} 字节）", path.display(), text.len());
                }
                None => print!("{text}"),
            }
            Ok(true)
        }
        EasCommand::Grades {
            account,
            device,
            semester,
        } => {
            let client = eas_client(account, device).await?;
            let mut grades = client.grades().await?;
            if let Some(keyword) = &semester {
                grades.retain(|grade| {
                    grade
                        .semester
                        .as_deref()
                        .is_some_and(|name| name.contains(keyword))
                });
            }
            if json {
                println!("{}", serde_json::to_string(&grades)?);
            } else if grades.is_empty() {
                println!("没有符合条件的成绩。");
            } else {
                for grade in &grades {
                    println!(
                        "{}  {}  {} 学分  {}  绩点 {}",
                        grade.semester.as_deref().unwrap_or("学期未知"),
                        grade.course_name,
                        grade
                            .credits
                            .map(|value| format!("{value}"))
                            .unwrap_or_else(|| "-".into()),
                        grade.score.as_deref().unwrap_or("-"),
                        grade
                            .gp
                            .map(|value| format!("{value:.2}"))
                            .unwrap_or_else(|| "-".into()),
                    );
                }
            }
            Ok(true)
        }
        EasCommand::Exams { account, device } => {
            let client = eas_client(account, device).await?;
            let exams = client.exams().await?;
            if json {
                println!("{}", serde_json::to_string(&exams)?);
            } else if exams.is_empty() {
                println!("没有待考安排。");
            } else {
                for exam in &exams {
                    let when = match (&exam.date, &exam.start_time, &exam.end_time) {
                        (Some(date), Some(start), Some(end)) => {
                            format!("{date} {start}-{end}")
                        }
                        (Some(date), _, _) => date.clone(),
                        _ => "时间待定".to_string(),
                    };
                    let mut line = format!("{when}  {}", exam.course_name);
                    if let Some(place) = &exam.place {
                        line.push_str(&format!(" @{place}"));
                    }
                    if let Some(seat) = &exam.seat_number {
                        line.push_str(&format!(" 座位 {seat}"));
                    }
                    println!("{line}");
                }
            }
            Ok(true)
        }
        EasCommand::ClassroomOptions { account, device } => {
            let client = eas_client(account, device).await?;
            let catalog = client.classroom_catalog().await?;
            if json {
                println!("{}", serde_json::to_string(&catalog)?);
            } else {
                println!("校区：");
                for campus in &catalog.campuses {
                    println!("  {:>4}  {}", campus.id, campus.name);
                }
                println!("楼栋：");
                for building in &catalog.buildings {
                    let campus = building
                        .parent_id
                        .map(|id| format!("（校区 #{id}）"))
                        .unwrap_or_default();
                    println!("  {:>4}  {}{campus}", building.id, building.name);
                }
                println!("房型：");
                for room_type in &catalog.room_types {
                    println!("  {:>4}  {}", room_type.id, room_type.name);
                }
                let floors: Vec<String> = catalog
                    .floors
                    .iter()
                    .map(|floor| floor.to_string())
                    .collect();
                println!("楼层：{}", floors.join(", "));
                println!("节次：");
                for unit in &catalog.units {
                    let clock = match (&unit.start_time, &unit.end_time) {
                        (Some(start), Some(end)) => format!("{start}-{end}"),
                        _ => "-".to_string(),
                    };
                    println!("  {:>2}  {}  {}", unit.index, unit.name, clock);
                }
            }
            Ok(true)
        }
        EasCommand::Classrooms {
            account,
            device,
            date,
            campus,
            buildings,
            building_name,
            room_types,
            floors,
            min_seats,
            max_seats,
            free,
            all,
            page,
            size,
        } => {
            let client = eas_client(account, device).await?;
            let mut query = zzu_cas::ClassroomQuery::new(date.unwrap_or_else(zzu_cas::today));
            query.campus_id = campus;
            let mut building_ids = buildings;
            if !building_name.is_empty() {
                let catalog = client.classroom_catalog().await?;
                for name in &building_name {
                    let matched = catalog.building_ids_by_name(name, campus);
                    if matched.is_empty() {
                        return Err(format!(
                            "没有找到名称包含「{}」的楼栋（可用 `eas classroom-options` 查看）。",
                            name.trim()
                        )
                        .into());
                    }
                    for id in matched {
                        if !building_ids.contains(&id) {
                            building_ids.push(id);
                        }
                    }
                }
            }
            query.building_ids = building_ids;
            query.room_type_ids = room_types;
            query.floors = floors;
            query.min_seats = min_seats;
            query.max_seats = max_seats;
            query.page = page;
            query.page_size = size;

            let zzu_cas::ClassroomPage {
                items,
                page: page_no,
                page_size,
                total_items,
                total_pages,
            } = client.classroom_search(&query, free, all).await?;

            if json {
                println!(
                    "{}",
                    json!({
                        "date": query.date,
                        "page": page_no,
                        "pageSize": page_size,
                        "totalItems": total_items,
                        "totalPages": total_pages,
                        "items": items,
                    })
                );
            } else if items.is_empty() {
                println!("没有符合条件的教室。");
            } else {
                for room in &items {
                    let status = if room.is_free() {
                        "空闲".to_string()
                    } else {
                        room.occupations
                            .iter()
                            .map(|occupation| {
                                let clock = match (&occupation.start_time, &occupation.end_time) {
                                    (Some(start), Some(end)) => format!("{start}-{end}"),
                                    _ => "时段未知".to_string(),
                                };
                                let name = occupation
                                    .activity_name
                                    .clone()
                                    .unwrap_or_else(|| "占用".to_string());
                                format!("{clock} {name}")
                            })
                            .collect::<Vec<_>>()
                            .join("；")
                    };
                    let campus = room
                        .campus
                        .as_ref()
                        .map(|campus| format!(" {campus}"))
                        .unwrap_or_default();
                    println!("{}  {}{}  {}", room.id, room.name, campus, status);
                }
                if all {
                    println!("\n共 {} 间（已抓取全部页）", items.len());
                } else {
                    println!(
                        "\n共 {total_items} 间，第 {}/{} 页",
                        query.page,
                        total_pages.max(1)
                    );
                }
            }
            Ok(true)
        }
        EasCommand::Plan {
            account,
            device,
            code,
        } => {
            let client = eas_client(account, device).await?;
            let mut plans = client.program_completion().await?;
            if let Some(code) = &code {
                plans.retain(|plan| &plan.cultivate_code == code);
            }
            if json {
                println!("{}", serde_json::to_string(&plans)?);
            } else if plans.is_empty() {
                println!("没有查询到培养方案。");
            } else {
                for plan in &plans {
                    println!("{}（{}）", plan.cultivate_name, plan.cultivate_code);
                    match (plan.required_credits, plan.progress_percent()) {
                        (Some(required), Some(percent)) => println!(
                            "  学分 {:.1}/{required:.1}（{percent}%），在修 {:.1}",
                            plan.passed_credits, plan.taking_credits
                        ),
                        _ => println!(
                            "  已通过 {:.1} 学分，在修 {:.1}",
                            plan.passed_credits, plan.taking_credits
                        ),
                    }
                    for module in &plan.modules {
                        print_plan_module(module, 1);
                    }
                    if !plan.out_of_plan_courses.is_empty() {
                        println!("  方案外课程 {} 门", plan.out_of_plan_courses.len());
                    }
                }
            }
            Ok(true)
        }
        EasCommand::Transcript {
            account,
            device,
            format,
            output,
        } => {
            let client = eas_client(account, device).await?;
            let transcript = client.transcript().await?;
            let format = format.trim().to_ascii_lowercase();
            if !matches!(format.as_str(), "text" | "json" | "html" | "csv") {
                return Err(format!("未知输出格式：{format}（可选 text/json/html/csv）").into());
            }
            if format == "html" || format == "csv" {
                let text = if format == "html" {
                    transcript.render_html("郑州大学本科成绩单", &zzu_cas::today())
                } else {
                    transcript.render_csv()
                };
                match output.as_deref() {
                    Some(path) if !path.is_empty() && path != "-" => {
                        std::fs::write(path, text.as_bytes())?;
                        if json {
                            println!(
                                "{}",
                                json!({ "file": path, "format": format, "bytes": text.len() })
                            );
                        } else {
                            println!("已写入 {path}（{format}，{} 字节）", text.len());
                        }
                    }
                    _ => print!("{text}"),
                }
                return Ok(true);
            }
            if json || format == "json" {
                println!("{}", serde_json::to_string(&transcript)?);
            } else {
                match transcript.rank {
                    Some(rank) => println!(
                        "累计绩点 {}，专业年级排名 {}/{}",
                        fmt_gpa(transcript.gpa),
                        rank.rank,
                        rank.total
                    ),
                    None => println!("累计绩点 {}", fmt_gpa(transcript.gpa)),
                }
                println!("已通过学分 {:.1}", transcript.earned_credits);
                for semester in &transcript.semesters {
                    println!();
                    println!("{}（{}）", semester.name, semester.code);
                    if let Some(gpa) = semester.gpa {
                        println!("  学期绩点 {gpa:.2}，计绩点学分 {:.1}", semester.credits);
                    }
                    for course in &semester.courses {
                        let mut flags = String::new();
                        if course.retake {
                            flags.push_str(" 重修");
                        }
                        if course.state != "normal" {
                            flags.push(' ');
                            flags.push_str(&course.state);
                        }
                        println!(
                            "  {:<14} {:<26} {:>4.1} 学分  成绩 {:>5}  绩点 {}{flags}",
                            course.course_code,
                            course.course_name,
                            course.credits.unwrap_or(0.0),
                            course.score.as_deref().unwrap_or("—"),
                            fmt_gpa(course.grade_point)
                        );
                        if let Some(detail) = &course.detail {
                            println!("      构成：{detail}");
                        }
                    }
                }
            }
            Ok(true)
        }
        EasCommand::Apps => {
            let items: Vec<serde_json::Value> = zzu_cas::EasApp::ALL
                .iter()
                .map(|app| json!({ "key": app.key(), "label": app.label() }))
                .collect();
            if json {
                println!("{}", serde_json::to_string(&items)?);
            } else {
                for app in zzu_cas::EasApp::ALL {
                    println!("{:<22} {}", app.key(), app.label());
                }
            }
            Ok(true)
        }
        EasCommand::AppUrl {
            app,
            account,
            device,
        } => {
            let app = zzu_cas::EasApp::from_key(&app)
                .ok_or_else(|| format!("未知教务页面：{app}（用 `eas apps` 查看）"))?;
            let (cas, _) = cas_login(account, device).await?;
            let url = cas.eas_app_url(app).await?;
            if json {
                println!(
                    "{}",
                    json!({ "app": app.key(), "label": app.label(), "url": url })
                );
            } else {
                println!("{}：{url}", app.label());
            }
            Ok(true)
        }
    }
}

/// 成绩、绩点一类的可选数值统一按两位小数展示。
fn fmt_gpa(value: Option<f64>) -> String {
    value.map_or_else(|| "—".to_string(), |value| format!("{value:.2}"))
}

/// 完成统一身份认证并返回邮箱客户端。
async fn mail_client(
    account: String,
    device: Option<String>,
) -> Result<zzu_cas::MailClient, Box<dyn std::error::Error>> {
    let (cas, _) = cas_login(account, device).await?;
    Ok(zzu_cas::MailClient::new(cas)?)
}

async fn run_mail(command: MailCommand, json: bool) -> Result<bool, Box<dyn std::error::Error>> {
    match command {
        MailCommand::Unread { account, device } => {
            let client = mail_client(account, device).await?;
            let count = client.unread_count().await?;
            if json {
                println!("{}", json!({ "unread": count }));
            } else {
                println!("收件箱未读：{count} 封");
            }
            Ok(true)
        }
        MailCommand::List {
            account,
            device,
            page,
            size,
        } => {
            let client = mail_client(account, device).await?;
            let result = client.messages(page, size).await?;
            if json {
                println!("{}", serde_json::to_string(&result)?);
            } else if result.items.is_empty() {
                println!("收件箱没有邮件。");
            } else {
                for message in &result.items {
                    let marker = if message.is_read { "  " } else { "● " };
                    let attachment = if message.has_attachment {
                        " [附件]"
                    } else {
                        ""
                    };
                    println!(
                        "{marker}{}  {}  {}{attachment}",
                        message.received_time, message.from, message.subject
                    );
                }
                println!(
                    "\n共 {} 封，第 {}/{} 页",
                    result.total_items,
                    result.page,
                    result.total_pages.max(1)
                );
            }
            Ok(true)
        }
        MailCommand::Url { account, device } => {
            let client = mail_client(account, device).await?;
            let url = client.webmail_url().await?;
            if json {
                println!("{}", json!({ "url": url }));
            } else {
                println!("{url}");
            }
            Ok(true)
        }
        MailCommand::Read {
            account,
            device,
            id,
            folder,
            out,
        } => {
            let client = mail_client(account, device).await?;
            let detail = client.message(folder, &id).await?;
            if json {
                println!("{}", serde_json::to_string(&detail)?);
            } else {
                println!("主题：{}", detail.subject);
                println!("发件人：{}", detail.from.join("，"));
                println!("收件人：{}", detail.to.join("，"));
                if !detail.cc.is_empty() {
                    println!("抄送：{}", detail.cc.join("，"));
                }
                if let Some(time) = &detail.sent_time {
                    println!("时间：{time}");
                }
                if detail.attachments.is_empty() {
                    println!("附件：无");
                } else {
                    println!("附件：{} 个", detail.attachments.len());
                    for attachment in &detail.attachments {
                        println!(
                            "  [{}] {}（{}，约 {} KB）",
                            attachment.id,
                            attachment.filename,
                            attachment.content_type,
                            attachment.estimate_size / 1024
                        );
                    }
                }
                let body = detail
                    .text
                    .as_deref()
                    .filter(|text| !text.trim().is_empty())
                    .or(detail.html.as_deref())
                    .unwrap_or("（正文为空）");
                match out {
                    Some(path) => {
                        std::fs::write(&path, body)?;
                        println!("正文已写入 {}", path.display());
                    }
                    None => {
                        println!("—— 正文 ——");
                        println!("{body}");
                    }
                }
            }
            Ok(true)
        }
        MailCommand::Download {
            account,
            device,
            id,
            folder,
            attachment,
            out,
        } => {
            let client = mail_client(account, device).await?;
            let (meta, bytes) = client.attachment(folder, &id, attachment).await?;
            let path = out.unwrap_or_else(|| PathBuf::from(&meta.filename));
            std::fs::write(&path, &bytes)?;
            if json {
                println!(
                    "{}",
                    json!({
                        "file": path.display().to_string(),
                        "filename": meta.filename,
                        "contentType": meta.content_type,
                        "bytes": bytes.len(),
                    })
                );
            } else {
                println!(
                    "已保存 {}（{}，{} 字节）",
                    path.display(),
                    meta.filename,
                    bytes.len()
                );
            }
            Ok(true)
        }
        MailCommand::Send {
            account,
            device,
            to,
            cc,
            subject,
            body,
            body_file,
            html,
            dry_run,
            yes,
        } => {
            let text = match (body, body_file.as_deref()) {
                (Some(text), _) => text,
                (None, Some("-")) => {
                    let mut stdin = io::stdin();
                    let mut buffer = String::new();
                    io::Read::read_to_string(&mut stdin, &mut buffer)?;
                    buffer
                }
                (None, Some(path)) => std::fs::read_to_string(path)?,
                (None, None) => return Err("需要 --body 或 --body-file".into()),
            };
            let draft = zzu_cas::MailDraft {
                to,
                cc,
                subject,
                body_text: text,
                html,
            };
            draft.validate()?;
            let summary = draft.summary();
            if dry_run {
                if json {
                    println!("{}", serde_json::to_string(&summary)?);
                } else {
                    println!("收件人：{}", summary.to.join("，"));
                    if !summary.cc.is_empty() {
                        println!("抄送：{}", summary.cc.join("，"));
                    }
                    println!("主题：{}", summary.subject);
                    println!(
                        "正文：{} 字符（{}）",
                        summary.body_chars, summary.content_type
                    );
                    println!("（--dry-run：未发送；去掉该参数并加 --yes 才会真实投递）");
                }
                return Ok(true);
            }
            if !yes {
                if !io::stdin().is_terminal() {
                    return Err("非交互环境需要加 --yes 明确确认发信。".into());
                }
                eprint!(
                    "即将向 {} 发送「{}」。输入 yes 确认：",
                    summary.to.join("，"),
                    summary.subject
                );
                let mut reply = String::new();
                io::stdin().read_line(&mut reply)?;
                if reply.trim() != "yes" {
                    if json {
                        println!(
                            "{}",
                            json!({ "ok": false, "action": "mail_send", "cancelled": true })
                        );
                    } else {
                        println!("已取消，未发送。");
                    }
                    return Ok(false);
                }
            }
            let client = mail_client(account, device).await?;
            let receipt = client.send(&draft).await?;
            if json {
                println!("{}", serde_json::to_string(&receipt)?);
            } else {
                match receipt.message_id {
                    Some(id) => println!("已发送，邮件编号 {id}"),
                    None => println!("已发送。"),
                }
            }
            Ok(true)
        }
    }
}

async fn run_library(
    command: LibraryCommand,
    json: bool,
) -> Result<bool, Box<dyn std::error::Error>> {
    match command {
        LibraryCommand::Borrow {
            account,
            device,
            page,
            size,
        } => {
            let library = library_client(account, device).await?;
            let history = library.borrow_history(page, Some(size)).await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&history)?);
            } else if history.items.is_empty() {
                println!("没有借阅记录（第 {page} 页）");
            } else {
                println!(
                    "借阅记录：第 {} 页，每页 {} 条，共 {} 条",
                    history.page, history.page_size, history.total
                );
                for record in &history.items {
                    let returned = if record.return_time.trim().is_empty()
                        || record.return_time.trim() == "-"
                    {
                        "未还".to_string()
                    } else {
                        format!("已还 {}", record.return_time)
                    };
                    println!(
                        "  {}（{}） 借出 {}  {}",
                        record.book_title, record.author, record.loan_date, returned
                    );
                }
            }
        }
        LibraryCommand::Stats { account, device } => {
            let library = library_client(account, device).await?;
            let stats = library.loan_stats().await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&stats)?);
            } else {
                println!("{stats}");
            }
        }
    }
    Ok(true)
}

async fn run_seat(command: SeatCommand, json: bool) -> Result<bool, Box<dyn std::error::Error>> {
    match command {
        SeatCommand::Premises {
            account,
            device,
            day,
        } => {
            let client = seat_client(account, device).await?;
            let day = day.unwrap_or_else(zzu_cas::today);
            let premises = client.premises(&day).await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&premises)?);
            } else {
                println!("{day} 的场馆（共 {} 个）：", premises.len());
                for item in &premises {
                    println!(
                        "  {:<6} {:<16} 总 {} 空闲 {}",
                        item.id, item.name, item.total, item.free
                    );
                }
            }
        }
        SeatCommand::Areas {
            premises,
            account,
            device,
            day,
        } => {
            let client = seat_client(account, device).await?;
            let day = day.unwrap_or_else(zzu_cas::today);
            let areas = client.areas(&premises, &day).await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&areas)?);
            } else if areas.is_empty() {
                println!("该场馆没有可选房间。");
            } else {
                for item in &areas {
                    println!(
                        "  {:<6} {:<20} {} 总 {} 空闲 {}",
                        item.id, item.name, item.storey, item.total, item.free
                    );
                }
            }
        }
        SeatCommand::Slots {
            area,
            account,
            device,
        } => {
            let client = seat_client(account, device).await?;
            let slots = client.slots(&area).await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&slots)?);
            } else if slots.is_empty() {
                println!("没有可预约时段。");
            } else {
                for slot in &slots {
                    let state = if slot.open { "可约" } else { "已满" };
                    println!(
                        "  segment {}  {}–{}  {}",
                        slot.id, slot.start, slot.end, state
                    );
                }
            }
        }
        SeatCommand::Seats {
            area,
            day,
            start,
            end,
            account,
            device,
        } => {
            let client = seat_client(account, device).await?;
            let day = day.unwrap_or_else(zzu_cas::today);
            let seats = client.seats(&area, &day, &start, &end).await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&seats)?);
            } else if seats.is_empty() {
                println!("该时段没有空闲座位。");
            } else {
                println!("{day} {start}–{end} 空闲座位（共 {} 个）：", seats.len());
                for seat in &seats {
                    println!("  {:<8} {:<10} {}", seat.id, seat.no, seat.area_name);
                }
            }
        }
        SeatCommand::Bookings {
            day,
            start,
            end,
            account,
            device,
        } => {
            let client = seat_client(account, device).await?;
            let day = day.unwrap_or_else(zzu_cas::today);
            let bookings = client.bookings(&day, &start, &end).await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&bookings)?);
            } else if bookings.is_empty() {
                println!("{day} 没有预约，也没有收藏的座位。");
            } else {
                for booking in &bookings {
                    if booking.id.is_empty() {
                        println!(
                            "  收藏  座位 {}（id {}）  {}  日期码 {}",
                            booking.seat_no, booking.seat_id, booking.area_name, booking.day_code
                        );
                    } else {
                        println!(
                            "  预约 {}  座位 {}（id {}）  {}  日期码 {}",
                            booking.id,
                            booking.seat_no,
                            booking.seat_id,
                            booking.area_name,
                            booking.day_code
                        );
                    }
                }
            }
        }
        SeatCommand::Book {
            seat,
            segment,
            day,
            start,
            end,
            yes,
            account,
            device,
        } => {
            let reservation = zzu_cas::SeatReservation {
                seat_id: seat,
                segment,
                day: day.unwrap_or_else(zzu_cas::tomorrow),
                start,
                end,
            };
            if json && !yes {
                println!("{}", serde_json::to_string_pretty(&reservation)?);
                println!("未提交：加 --yes 才会真正下单。");
                return Ok(true);
            }
            if !yes {
                println!(
                    "将预约座位 {}，{} {}–{}（segment {}）。确认无误后加 --yes 提交。",
                    reservation.seat_id,
                    reservation.day,
                    reservation.start,
                    reservation.end,
                    reservation.segment
                );
                return Ok(true);
            }
            let client = seat_client(account, device).await?;
            client.reserve(&reservation).await?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string(&json!({ "booked": true, "reservation": reservation }))?
                );
            } else {
                println!(
                    "预约成功：座位 {}，{} {}–{}。",
                    reservation.seat_id, reservation.day, reservation.start, reservation.end
                );
            }
        }
        SeatCommand::Cancel {
            id,
            yes,
            account,
            device,
        } => {
            if !yes {
                println!("将取消预约 {id}。确认后加 --yes 提交。");
                return Ok(true);
            }
            let client = seat_client(account, device).await?;
            client.cancel(&id).await?;
            if json {
                println!("{}", serde_json::to_string(&json!({ "cancelled": id }))?);
            } else {
                println!("已取消预约 {id}。");
            }
        }
    }
    Ok(true)
}

/// 完成统一身份认证并返回座位预约客户端。
async fn seat_client(
    account: String,
    device: Option<String>,
) -> Result<zzu_cas::SeatClient, Box<dyn std::error::Error>> {
    if let Ok(token) = std::env::var("ZZU_SEAT_TOKEN")
        && !token.trim().is_empty()
    {
        let cas =
            zzu_cas::CasClient::new(account, String::new(), device.unwrap_or_else(hostname_id))?;
        let client = zzu_cas::SeatClient::new(cas);
        client.set_token(token.trim().to_owned());
        return Ok(client);
    }
    let (cas, _) = cas_login(account, device).await?;
    let client = zzu_cas::SeatClient::new(cas);
    client.login().await?;
    Ok(client)
}

/// 完成统一身份认证并返回图书馆客户端。
async fn library_client(
    account: String,
    device: Option<String>,
) -> Result<zzu_cas::LibraryClient, Box<dyn std::error::Error>> {
    let (cas, _) = cas_login(account.clone(), device).await?;
    let library = zzu_cas::LibraryClient::new(account, "")?;
    library.login_with_token(&cas).await?;
    Ok(library)
}

async fn run_sso(command: SsoCommand, json: bool) -> Result<bool, Box<dyn std::error::Error>> {
    match command {
        SsoCommand::List => {
            if json {
                let items: Vec<serde_json::Value> = zzu_cas::Service::ALL
                    .iter()
                    .map(|service| json!({ "key": service.key(), "label": service.label() }))
                    .collect();
                println!("{}", serde_json::to_string(&items)?);
            } else {
                for service in zzu_cas::Service::ALL {
                    println!("{:<26} {}", service.key(), service.label());
                }
            }
            Ok(true)
        }
        SsoCommand::Url {
            service,
            account,
            device,
        } => {
            let service = zzu_cas::Service::from_key(&service)
                .ok_or_else(|| format!("未知业务系统：{service}（用 `sso list` 查看）"))?;
            let (cas, _) = cas_login(account, device).await?;
            let url = cas.service_url(service).await?;
            if json {
                println!(
                    "{}",
                    json!({ "service": service.key(), "label": service.label(), "url": url })
                );
            } else {
                println!("{}：{url}", service.label());
            }
            Ok(true)
        }
    }
}

fn print_plan_module(module: &zzu_cas::PlanModule, depth: usize) {
    let indent = "  ".repeat(depth);
    let credits = match (module.required_credits, module.passed_credits) {
        (Some(required), passed) => format!("{passed:.1}/{required:.1}"),
        (None, passed) => format!("{passed:.1}"),
    };
    let kind = module
        .kind
        .clone()
        .unwrap_or_else(|| "未命名模块".to_string());
    println!(
        "{indent}{kind}  {credits} 学分  {}",
        status_label(&module.status)
    );
    for child in &module.children {
        print_plan_module(child, depth + 1);
    }
    for course in &module.courses {
        let score = course.score.clone().unwrap_or_else(|| "-".to_string());
        let credits = course
            .credits
            .map(|credits| format!("{credits:.1}"))
            .unwrap_or_else(|| "-".to_string());
        println!(
            "{indent}  {}  {credits} 学分  {score}  {}",
            course.course_name,
            status_label(&course.status)
        );
    }
}

fn status_label(status: &str) -> &'static str {
    match status {
        "passed" => "已通过",
        "failed" => "未通过",
        "in_progress" => "在修",
        "exempt" => "免修",
        _ => "未修",
    }
}

async fn run_elect(command: ElectCommand, json: bool) -> Result<bool, Box<dyn std::error::Error>> {
    match command {
        ElectCommand::Probe { account, device } => {
            let client = eas_client(account, device).await?;
            let report = client.elect_probe().await?;
            if json {
                println!("{}", serde_json::to_string(&report)?);
            } else {
                println!("选课端点探测（404 = 该端点不存在或未开放）：");
                for line in &report {
                    println!("  {line}");
                }
                println!(
                    "\n链路：CAS → /student/sso/login → /course-selection?token=JWT → course-selection-api。\n选课登录失败多为 window 未开放或令牌过期；窗口期用 `eas elect rounds` 查看轮次。"
                );
            }
            Ok(true)
        }
        ElectCommand::Rounds { account, device } => {
            let client = eas_client(account, device).await?;
            let rounds = client.elect_rounds().await?;
            if json {
                println!("{}", serde_json::to_string(&rounds)?);
            } else if rounds.is_empty() {
                println!("没有可见的选课轮次（通常说明不在选课窗口期）。");
            } else {
                for round in &rounds {
                    let span = match (&round.start_at, &round.end_at) {
                        (Some(start), Some(end)) => format!("{start} ~ {end}"),
                        _ => "时间未知".to_string(),
                    };
                    println!(
                        "{}  {}  {}  {}",
                        round.id,
                        round.name,
                        span,
                        round.status.clone().unwrap_or_default()
                    );
                }
            }
            Ok(true)
        }
        ElectCommand::Courses {
            account,
            device,
            round,
            keyword,
            free,
        } => {
            let client = eas_client(account, device).await?;
            let mut courses = client.elect_courses(&round, keyword.as_deref()).await?;
            if free {
                courses.retain(zzu_cas::ElectCourse::has_seat);
            }
            if json {
                println!("{}", serde_json::to_string(&courses)?);
            } else if courses.is_empty() {
                println!("没有符合条件的课程。");
            } else {
                for course in &courses {
                    let seat = match course.remaining() {
                        Some(left) => format!("{}/{left} 余", course.capacity.unwrap_or(0)),
                        None => "余量未知".to_string(),
                    };
                    let flags = [
                        course.chosen.then_some("已选"),
                        course.conflict.then_some("冲突"),
                    ]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join("/");
                    println!(
                        "{:>8}  {}  {}  {}  {}  {}",
                        course.id,
                        course.name,
                        course.teacher.clone().unwrap_or_default(),
                        course.time_text.clone().unwrap_or_default(),
                        seat,
                        flags
                    );
                }
                println!("\n共 {} 门", courses.len());
            }
            Ok(true)
        }
        ElectCommand::Mine {
            account,
            device,
            round,
        } => {
            let client = eas_client(account, device).await?;
            let courses = client.elect_mine(&round).await?;
            if json {
                println!("{}", serde_json::to_string(&courses)?);
            } else if courses.is_empty() {
                println!("这一轮还没有已选课程。");
            } else {
                for course in &courses {
                    println!(
                        "{:>8}  {}  {}  {}",
                        course.id,
                        course.name,
                        course.teacher.clone().unwrap_or_default(),
                        course.time_text.clone().unwrap_or_default()
                    );
                }
            }
            Ok(true)
        }
        ElectCommand::Take {
            account,
            device,
            round,
            course,
            yes,
        } => {
            if !yes && !confirm(&format!("确认选课 course={course} round={round}?"))? {
                println!("已取消。");
                return Ok(true);
            }
            let client = eas_client(account, device).await?;
            let outcome = client.elect_take(&round, &course).await?;
            if json {
                println!("{}", serde_json::to_string(&outcome)?);
            } else if outcome.ok {
                println!("选课成功：{}", outcome.message);
            } else {
                println!(
                    "选课失败（{}）：{}",
                    outcome.code.clone().unwrap_or_default(),
                    outcome.message
                );
            }
            Ok(true)
        }
        ElectCommand::Drop {
            account,
            device,
            round,
            course,
            yes,
        } => {
            if !yes && !confirm(&format!("确认退课 course={course} round={round}?"))? {
                println!("已取消。");
                return Ok(true);
            }
            let client = eas_client(account, device).await?;
            let outcome = client.elect_drop(&round, &course).await?;
            if json {
                println!("{}", serde_json::to_string(&outcome)?);
            } else if outcome.ok {
                println!("退课成功：{}", outcome.message);
            } else {
                println!(
                    "退课失败（{}）：{}",
                    outcome.code.clone().unwrap_or_default(),
                    outcome.message
                );
            }
            Ok(true)
        }
        ElectCommand::Grab {
            account,
            device,
            round,
            course,
            keyword,
            interval,
            minutes,
            dry_run,
            yes,
        } => {
            run_elect_grab(
                account, device, round, course, keyword, interval, minutes, dry_run, yes, json,
            )
            .await?;
            Ok(true)
        }
    }
}

/// 抢课主循环：轮询课程列表，目标课程一有名额就提交，成功即停。
#[allow(clippy::too_many_arguments)]
async fn run_elect_grab(
    account: String,
    device: Option<String>,
    round: String,
    course_args: Vec<String>,
    keyword: Option<String>,
    interval: Option<u64>,
    minutes: Option<u64>,
    dry_run: bool,
    yes: bool,
    json: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut targets: Vec<String> = Vec::new();
    for raw in &course_args {
        for part in raw.split(',') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            targets.push(part.to_string());
        }
    }
    if targets.is_empty() && keyword.is_none() {
        eprintln!("请至少给一个 --course 或 --keyword。");
        return Ok(());
    }
    let interval = interval.unwrap_or(800).max(200);
    let deadline =
        std::time::Instant::now() + std::time::Duration::from_secs(minutes.unwrap_or(60) * 60);

    let plan = format!(
        "轮次 {round}，目标课程 {:?}，关键词 {:?}，间隔 {interval}ms，时长 {} 分钟，演练={dry_run}",
        targets,
        keyword,
        minutes.unwrap_or(60)
    );
    if !yes && !dry_run && !confirm(&format!("开始抢课？{plan}"))? {
        println!("已取消。");
        return Ok(());
    }
    log_line(json, &format!("开始抢课：{plan}"));

    let client = eas_client(account, device).await?;
    let mut skip: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut attempts: u64 = 0;
    let mut round_no: u64 = 0;

    while std::time::Instant::now() < deadline {
        round_no += 1;
        let courses = match client.elect_courses(&round, keyword.as_deref()).await {
            Ok(courses) => courses,
            Err(error) => {
                log_line(json, &format!("[{round_no}] 拉取课程失败：{error}"));
                sleep_jitter(interval).await;
                continue;
            }
        };
        let mut picked: Vec<zzu_cas::ElectCourse> = courses
            .into_iter()
            .filter(|item| {
                if !targets.is_empty() {
                    targets.contains(&item.id)
                } else {
                    true
                }
            })
            .filter(|item| !skip.contains(&item.id))
            .collect();
        picked.retain(|item| !item.chosen);
        for course in &picked {
            if course.conflict {
                skip.insert(course.id.clone());
                log_line(
                    json,
                    &format!("[{}] {} {} 时间冲突，跳过", course.id, course.name, ""),
                );
            }
        }
        let ready: Vec<zzu_cas::ElectCourse> = picked
            .iter()
            .filter(|item| !item.conflict && item.has_seat())
            .cloned()
            .collect();
        if ready.is_empty() {
            if round_no.is_multiple_of(20) {
                let brief = picked
                    .iter()
                    .map(|item| {
                        format!(
                            "{}({})",
                            item.name,
                            item.remaining()
                                .map_or("?".to_string(), |left| left.to_string())
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("、");
                log_line(json, &format!("[{round_no}] 暂无名额：{brief}"));
            }
            sleep_jitter(interval).await;
            continue;
        }
        for course in ready {
            if dry_run {
                log_line(
                    json,
                    &format!(
                        "[演练] 可以抢：{} {} 余 {}",
                        course.id,
                        course.name,
                        course.remaining().unwrap_or(0)
                    ),
                );
                skip.insert(course.id.clone());
                continue;
            }
            attempts += 1;
            match client.elect_take(&round, &course.id).await {
                Ok(outcome) if outcome.ok => {
                    log_line(
                        json,
                        &format!("抢到：{} {}（{}）", course.id, course.name, outcome.message),
                    );
                    return Ok(());
                }
                Ok(outcome) => {
                    let message = outcome.message.clone();
                    if message.contains("已选") || message.contains("重复") {
                        log_line(
                            json,
                            &format!("{} 已在选中，视为成功：{message}", course.id),
                        );
                        return Ok(());
                    }
                    if message.contains("冲突") {
                        skip.insert(course.id.clone());
                        log_line(json, &format!("{} 时间冲突，跳过：{message}", course.id));
                    } else {
                        log_line(
                            json,
                            &format!(
                                "[{}] {} 抢课未成功（{}）：{message}",
                                round_no,
                                course.id,
                                outcome.code.clone().unwrap_or_default()
                            ),
                        );
                    }
                }
                Err(error) => {
                    log_line(
                        json,
                        &format!("[{}] {} 请求失败：{error}", round_no, course.id),
                    );
                }
            }
        }
        sleep_jitter(interval).await;
    }
    log_line(
        json,
        &format!("到时仍未抢到（共提交 {attempts} 次）。可以调大 --minutes 或缩小间隔再试。"),
    );
    Ok(())
}

async fn sleep_jitter(interval: u64) {
    let jitter = (interval as f64 * 0.15 * rand_unit()) as u64;
    tokio::time::sleep(std::time::Duration::from_millis(interval + jitter)).await;
}

fn rand_unit() -> f64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.subsec_nanos())
        .unwrap_or(0);
    f64::from(nanos % 1000) / 1000.0
}

fn log_line(json: bool, message: &str) {
    if json {
        println!("{}", serde_json::json!({"ok": true, "log": message}));
    } else {
        println!("{message}");
    }
}

fn confirm(prompt: &str) -> Result<bool, Box<dyn std::error::Error>> {
    use std::io::Write;
    print!("{prompt} [y/N] ");
    std::io::stdout().flush()?;
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    Ok(matches!(line.trim(), "y" | "Y" | "yes" | "YES"))
}

#[cfg(target_os = "linux")]
async fn watch(client: CampusClient, credentials: Credentials) {
    let mut rejected_at: Option<Instant> = None;
    loop {
        match client.probe().await {
            Ok(NetworkState::LoginRequired(session)) => {
                if rejected_at.is_none_or(|rejected| rejected.elapsed() >= REJECTION_COOLDOWN) {
                    match client
                        .authenticate(session, &credentials, PortalEncryption::Plain)
                        .await
                    {
                        Ok(()) => {
                            rejected_at = None;
                            println!("校园网认证成功，已验证连通性。");
                        }
                        Err(error) => {
                            if matches!(error, CampusError::LoginRejected) {
                                rejected_at = Some(Instant::now());
                            }
                            eprintln!("{error}");
                        }
                    }
                }
            }
            Ok(state) => {
                print_state(&state, false);
            }
            Err(error) => eprintln!("{error}"),
        }
        tokio::time::sleep(CHECK_INTERVAL).await;
    }
}

#[cfg(target_os = "linux")]
fn encrypt_credential(file: PathBuf) -> Result<bool, Box<dyn std::error::Error>> {
    use std::{
        fs::OpenOptions,
        io::Write,
        os::unix::fs::OpenOptionsExt,
        process::{Command as ProcessCommand, Stdio},
    };

    if file.symlink_metadata().is_ok() {
        return Err("目标凭据文件已存在，请指定新的文件名。".into());
    }
    let credentials = prompt_credentials()?.to_json();
    let mut encrypt = ProcessCommand::new("systemd-creds")
        .args(["encrypt", "--user", "--name=campus-login", "-", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "无法启动 systemd-creds。")?;
    encrypt
        .stdin
        .take()
        .expect("stdin is piped")
        .write_all(credentials.as_bytes())?;
    let encrypted = encrypt.wait_with_output()?;
    if !encrypted.status.success() || encrypted.stdout.is_empty() {
        return Err("无法生成 systemd 用户凭据。".into());
    }
    OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&file)?
        .write_all(&encrypted.stdout)?;
    println!("已写入加密凭据：{}", file.display());
    Ok(true)
}

/// 完成统一身份认证并返回体育场馆客户端。
async fn sports_client(
    account: String,
    device: Option<String>,
) -> Result<zzu_cas::SportsClient, Box<dyn std::error::Error>> {
    let (cas, _) = cas_login(account, device).await?;
    Ok(zzu_cas::SportsClient::new(cas))
}

async fn run_sports(
    command: SportsCommand,
    json: bool,
) -> Result<bool, Box<dyn std::error::Error>> {
    match command {
        SportsCommand::Venues {
            account,
            device,
            keyword,
        } => {
            let client = sports_client(account, device).await?;
            let venues = client.venues(keyword.as_deref()).await?;
            if json {
                println!("{}", serde_json::to_string(&venues)?);
            } else if venues.is_empty() {
                println!("没有可预约的场馆。");
            } else {
                println!("{:<38} {:<26} {:<6} 位置", "ID", "名称", "余量");
                for venue in &venues {
                    println!(
                        "{:<38} {:<26} {:<6} {}{}",
                        venue.id,
                        venue.name,
                        venue.available,
                        venue.campus,
                        if venue.building.is_empty() {
                            String::new()
                        } else {
                            format!(" / {}", venue.building)
                        }
                    );
                }
                println!("\n共 {} 个场馆。", venues.len());
            }
        }
        SportsCommand::Free {
            account,
            device,
            venue,
            date,
            from_hour,
            to_hour,
        } => {
            let client = sports_client(account, device).await?;
            let date = date.unwrap_or_else(zzu_cas::sports_today);
            let windows = client
                .free_windows(&venue, &date, from_hour, to_hour)
                .await?;
            if json {
                println!("{}", serde_json::to_string(&windows)?);
            } else if windows.is_empty() {
                println!("{date} 无空闲整点时段。");
            } else {
                println!("{date} 空闲时段：");
                for window in &windows {
                    println!("  {} - {}", window.start, window.end);
                }
            }
        }
        SportsCommand::Book {
            account,
            device,
            venue,
            date,
            start,
            end,
            yes,
        } => {
            let client = sports_client(account, device).await?;
            let date = date.unwrap_or_else(zzu_cas::sports_today);
            let result = client.book(&venue, &date, &start, &end, !yes).await?;
            if json {
                println!("{}", serde_json::to_string(&result)?);
            } else if !yes {
                println!(
                    "校验 {date} {start}-{end}：code={} {}",
                    result.code,
                    result.messages.join("; ")
                );
                if result.is_ok() {
                    println!("可用。确认下单请加 --yes。");
                }
            } else if result.is_ok() {
                println!(
                    "预约成功：{date} {start}-{end} {}{}",
                    result
                        .appointment_id
                        .as_deref()
                        .map(|id| format!("ID {id} "))
                        .unwrap_or_default(),
                    result.process_url.unwrap_or_default()
                );
            } else {
                println!("预约失败：{}", result.messages.join("; "));
            }
        }
        SportsCommand::Mine { account, device } => {
            let client = sports_client(account, device).await?;
            let items = client.appointments().await?;
            if json {
                println!("{}", serde_json::to_string(&items)?);
            } else if items.is_empty() {
                println!("暂无场馆预约。");
            } else {
                for item in &items {
                    println!(
                        "{}  {} {} - {}  {}  [{}]",
                        item.appointment_date,
                        item.venue,
                        item.start_time,
                        item.end_time,
                        item.theme,
                        item.id
                    );
                }
            }
        }
        SportsCommand::Cancel {
            account,
            device,
            id,
        } => {
            let client = sports_client(account, device).await?;
            let result = client.cancel(&id).await?;
            if json {
                println!("{}", serde_json::to_string(&result)?);
            } else {
                println!(
                    "取消 {id}：code={} {}",
                    result.code,
                    result.messages.join("; ")
                );
            }
        }
    }
    Ok(true)
}
