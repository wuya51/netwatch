//! Netwatch 原生 GUI 前端（Windows / egui + eframe）
//!
//! 采集层完整复用 netwatch lib（抓包 / 连接 / 接口 / 进程 / 出站基线 / 诊断），
//! 只有渲染层是重新实现的。界面采用 Windows 11 风格的「石墨蓝」深色主题：
//! 蓝灰石板底色、Fluent 蓝强调色、圆角面板与胶囊状态标签；
//! 同时保留终端版真正好用的信息组织方式——等宽数字严格对齐、
//! 紧凑条纹表格、分区标题、实时吞吐趋势图、整屏填满无留白。
//! 配色并不沿用终端的 ANSI 色板：这是原生窗口应用，不是终端仿真。

// Windows 下使用 GUI 子系统：双击启动时不再弹出控制台/PowerShell 窗口。
// TUI 版 (netwatch.exe) 不加此属性，仍需控制台渲染终端界面。
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use eframe::egui;
use netwatch::app::App;
use netwatch::config::NetwatchConfig;
use netwatch::runtime::bootstrap::{self, SessionKind};
use netwatch::sandbox::Mode;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

// ─────────────────────────── 数据快照 ───────────────────────────
// 采集线程 -> GUI 线程只传渲染需要的纯数据，避免把借用/锁带进 egui 立即模式。

#[derive(Clone, Default)]
struct Snapshot {
    interfaces: Vec<IfRow>,
    connections: Vec<ConnRow>,
    packets: Vec<PacketRow>,
    processes: Vec<ProcRow>,
    /// 出站基线：进程 → 目的地树（与 TUI 出站页同一数据源）
    egress_profiles: Vec<EgressProcRow>,
    egress_has_policy: bool,
    egress_violations: Vec<(String, u64)>,
    /// 与 TUI 接口/拓扑/时间线页同源的明细数据
    net: NetMeta,
    topo_peers: Vec<TopoPeer>,
    hops: Vec<HopRow>,
    events: Vec<EventRow>,
    activity: Vec<u64>,
    capture_iface: String,
    tick_count: u64,
    packet_count: usize,
    capture_received: u64,
    capture_drops: u64,
    last_error: Option<String>,
}

#[derive(Clone, Default)]
struct NetMeta {
    hostname: String,
    /// 本机主用 IPv4 与接口名（横向拓扑的 self 节点）
    self_ip: String,
    self_iface: String,
    gateway: String,
    dns: String,
    gateway_rtt: String,
    conn_state: String,
    conn_detail: String,
    isp_ip: String,
    isp_rtt: String,
    /// 目标在首跳就应答：不存在第二跳，ISP 框改显示“目标直达”。
    isp_direct: bool,
    trace_status: String,
    trace_target: String,
    iface_active: usize,
    iface_idle: usize,
}

#[derive(Clone)]
struct TopoPeer {
    ip: String,
    label: String,
    process: String,
    conn_count: usize,
    rtt: String,
    established: bool,
    is_local: bool,
}

#[derive(Clone)]
struct HopRow {
    hop: String,
    host: String,
    ip: String,
    rtt: String,
    loss: String,
    jitter: String,
}

#[derive(Clone)]
struct EventRow {
    age: String,
    kind: String,
    category: String,
    summary: String,
    detail: String,
    count: usize,
}

#[derive(Clone)]
struct IfRow {
    name: String,
    rx_rate: f64,
    tx_rate: f64,
    rx_total: u64,
    tx_total: u64,
    rx_packets: u64,
    tx_packets: u64,
    drops: u64,
    errors: u64,
    ip: String,
    mac: String,
    role: String,
    mtu: String,
    is_up: bool,
    active: bool,
    rx_hist: Vec<u64>,
    tx_hist: Vec<u64>,
}

#[derive(Clone)]
struct ConnRow {
    protocol: String,
    local_addr: String,
    remote_addr: String,
    state: String,
    pid: Option<u32>,
    process: Option<String>,
    app_protocol: String,
    retransmits: u32,
    rtt_ms: Option<f64>,
}

#[derive(Clone)]
struct PacketRow {
    time: String,
    src: String,
    dst: String,
    protocol: String,
    length: u32,
    info: String,
}

#[derive(Clone)]
struct ProcRow {
    name: String,
    pid: String,
    rx_rate: f64,
    tx_rate: f64,
    connections: u32,
    rtt_ms: Option<f64>,
}

/// 出站基线里的一个目的地（TUI 的 Dest 行）
#[derive(Clone)]
struct EgressDestRow {
    label: String,
    ip: String,
    port: u16,
    bytes_out: u64,
    bytes_in: u64,
    count: u64,
    verdict: String,
    activity: Vec<u64>,
}

/// 出站基线里的一个进程（TUI 的 Process 行，带目的地汇总）
#[derive(Clone)]
struct EgressProcRow {
    process: String,
    dest_count: usize,
    bytes_out: u64,
    bytes_in: u64,
    worst: String,
    active: bool,
    dests: Vec<EgressDestRow>,
}

// ─────────────────────────── 主题 ───────────────────────────
// 与终端 ANSI 色板刻意不同：蓝灰石板底 + Fluent 蓝强调 + 柔和语义色。

#[derive(Clone)]
struct Theme {
    bg: egui::Color32,
    surface: egui::Color32,
    surface2: egui::Color32,
    border: egui::Color32,
    grid: egui::Color32,
    stripe: egui::Color32,
    hover: egui::Color32,
    text: egui::Color32,
    muted: egui::Color32,
    accent: egui::Color32,
    accent_soft: egui::Color32,
    /// 折叠指示符 ▶/▼ 的主题中性色：不绑定强调蓝，深浅主题各自适配明度
    chevron: egui::Color32,
    chevron_open: egui::Color32,
    rx: egui::Color32,
    tx: egui::Color32,
    warn: egui::Color32,
    bad: egui::Color32,
    ok: egui::Color32,
}

fn rgb(r: u8, g: u8, b: u8) -> egui::Color32 {
    egui::Color32::from_rgb(r, g, b)
}

fn theme(dark: bool) -> Theme {
    if dark {
        Theme {
            bg: rgb(0x1B, 0x1F, 0x2B),       // 蓝灰石板，不是纯黑
            surface: rgb(0x24, 0x29, 0x36),
            surface2: rgb(0x2D, 0x33, 0x42),
            border: rgb(0x3A, 0x43, 0x55),
            grid: rgb(0x31, 0x38, 0x47),
            stripe: rgb(0x28, 0x2E, 0x3B),
            hover: rgb(0x33, 0x3C, 0x50),
            text: rgb(0xE7, 0xEB, 0xF3),
            muted: rgb(0x94, 0xA0, 0xB4),
            accent: rgb(0x4C, 0xC2, 0xFF),   // Fluent 蓝
            accent_soft: rgb(0x2A, 0x5A, 0x7A),
            chevron: rgb(0x8E, 0x9C, 0xB4),
            chevron_open: rgb(0xE7, 0xEB, 0xF3),
            rx: rgb(0x6C, 0xCB, 0x5F),       // 接收 · Windows 绿
            tx: rgb(0x62, 0xA8, 0xF7),       // 发送 · 蓝
            warn: rgb(0xFF, 0xB9, 0x00),     // 系统黄
            bad: rgb(0xFF, 0x6B, 0x6B),
            ok: rgb(0x6C, 0xCB, 0x5F),
        }
    } else {
        Theme {
            bg: rgb(0xF2, 0xF5, 0xFA),
            surface: rgb(0xFF, 0xFF, 0xFF),
            surface2: rgb(0xE9, 0xEE, 0xF7),
            border: rgb(0xD5, 0xDD, 0xEA),
            grid: rgb(0xEB, 0xEF, 0xF5),
            stripe: rgb(0xF6, 0xF8, 0xFC),
            hover: rgb(0xE4, 0xEE, 0xFB),
            text: rgb(0x1E, 0x25, 0x33),
            muted: rgb(0x6B, 0x76, 0x8A),
            accent: rgb(0x00, 0x67, 0xC0),
            accent_soft: rgb(0xC7, 0xE0, 0xFB),
            chevron: rgb(0x6B, 0x7A, 0x92),
            chevron_open: rgb(0x1E, 0x25, 0x33),
            rx: rgb(0x0E, 0x7A, 0x3D),
            tx: rgb(0x0B, 0x5C, 0xC4),
            warn: rgb(0x9A, 0x63, 0x00),
            bad: rgb(0xC4, 0x2B, 0x2B),
            ok: rgb(0x0E, 0x7A, 0x3D),
        }
    }
}

/// 按主题生成一整套 egui 原生控件配色。
/// egui 0.31 会按 Theme 从 `options.dark_style` / `light_style` 取样式，
/// 两套都必须铺满，否则运行时切到没配置的那套就会露出自带默认值。
/// 菜单弹出区还会被 egui 的 `set_menu_style` 局部重写 style，因此
/// `weak_bg_fill` / `open.bg_fill` / `bg_stroke` 这些字段也要一起覆盖，
/// 不能只改 `bg_fill` 和 `fg_stroke`。
fn visuals_for(dark: bool) -> egui::Visuals {
    let t = theme(dark);
    let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = t.bg;
    v.window_fill = t.surface;
    v.window_stroke = egui::Stroke::new(1.0_f32, t.border);
    v.faint_bg_color = t.stripe;
    v.extreme_bg_color = t.bg;
    v.code_bg_color = t.surface2;

    fn skin(
        w: &mut egui::style::WidgetVisuals,
        bg: egui::Color32,
        border: egui::Stroke,
        fg: egui::Stroke,
    ) {
        w.weak_bg_fill = bg;
        w.bg_fill = bg;
        w.bg_stroke = border;
        w.fg_stroke = fg;
    }
    let border = egui::Stroke::new(1.0_f32, t.border);
    let fg = egui::Stroke::new(1.0_f32, t.text);
    // active 背景是强调蓝，配反色文字才有对比度
    let fg_on_accent = egui::Stroke::new(
        1.0_f32,
        if dark { rgb(0x10, 0x18, 0x26) } else { rgb(0xFF, 0xFF, 0xFF) },
    );
    skin(&mut v.widgets.noninteractive, t.surface, border, fg);
    skin(&mut v.widgets.inactive, t.surface2, border, fg);
    skin(&mut v.widgets.hovered, t.hover, border, fg);
    skin(&mut v.widgets.active, t.accent, egui::Stroke::NONE, fg_on_accent);
    // open = 菜单已展开的按钮态，用低饱和强调底色
    skin(&mut v.widgets.open, t.accent_soft, border, fg);
    v.selection.bg_fill = t.accent_soft;
    v.selection.stroke = egui::Stroke::new(1.0_f32, t.accent);
    v.hyperlink_color = t.accent;
    v
}

/// 窗口创建时一次性配置深浅两套样式（配色 + 间距 + 字号）。
/// 必须在 App::new 里调用，之后切主题只需 set_theme。
fn configure_styles(ctx: &egui::Context) {
    ctx.set_visuals_of(egui::Theme::Dark, visuals_for(true));
    ctx.set_visuals_of(egui::Theme::Light, visuals_for(false));
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 4.0);
        s.spacing.button_padding = egui::vec2(10.0, 3.0);
        s.text_styles.insert(
            egui::TextStyle::Body,
            egui::FontId::new(12.5, egui::FontFamily::Proportional),
        );
        s.text_styles.insert(
            egui::TextStyle::Button,
            egui::FontId::new(12.5, egui::FontFamily::Proportional),
        );
        s.text_styles.insert(
            egui::TextStyle::Heading,
            egui::FontId::new(16.0, egui::FontFamily::Proportional),
        );
        s.text_styles.insert(
            egui::TextStyle::Monospace,
            egui::FontId::new(12.0, egui::FontFamily::Monospace),
        );
        s.text_styles.insert(
            egui::TextStyle::Small,
            egui::FontId::new(11.0, egui::FontFamily::Proportional),
        );
    });
}

/// 切换主题：固定 egui 的主题偏好（默认跟随系统）。
/// 不这么做的话，Windows 系统浅色主题会在首帧把 egui 拉到未配置的
/// `light_style`，原生控件（菜单、按钮、弹出面板）就变成浅底深字，
/// 与自绘的深色面板互相打架。
fn apply_theme(ctx: &egui::Context, dark: bool) {
    ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
}

/// 字体：中文用系统雅黑，数字/英文用等宽字体，保证表格列严格对齐。
fn configure_fonts(cc: &eframe::CreationContext<'_>) {
    let mut fonts = egui::FontDefinitions::default();
    let proportional = fonts
        .families
        .get(&egui::FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let monospace = fonts
        .families
        .get(&egui::FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();

    let register = |name: &str, path: &str, fonts: &mut egui::FontDefinitions| -> bool {
        if std::path::Path::new(path).exists() {
            let data = std::fs::read(path).unwrap_or_default();
            if !data.is_empty() {
                fonts
                    .font_data
                    .insert(name.to_string(), egui::FontData::from_owned(data).into());
                return true;
            }
        }
        false
    };

    let cjk_paths = [
        "C:\\Windows\\Fonts\\msyh.ttc",
        "C:\\Windows\\Fonts\\msyhl.ttc",
        "C:\\Windows\\Fonts\\simhei.ttf",
    ];
    let mut cjk = None;
    for path in cjk_paths {
        if register("cjk", path, &mut fonts) {
            cjk = Some("cjk".to_string());
            break;
        }
    }

    let mono_paths = [
        ("cascadia", "C:\\Windows\\Fonts\\CascadiaMono.ttf"),
        ("cascadia_code", "C:\\Windows\\Fonts\\CascadiaCode.ttf"),
        ("consolas", "C:\\Windows\\Fonts\\consola.ttf"),
    ];
    let mut mono_font = None;
    for (name, path) in mono_paths {
        if register(name, path, &mut fonts) {
            mono_font = Some(name.to_string());
            break;
        }
    }

    if let Some(cjk_name) = cjk {
        let mut p = proportional;
        p.insert(0, cjk_name.clone());
        fonts.families.insert(egui::FontFamily::Proportional, p);

        let mut m = monospace;
        // 逐字符回退顺序：等宽字体在最前（英数），雅黑兜底（汉字）。
        m.insert(0, cjk_name);
        if let Some(name) = mono_font {
            m.insert(0, name);
        }
        fonts.families.insert(egui::FontFamily::Monospace, m);
    }
    cc.egui_ctx.set_fonts(fonts);
}

/// 批量结束同名进程的所有 PID。返回 (成功数, 失败数)。
/// 失败常见于进程已退出或当前权限不足（系统进程需要管理员）。
#[cfg(target_os = "windows")]
#[allow(unsafe_code)] // Win32 OpenProcess / TerminateProcess 需要 FFI
fn terminate_pids(pids: &[u32]) -> (usize, usize) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, TerminateProcess, PROCESS_TERMINATE,
    };
    let mut ok = 0usize;
    let mut fail = 0usize;
    for &pid in pids {
        unsafe {
            let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
            if h.is_null() {
                fail += 1;
                continue;
            }
            let r = TerminateProcess(h, 1);
            CloseHandle(h);
            if r != 0 {
                ok += 1;
            } else {
                fail += 1;
            }
        }
    }
    (ok, fail)
}

#[cfg(not(target_os = "windows"))]
fn terminate_pids(_pids: &[u32]) -> (usize, usize) {
    (0, 0)
}

/// 这些系统进程一旦结束会直接破坏系统稳定性，界面上只查看、不提供结束入口。
fn is_critical_process(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    matches!(
        n.as_str(),
        "system"
            | "registry"
            | "smss.exe"
            | "csrss.exe"
            | "wininit.exe"
            | "services.exe"
            | "lsass.exe"
            | "winlogon.exe"
            | "fontdrvhost.exe"
    )
}

// ─────────────────────────── GUI 状态 ───────────────────────────

enum GuiCommand {
    Shutdown,
    /// 手动发起一次 traceroute（对应 TUI 拓扑页的 T 键）
    Trace(String),
    /// 清除 traceroute 结果并回到未追踪态（对应 TUI 的 Esc）
    ClearTrace,
}

struct NetwatchGui {
    snap_rx: Receiver<Snapshot>,
    _cmd_tx: Sender<GuiCommand>,
    snap: Snapshot,
    tab: usize,
    filter: String,
    paused: bool,
    last_update: Option<Instant>,
    dark_mode: bool,
    show_about: bool,
    /// 吞吐历史（最近 90 次采样），用于仪表盘趋势图
    hist_rx: Vec<f64>,
    hist_tx: Vec<f64>,
    /// 连接页：按进程名合并的组（展开后按 PID 分子组）
    expanded_conn: std::collections::HashSet<String>,
    /// 连接页：进程名下的 PID 子组
    expanded_conn_pid: std::collections::HashSet<(String, Option<u32>)>,
    /// 进程页：按进程名合并的组
    expanded_proc: std::collections::HashSet<String>,
    /// 右键「结束进程」待确认：(进程名, PID 列表)
    confirm_kill: Option<(String, Vec<u32>)>,
    /// 结束进程后的结果提示
    kill_result: Option<String>,
    /// 出站页：进程树展开的组
    expanded_egress: std::collections::HashSet<String>,
    /// 时间线页：事件过滤（0 全部 1 严重 2 警告 3 连接 4 DNS 5 RTT 6 接口）
    event_filter: usize,
}

const TABS: [&str; 10] = [
    "仪表盘", "连接", "接口", "数据包", "统计", "拓扑", "时间线", "进程", "诊断", "出站",
];

impl NetwatchGui {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        configure_fonts(cc);
        configure_styles(&cc.egui_ctx);
        apply_theme(&cc.egui_ctx, true);
        // 固定逻辑像素比例：避免系统 DPI 缩放让自绘内容宽度大于窗口客户区，
        // 导致右侧标签/卡片被裁掉。
        cc.egui_ctx.set_pixels_per_point(1.0);

        let (snap_tx, snap_rx) = mpsc::channel::<Snapshot>();
        let (cmd_tx, cmd_rx) = mpsc::channel::<GuiCommand>();

        std::thread::Builder::new()
            .name("netwatch-capture".into())
            .spawn(move || capture_loop(snap_tx, cmd_rx))
            .expect("启动采集线程失败");

        Self {
            snap_rx,
            _cmd_tx: cmd_tx,
            snap: Snapshot::default(),
            tab: 0,
            filter: String::new(),
            paused: false,
            last_update: None,
            dark_mode: true,
            show_about: false,
            expanded_conn: std::collections::HashSet::new(),
            expanded_conn_pid: std::collections::HashSet::new(),
            expanded_proc: std::collections::HashSet::new(),
            confirm_kill: None,
            kill_result: None,
            expanded_egress: std::collections::HashSet::new(),
            event_filter: 0,
            hist_rx: Vec::new(),
            hist_tx: Vec::new(),
        }
    }

    fn pull_snapshot(&mut self) {
        let mut latest = None;
        while let Ok(s) = self.snap_rx.try_recv() {
            latest = Some(s);
        }
        if let Some(s) = latest {
            let rx: f64 = s.interfaces.iter().map(|i| i.rx_rate).sum();
            let tx: f64 = s.interfaces.iter().map(|i| i.tx_rate).sum();
            self.hist_rx.push(rx);
            self.hist_tx.push(tx);
            if self.hist_rx.len() > 90 {
                let n = self.hist_rx.len() - 90;
                self.hist_rx.drain(..n);
                self.hist_tx.drain(..n);
            }
            self.snap = s;
            self.last_update = Some(Instant::now());
        }
    }
}

/// 秒 → 紧凑时长（连接状态 / 事件年龄）
fn duration_zh(secs: u64) -> String {
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        format!("{}m {:02}s", secs / 60, secs % 60)
    } else if secs < 86400 {
        format!("{}h {:02}m", secs / 3600, (secs % 3600) / 60)
    } else {
        format!("{}d {}h", secs / 86400, (secs % 86400) / 3600)
    }
}

/// 从 "ip:port" / "*:*" 取出 IP，跳过通配、未指定与回环地址
fn remote_ip(addr: &str) -> Option<String> {
    let s = addr.rsplit_once(':').map(|x| x.0).unwrap_or(addr);
    let s = s.trim_matches(|c| c == '[' || c == ']');
    if s.is_empty() || s == "*" {
        return None;
    }
    match s.parse::<std::net::IpAddr>() {
        Ok(ip) if !ip.is_unspecified() && !ip.is_loopback() => Some(s.to_string()),
        _ => None,
    }
}

fn is_private_ip(s: &str) -> bool {
    let Ok(ip) = s.parse::<std::net::IpAddr>() else {
        return false;
    };
    match ip {
        std::net::IpAddr::V4(v) => {
            let o = v.octets();
            o[0] == 10
                || (o[0] == 172 && (16..=31).contains(&o[1]))
                || (o[0] == 192 && o[1] == 168)
                || (o[0] == 198 && (18..=19).contains(&o[1]))
                || (o[0] == 169 && o[1] == 254)
        }
        std::net::IpAddr::V6(v) => v.segments()[0] & 0xfe00 == 0xfc00,
    }
}

/// 相邻同级别同内容的事件折成一行（与 TUI fold_repeats 同思路）
fn fold_events(mut ev: Vec<(u64, EventRow)>) -> Vec<EventRow> {
    ev.sort_by(|a, b| a.0.cmp(&b.0));
    let mut out: Vec<EventRow> = Vec::with_capacity(ev.len());
    let mut last_age = 0u64;
    for (age, e) in ev {
        if let Some(last) = out.last_mut() {
            if last.kind == e.kind
                && last.summary == e.summary
                && age.saturating_sub(last_age) <= 2
            {
                last.count += 1;
                continue;
            }
        }
        last_age = age;
        let mut e = e;
        e.age = duration_zh(age);
        out.push(e);
    }
    out
}

// ─────────────────────────── 采集线程 ───────────────────────────
// 与 daemon / TUI 完全相同的初始化与 tick 链路。

fn capture_loop(tx: Sender<Snapshot>, rx: Receiver<GuiCommand>) {
    // build.rs 对 wpcap 使用 delay-load，抓包前必须主动加载，否则静默失败。
    #[cfg(target_os = "windows")]
    if let Err(msg) = netwatch::platform::npcap::ensure_wpcap() {
        let _ = tx.send(Snapshot {
            last_error: Some(msg),
            ..Default::default()
        });
    }

    let mut app = match App::prepare_with_config(NetwatchConfig::load().unwrap_or_default()) {
        app => app,
    };

    if let Err(e) = bootstrap::start(&mut app, SessionKind::Tui, Mode::BestEffort) {
        let _ = tx.send(Snapshot {
            last_error: Some(format!("采集初始化失败: {e}")),
            ..Default::default()
        });
        return;
    }
    bootstrap::prime_collectors(&mut app);

    // 与 TUI 的 start_startup_trace 等价：默认对公共目标跑一次一次性
    // traceroute，让拓扑页的第二跳 (hop 2) 自动有数据。受第三方探测开关约束，
    // 关闭时保持 Idle，由用户在拓扑页手动点击「开始追踪」触发。
    if app.user_config.third_party_probes {
        app.traceroute_runner
            .run(netwatch::collectors::traceroute::STARTUP_TARGET);
    }

    let tick_ms = app.user_config.refresh_rate_ms.clamp(100, 5000);
    let mut tick_count = 0u64;

    loop {
        while let Ok(cmd) = rx.try_recv() {
            match cmd {
                GuiCommand::Shutdown => return,
                GuiCommand::Trace(target) => app.traceroute_runner.run(&target),
                GuiCommand::ClearTrace => app.traceroute_runner.clear(),
            }
        }

        app.tick();
        tick_count += 1;

        let interfaces: Vec<IfRow> = app
            .traffic
            .interfaces()
            .iter()
            .map(|i| {
                let info = app.interface_info.iter().find(|x| x.name == i.name);
                let role = match info.and_then(|x| x.is_wireless) {
                    Some(true) => "无线",
                    Some(false) => "有线",
                    None => {
                        let n = i.name.to_lowercase();
                        if n.contains("loop") {
                            "回环"
                        } else if n.contains("vpn")
                            || n.contains("wsl")
                            || n.contains("vethernet")
                            || n.contains("virtual")
                            || n.contains("tap")
                        {
                            "虚拟"
                        } else {
                            "其他"
                        }
                    }
                }
                .to_string();
                let is_up = info.map(|x| x.is_up).unwrap_or(false);
                let active = is_up && (i.rx_rate > 0.0 || i.tx_rate > 0.0);
                IfRow {
                    name: i.name.clone(),
                    rx_rate: i.rx_rate,
                    tx_rate: i.tx_rate,
                    rx_total: i.rx_bytes_total,
                    tx_total: i.tx_bytes_total,
                    rx_packets: i.rx_packets,
                    tx_packets: i.tx_packets,
                    drops: i.rx_drops + i.tx_drops,
                    errors: i.rx_errors + i.tx_errors,
                    ip: info
                        .and_then(|x| x.ipv4.clone())
                        .unwrap_or_else(|| "—".into()),
                    mac: info
                        .and_then(|x| x.mac.clone())
                        .unwrap_or_else(|| "—".into()),
                    role,
                    mtu: info
                        .and_then(|x| x.mtu)
                        .map(|m| m.to_string())
                        .unwrap_or_else(|| "—".into()),
                    is_up,
                    active,
                    rx_hist: i.rx_history.iter().copied().collect(),
                    tx_hist: i.tx_history.iter().copied().collect(),
                }
            })
            .collect();

        let connections: Vec<ConnRow> = app
            .connection_collector
            .connections()
            .iter()
            .map(|c| ConnRow {
                protocol: c.protocol.clone(),
                local_addr: c.local_addr.clone(),
                remote_addr: c.remote_addr.clone(),
                state: c.state.clone(),
                pid: c.pid,
                process: c.process_name.clone(),
                app_protocol: c
                    .app_protocol
                    .as_ref()
                    .map(|p| format!("{p:?}"))
                    .unwrap_or_default(),
                retransmits: c.retransmits,
                rtt_ms: c.handshake_rtt_us.map(|us| us / 1000.0),
            })
            .collect();

        let mut packets: Vec<PacketRow> = Vec::with_capacity(200);
        let packet_count;
        {
            let guard = app.packet_collector.get_packets();
            packet_count = guard.len();
            for p in guard.iter().rev().take(200) {
                packets.push(PacketRow {
                    time: p.timestamp.clone(),
                    src: match (&p.src_host, p.src_port) {
                        (Some(h), Some(port)) => format!("{h}:{port}"),
                        (Some(h), None) => h.clone(),
                        (None, Some(port)) => format!("{}:{port}", p.src_ip),
                        (None, None) => p.src_ip.clone(),
                    },
                    dst: match (&p.dst_host, p.dst_port) {
                        (Some(h), Some(port)) => format!("{h}:{port}"),
                        (Some(h), None) => h.clone(),
                        (None, Some(port)) => format!("{}:{port}", p.dst_ip),
                        (None, None) => p.dst_ip.clone(),
                    },
                    protocol: p.protocol.clone(),
                    length: p.length,
                    info: p.info.clone(),
                });
            }
        }

        let processes: Vec<ProcRow> = app
            .process_bandwidth
            .ranked()
            .iter()
            .map(|p| ProcRow {
                name: p.process_name.clone(),
                pid: p.pid.map(|n| n.to_string()).unwrap_or_default(),
                rx_rate: p.rx_rate,
                tx_rate: p.tx_rate,
                connections: p.connection_count,
                rtt_ms: p.rtt_ms,
            })
            .collect();

        let egress_violations = app.egress_profiler.violation_totals_sorted();
        let egress_has_policy = app.egress_profiler.has_policy();

        // 与 TUI 出站页同一份 snapshot()，观察模式下也显示已学习到的目的地。
        let mut egress_profiles: Vec<EgressProcRow> = Vec::new();
        for profile in app.egress_profiler.snapshot() {
            let mut dests: Vec<EgressDestRow> = profile
                .dests
                .iter()
                .map(|((label, port), d)| {
                    let v = app.egress_profiler.verdict(&profile.process, d);
                    EgressDestRow {
                        label: label.clone(),
                        ip: d.last_ip.clone(),
                        port: *port,
                        bytes_out: d.bytes_out,
                        bytes_in: d.bytes_in,
                        count: d.count,
                        verdict: verdict_zh(&v),
                        activity: d.activity.iter().copied().collect(),
                    }
                })
                .collect();
            dests.sort_by(|a, b| b.bytes_out.cmp(&a.bytes_out).then_with(|| a.label.cmp(&b.label)));

            let bytes_out: u64 = dests.iter().map(|d| d.bytes_out).sum();
            let bytes_in: u64 = dests.iter().map(|d| d.bytes_in).sum();
            let active = profile
                .last_seen
                .elapsed()
                .map(|e| e.as_secs() < 60)
                .unwrap_or(true);
            let worst = dests
                .first()
                .map(|d| d.verdict.clone())
                .unwrap_or_else(|| "—".into());
            egress_profiles.push(EgressProcRow {
                process: profile.process.clone(),
                dest_count: dests.len(),
                bytes_out,
                bytes_in,
                worst,
                active,
                dests,
            });
        }
        egress_profiles.sort_by(|a, b| {
            b.bytes_out
                .cmp(&a.bytes_out)
                .then_with(|| b.dest_count.cmp(&a.dest_count))
                .then_with(|| a.process.cmp(&b.process))
        });

        // ── 与 TUI 接口 / 拓扑 / 时间线页同源的明细数据 ──
        let cfg = &app.config_collector.config;
        let hs = app.health_prober.status();
        let now_s = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        // traceroute 结果：ISP 网关框 + hop detail 表
        let (isp_ip, isp_rtt, isp_direct, trace_status, trace_target, hops) = {
            let locked = app.traceroute_runner.result.lock();
            match locked {
                Ok(res) => {
                    let hop2 = res.hops.iter().find(|h| h.hop_number == 2);
                    let last_hop = res.hops.last();
                    // tracert 只有一跳且目标已应答，说明 VPN/代理环境下目标直达；
                    // 此时不存在“第二跳”，不能显示成无响应，应该显示最后一跳（目标）。
                    let isp_direct = res.reached == Some(true) && hop2.is_none() && last_hop.is_some();
                    let chosen = hop2.or(if isp_direct { last_hop } else { None });
                    let isp_ip = chosen
                        .and_then(|h| h.ip.clone())
                        .unwrap_or_else(|| "—".into());
                    let isp_rtt = chosen
                        .and_then(|h| h.rtt_ms.iter().filter_map(|x| *x).next())
                        .map(|r| format!("{r:.1}ms"))
                        .unwrap_or_else(|| "—".into());
                    let mut hops = Vec::new();
                    for h in &res.hops {
                        let valid: Vec<f64> = h.rtt_ms.iter().filter_map(|x| *x).collect();
                        let lost = h.rtt_ms.len().saturating_sub(valid.len());
                        let loss = if h.rtt_ms.is_empty() {
                            "—".into()
                        } else {
                            format!("{:.0}%", lost as f64 / h.rtt_ms.len() as f64 * 100.0)
                        };
                        let best = valid.iter().copied().fold(f64::INFINITY, f64::min);
                        // 中间路由器常不回复 ICMP TTL 超时报文：三次探测全丢时
                        // 给出明确原因，不再把整行留成一排「—」让人误以为漏抓。
                        let no_reply = !h.rtt_ms.is_empty() && valid.is_empty();
                        let rtt = if best.is_finite() {
                            format!("{best:.1}ms")
                        } else if no_reply {
                            "未应答".into()
                        } else {
                            "—".into()
                        };
                        let jitter = if valid.len() > 1 {
                            let mean = valid.iter().sum::<f64>() / valid.len() as f64;
                            let var = valid
                                .iter()
                                .map(|x| (x - mean).powi(2))
                                .sum::<f64>()
                                / valid.len() as f64;
                            format!("{:.1}ms", var.sqrt())
                        } else {
                            "—".into()
                        };
                        hops.push(HopRow {
                            hop: h.hop_number.to_string(),
                            host: if no_reply {
                                "未应答（不回复 ICMP）".into()
                            } else {
                                // tracert 对私有地址常没有 PTR；有 IP 就用 IP 兜底，不留空。
                                h.host
                                    .clone()
                                    .filter(|s| !s.trim().is_empty())
                                    .or_else(|| h.ip.clone())
                                    .unwrap_or_else(|| "—".into())
                            },
                            ip: h.ip.clone().unwrap_or_else(|| "—".into()),
                            rtt,
                            loss,
                            jitter,
                        });
                    }
                    use netwatch::collectors::traceroute::TracerouteStatus as Ts;
                    let status = match &res.status {
                        Ts::Idle => "未追踪".to_string(),
                        Ts::Running => "追踪中".to_string(),
                        Ts::Done => "已完成".to_string(),
                        Ts::Error(e) => format!("失败: {}", clip(e, 22)),
                    };
                    (isp_ip, isp_rtt, isp_direct, status, res.target.clone(), hops)
                }
                Err(_) => (
                    "—".into(),
                    "—".into(),
                    false,
                    "未知".into(),
                    "—".into(),
                    Vec::new(),
                ),
            }
        };

        let (conn_state, conn_detail) = match app.uptime.connection() {
            netwatch::uptime::Connection::Up { since, last_outage } => (
                format!("up {}", duration_zh(now_s.saturating_sub(since))),
                if last_outage.is_some() {
                    "上次中断后恢复".to_string()
                } else {
                    "since netwatch started".to_string()
                },
            ),
            netwatch::uptime::Connection::Down { since, hop } => (
                format!("down {}", duration_zh(now_s.saturating_sub(since))),
                format!("{hop:?} not answering"),
            ),
            _ => ("未测量".into(), "等待互联网探测".into()),
        };

        // 本机主用地址：与 TUI 拓扑 self 节点同口径（up 且有 IPv4，跳过 lo）
        let self_primary = app
            .interface_info
            .iter()
            .find(|i| i.is_up && i.ipv4.is_some() && i.name != "lo" && i.name != "lo0");

        let net = NetMeta {
            hostname: cfg.hostname.clone(),
            self_ip: self_primary
                .and_then(|i| i.ipv4.clone())
                .unwrap_or_else(|| "—".into()),
            self_iface: self_primary
                .map(|i| i.name.clone())
                .unwrap_or_else(|| "—".into()),
            gateway: cfg.gateway.clone().unwrap_or_else(|| "—".into()),
            dns: if cfg.dns_servers.is_empty() {
                "—".into()
            } else {
                cfg.dns_servers.join(", ")
            },
            gateway_rtt: hs
                .gateway_rtt_ms
                .map(|r| format!("{r:.1}ms"))
                .unwrap_or_else(|| "—".into()),
            conn_state,
            conn_detail,
            isp_ip,
            isp_rtt,
            isp_direct,
            trace_status,
            trace_target,
            iface_active: interfaces.iter().filter(|i| i.active).count(),
            iface_idle: interfaces.iter().filter(|i| !i.active).count(),
        };

        // 拓扑：按远程 IP 聚合，与 TUI 的 build_remote_nodes 同口径
        let mut peer_map: std::collections::HashMap<String, TopoPeer> =
            std::collections::HashMap::new();
        for c in &connections {
            let Some(ip) = remote_ip(&c.remote_addr) else {
                continue;
            };
            let entry = peer_map.entry(ip.clone()).or_insert_with(|| TopoPeer {
                label: app
                    .packet_collector
                    .dns_cache
                    .lookup(&ip)
                    .unwrap_or_else(|| ip.clone()),
                ip: ip.clone(),
                // 连接拿不到进程名时给明确名称，避免界面只剩「1× 」看不出是什么。
                process: c
                    .process
                    .clone()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| "系统残留".into()),
                conn_count: 0,
                rtt: "—".into(),
                established: false,
                is_local: is_private_ip(&ip),
            });
            entry.conn_count += 1;
            if c.state == "ESTABLISHED" {
                entry.established = true;
            }
            if entry.process == "系统残留" {
                if let Some(p) = c.process.clone().filter(|s| !s.trim().is_empty()) {
                    entry.process = p;
                }
            }
            if let Some(r) = c.rtt_ms {
                entry.rtt = format!("{r:.1}ms");
            }
        }
        let mut topo_peers: Vec<TopoPeer> = peer_map.into_values().collect();
        topo_peers.sort_by(|a, b| {
            b.established
                .cmp(&a.established)
                .then_with(|| b.conn_count.cmp(&a.conn_count))
                .then_with(|| a.label.cmp(&b.label))
        });

        // 时间线：告警 / 连接生命周期 / RTT / 接口变化 / DNS 错误
        let mut raw_events: Vec<(u64, EventRow)> = Vec::new();
        for a in app.network_intel.active_alerts() {
            let sev = format!("{:?}", a.severity);
            raw_events.push((
                a.timestamp.elapsed().as_secs(),
                EventRow {
                    age: String::new(),
                    kind: if sev.contains("Critical") { "crit" } else { "warn" }.into(),
                    category: format!("{:?}", a.category).to_lowercase(),
                    summary: a.message.clone(),
                    detail: a.detail.clone(),
                    count: 1,
                },
            ));
        }
        for tr in &app.connection_timeline.tracked {
            if matches!(tr.state.as_str(), "LISTEN" | "UNCONN") {
                continue;
            }
            let host =
                remote_ip(&tr.key.remote_addr).unwrap_or_else(|| tr.key.remote_addr.clone());
            let verb = if tr.is_active { "opened" } else { "closed" };
            let summary = match &tr.process_name {
                Some(p) => format!("{p} → {host} {verb}"),
                None => format!("{host} {verb}"),
            };
            let when = if tr.is_active {
                tr.first_seen
            } else {
                tr.last_seen
            };
            raw_events.push((
                when.elapsed().as_secs(),
                EventRow {
                    age: String::new(),
                    kind: if tr.is_active { "ok" } else { "info" }.into(),
                    category: "conn".into(),
                    summary,
                    detail: format!(
                        "{}  age {}",
                        tr.key.protocol,
                        duration_zh(tr.last_seen.saturating_duration_since(tr.first_seen).as_secs())
                    ),
                    count: 1,
                },
            ));
        }
        if let Some(rtt) = hs.gateway_rtt_ms {
            if rtt > 50.0 {
                raw_events.push((
                    0,
                    EventRow {
                        age: String::new(),
                        kind: "warn".into(),
                        category: "rtt".into(),
                        summary: format!("gateway RTT spike {rtt:.0}ms"),
                        detail: "超过 50ms".into(),
                        count: 1,
                    },
                ));
            }
        }
        for e in app.caches.iface_events.iter() {
            let (label, kind) = match e.kind {
                netwatch::app::IfaceChangeKind::Up => ("up", "ok"),
                netwatch::app::IfaceChangeKind::Down => ("down", "warn"),
                netwatch::app::IfaceChangeKind::IpChanged => ("ip-changed", "info"),
                netwatch::app::IfaceChangeKind::Added => ("added", "info"),
                netwatch::app::IfaceChangeKind::Removed => ("removed", "info"),
            };
            raw_events.push((
                e.when.elapsed().as_secs(),
                EventRow {
                    age: String::new(),
                    kind: kind.into(),
                    category: "iface".into(),
                    summary: format!("{} {}", e.name, label),
                    detail: e.detail.clone(),
                    count: 1,
                },
            ));
        }
        for p in packets.iter().rev().take(200) {
            if p.protocol != "DNS" {
                continue;
            }
            let lc = p.info.to_lowercase();
            let label = if lc.contains("nxdomain") {
                "NXDOMAIN"
            } else if lc.contains("servfail") || lc.contains("服务器故障") {
                "SERVFAIL"
            } else if lc.contains("refused") {
                "REFUSED"
            } else {
                continue;
            };
            raw_events.push((
                0,
                EventRow {
                    age: String::new(),
                    kind: "warn".into(),
                    category: "dns".into(),
                    summary: format!("{label}  {}", clip(&p.info, 100)),
                    detail: format!("from {}", p.src),
                    count: 1,
                },
            ));
        }
        let events = fold_events(raw_events);

        // 活动条带：各接口最近 60 次接收速率合计
        let mut activity = vec![0u64; 60];
        for i in app.traffic.interfaces().iter() {
            for (k, v) in i.rx_history.iter().rev().take(60).enumerate() {
                if k < 60 {
                    activity[59 - k] += *v;
                }
            }
        }

        // 抓包真实丢包统计（接收/丢弃/解码），压测关键指标
        let (cap_received, cap_dropped, _cap_decoded) = app.packet_collector.capture_totals();

        let snap = Snapshot {
            interfaces,
            connections,
            packets,
            processes,
            egress_profiles,
            egress_has_policy,
            egress_violations,
            net,
            topo_peers,
            hops,
            events,
            activity,
            capture_iface: app.capture_interface.clone(),
            tick_count,
            packet_count,
            capture_received: cap_received,
            capture_drops: cap_dropped,
            last_error: None,
        };
        if tx.send(snap).is_err() {
            break;
        }
        std::thread::sleep(Duration::from_millis(tick_ms));
    }
}

// ─────────────────────────── 渲染组件 ───────────────────────────

struct Col {
    title: &'static str,
    w: f32,
    min: f32,
    right: bool,
}

impl Col {
    fn new(title: &'static str, w: f32) -> Self {
        Self { title, w, min: 48.0, right: false }
    }
    fn right(mut self) -> Self {
        self.right = true;
        self
    }
}

#[derive(Clone)]
struct Cell {
    text: String,
    color: Option<egui::Color32>,
    mono: bool,
}

fn txt(s: impl Into<String>) -> Cell {
    Cell { text: s.into(), color: None, mono: false }
}
fn num(s: impl Into<String>) -> Cell {
    Cell { text: s.into(), color: None, mono: true }
}
fn tint(mut c: Cell, color: egui::Color32) -> Cell {
    c.color = Some(color);
    c
}

/// 按显示宽度截断（ASCII 1 格、汉字 2 格），避免长文本溢出到下一列。
fn clip(s: &str, max_units: usize) -> String {
    let mut used = 0usize;
    let mut out = String::new();
    for ch in s.chars() {
        let w = if (ch as u32) > 0x2E80 { 2 } else { 1 };
        if used + w > max_units {
            break;
        }
        out.push(ch);
        used += w;
    }
    if out.len() < s.len() {
        out.push('…');
    }
    out
}

/// 统一的紧凑表格：圆角面板 + 表头底色 + 斑马纹 + hover 高亮 +
/// 等宽数字右对齐 + 细行分隔线。信息密度对齐终端版，但视觉是原生窗口。
fn table(ui: &mut egui::Ui, t: &Theme, cols: &[Col], rows: &[Vec<Cell>], empty: &str) {
    egui::Frame::new()
        .fill(t.surface)
        .stroke(egui::Stroke::new(1.0_f32, t.border))
        .corner_radius(6.0)
        .inner_margin(egui::Margin::symmetric(5, 4))
        .show(ui, |ui| {
            // 留一小段余量，避免滚动条/边框把最右侧的列裁掉。
            let w = (ui.available_width() - 10.0).max(120.0);
            let total: f32 = cols.iter().map(|c| c.w).sum::<f32>().max(0.001);
            let mut widths: Vec<f32> = cols.iter().map(|c| (w * c.w / total).max(c.min)).collect();
            let sum: f32 = widths.iter().sum();
            if sum > w {
                let scale = w / sum;
                for x in &mut widths {
                    *x *= scale;
                }
            }

            let (hr, _) = ui.allocate_exact_size(egui::vec2(w, 24.0), egui::Sense::hover());
            ui.painter()
                .rect_filled(hr, egui::CornerRadius::same(4), t.surface2);
            let mut x = hr.min.x + 8.0;
            for (i, c) in cols.iter().enumerate() {
                let cw = widths[i];
                let (pos, anchor) = if c.right {
                    (egui::Pos2::new(x + cw - 8.0, hr.center().y), egui::Align2::RIGHT_CENTER)
                } else {
                    (egui::Pos2::new(x, hr.center().y), egui::Align2::LEFT_CENTER)
                };
                ui.painter().text(
                    pos,
                    anchor,
                    c.title,
                    egui::FontId::new(11.0, egui::FontFamily::Proportional),
                    t.muted,
                );
                x += cw;
            }

            if rows.is_empty() {
                let (r, _) = ui.allocate_exact_size(egui::vec2(w, 44.0), egui::Sense::hover());
                ui.painter().text(
                    r.center(),
                    egui::Align2::CENTER_CENTER,
                    empty,
                    egui::FontId::new(12.0, egui::FontFamily::Proportional),
                    t.muted,
                );
                return;
            }

            for (ri, row) in rows.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(egui::vec2(w, 21.0), egui::Sense::click());
                if resp.hovered() {
                    ui.painter()
                        .rect_filled(r, egui::CornerRadius::same(3), t.hover);
                } else if ri % 2 == 1 {
                    ui.painter()
                        .rect_filled(r, egui::CornerRadius::same(3), t.stripe);
                }
                let mut x = r.min.x + 8.0;
                for (i, cell) in row.iter().enumerate() {
                    let cw = *widths.get(i).unwrap_or(&0.0);
                    if cw < 2.0 {
                        continue;
                    }
                    let right = cols.get(i).map(|c| c.right).unwrap_or(false);
                    let units = ((cw - 12.0) / 7.0).max(4.0) as usize;
                    let text = clip(&cell.text, units);
                    let (pos, anchor) = if right {
                        (egui::Pos2::new(x + cw - 8.0, r.center().y), egui::Align2::RIGHT_CENTER)
                    } else {
                        (egui::Pos2::new(x, r.center().y), egui::Align2::LEFT_CENTER)
                    };
                    let fid = if cell.mono {
                        egui::FontId::new(11.5, egui::FontFamily::Monospace)
                    } else {
                        egui::FontId::new(12.0, egui::FontFamily::Proportional)
                    };
                    ui.painter().text(pos, anchor, text, fid, cell.color.unwrap_or(t.text));
                    x += cw;
                }
                ui.painter().line_segment(
                    [egui::Pos2::new(r.min.x, r.max.y), egui::Pos2::new(r.max.x, r.max.y)],
                    egui::Stroke::new(1.0_f32, t.grid),
                );
            }
        });
}

/// 菜单式折叠行：▶/▼ 指示取主题中性色（随深浅主题自适应），
/// 主标题 + 右侧等宽摘要。对齐 TUI 的树形菜单（连接页按 PID 分组、出站页按进程分组共用）。
fn tree_row(
    ui: &mut egui::Ui,
    t: &Theme,
    open: bool,
    label: &str,
    label_color: egui::Color32,
    right: &[(String, egui::Color32)],
    indent: f32,
) -> egui::Response {
    let w = ui.available_width();
    let (r, resp) = ui.allocate_exact_size(egui::vec2(w, 26.0), egui::Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(r, egui::CornerRadius::same(4), t.hover);
    }
    // 展开态的色条与指示符都取主题中性色，hover 时再提一档，不依赖强调蓝
    let indicator = if open {
        t.chevron_open
    } else if resp.hovered() {
        t.text
    } else {
        t.chevron
    };
    if open {
        p.rect_filled(
            egui::Rect::from_min_size(r.min, egui::vec2(2.0, r.height())),
            egui::CornerRadius::same(1),
            indicator,
        );
    }
    p.text(
        egui::Pos2::new(r.min.x + indent + 4.0, r.center().y),
        egui::Align2::LEFT_CENTER,
        if open { "▼" } else { "▶" },
        egui::FontId::new(11.0, egui::FontFamily::Proportional),
        indicator,
    );
    p.text(
        egui::Pos2::new(r.min.x + indent + 20.0, r.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::new(12.5, egui::FontFamily::Proportional),
        label_color,
    );
    // 右侧摘要按固定列宽从右向左排，等宽字体保证对齐
    let mut x = r.max.x - 8.0;
    for (s, c) in right.iter().rev() {
        p.text(
            egui::Pos2::new(x, r.center().y),
            egui::Align2::RIGHT_CENTER,
            s.as_str(),
            egui::FontId::new(11.0, egui::FontFamily::Monospace),
            *c,
        );
        x -= 112.0;
    }
    resp
}

/// 给展开的子表格加左缩进，形成树形菜单的层级感。
fn indented_table(
    ui: &mut egui::Ui,
    t: &Theme,
    cols: &[Col],
    rows: &[Vec<Cell>],
    empty: &str,
) {
    egui::Frame::new()
        .inner_margin(egui::Margin {
            left: 24,
            right: 2,
            top: 2,
            bottom: 6,
        })
        .show(ui, |ui| {
            table(ui, t, cols, rows, empty);
        });
}

/// 时间线活动条带：最近 60 次采样的总接收速率。
fn activity_strip(ui: &mut egui::Ui, t: &Theme, vals: &[u64]) {
    egui::Frame::new()
        .fill(t.surface)
        .stroke(egui::Stroke::new(1.0_f32, t.border))
        .corner_radius(6.0)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new("活动强度  ·  最近 60 次采样")
                    .size(12.0)
                    .strong()
                    .color(t.text),
            );
            ui.add_space(4.0);
            let (r, _) = ui.allocate_exact_size(
                egui::vec2(ui.available_width(), 42.0),
                egui::Sense::hover(),
            );
            let p = ui.painter();
            let max = vals.iter().copied().max().unwrap_or(1).max(1) as f32;
            let n = vals.len().max(1);
            let bw = r.width() / n as f32;
            for (i, v) in vals.iter().enumerate() {
                let h = (*v as f32 / max) * (r.height() - 4.0);
                p.rect_filled(
                    egui::Rect::from_min_size(
                        egui::Pos2::new(r.min.x + i as f32 * bw + 1.0, r.max.y - h - 2.0),
                        egui::vec2((bw - 2.0).max(1.0), h.max(1.0)),
                    ),
                    egui::CornerRadius::same(1),
                    t.accent.gamma_multiply(0.58),
                );
            }
        });
}

/// 按实际字体宽度截断文本，避免不同字体/缩放下标签和数值相互压住。
fn fit_text(
    ui: &egui::Ui,
    text: &str,
    font_id: egui::FontId,
    color: egui::Color32,
    max_w: f32,
) -> String {
    if text.is_empty() || max_w <= 4.0 {
        return String::new();
    }
    let full = ui.fonts(|f| f.layout_no_wrap(text.to_string(), font_id.clone(), color));
    if full.rect.width() <= max_w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut end = chars.len();
    while end > 0 {
        let mut candidate: String = chars[..end].iter().collect();
        candidate.push('…');
        let galley = ui.fonts(|f| f.layout_no_wrap(candidate.clone(), font_id.clone(), color));
        if galley.rect.width() <= max_w {
            return candidate;
        }
        end -= 1;
    }
    "…".to_string()
}

const TOPO_NODE_H: f32 = 112.0;

/// 横向拓扑链路中的一个节点框：标题 + 键值明细。宽度固定，便于四个节点等宽排布。
fn topo_node(
    ui: &mut egui::Ui,
    t: &Theme,
    title: &str,
    subtitle: &str,
    lines: &[(String, String, egui::Color32)],
    width: f32,
) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, TOPO_NODE_H), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, egui::CornerRadius::same(7), t.surface);
    p.rect_stroke(
        rect,
        egui::CornerRadius::same(7),
        egui::Stroke::new(1.0_f32, t.border),
        egui::StrokeKind::Outside,
    );

    let inner_x = rect.min.x + 10.0;
    let inner_w = (width - 20.0).max(0.0);
    let label_w = 40.0_f32;
    let value_x = inner_x + label_w + 6.0;
    let value_w = (inner_w - label_w - 6.0).max(0.0);
    let mut y = rect.min.y + 8.0;

    let title_font = egui::FontId::new(11.5, egui::FontFamily::Proportional);
    p.text(
        egui::Pos2::new(inner_x, y),
        egui::Align2::LEFT_TOP,
        fit_text(ui, title, title_font.clone(), t.text, inner_w),
        title_font,
        t.text,
    );
    y += 16.0;

    let sub_font = egui::FontId::new(9.5, egui::FontFamily::Monospace);
    p.text(
        egui::Pos2::new(inner_x, y),
        egui::Align2::LEFT_TOP,
        fit_text(ui, subtitle, sub_font.clone(), t.muted, inner_w),
        sub_font,
        t.muted,
    );
    y += 16.0;
    p.line_segment(
        [
            egui::Pos2::new(inner_x, y - 3.0),
            egui::Pos2::new(rect.max.x - 10.0, y - 3.0),
        ],
        egui::Stroke::new(1.0_f32, t.grid),
    );

    let key_font = egui::FontId::new(10.0, egui::FontFamily::Proportional);
    let value_font = egui::FontId::new(10.5, egui::FontFamily::Monospace);
    for (k, v, c) in lines {
        p.text(
            egui::Pos2::new(inner_x, y),
            egui::Align2::LEFT_TOP,
            fit_text(ui, k, key_font.clone(), t.muted, label_w - 2.0),
            key_font.clone(),
            t.muted,
        );
        p.text(
            egui::Pos2::new(value_x, y),
            egui::Align2::LEFT_TOP,
            fit_text(ui, v, value_font.clone(), *c, value_w),
            value_font.clone(),
            *c,
        );
        y += 15.0;
    }
}

/// 节点之间的完整箭头连线：一条不被标注打断的线，数据（RTT / 链路类型）显示在线上方。
fn topo_link(ui: &mut egui::Ui, t: &Theme, label: &str, width: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, TOPO_NODE_H), egui::Sense::hover());
    let p = ui.painter();
    let y = rect.center().y;
    // 整段连线一次画完，中间不再被文字背景块切断。
    p.line_segment(
        [
            egui::Pos2::new(rect.min.x, y),
            egui::Pos2::new(rect.max.x - 7.0, y),
        ],
        egui::Stroke::new(1.5_f32, t.accent),
    );
    // 箭头（右向三角），主题自适应，尖端贴到下一个节点。
    let tip = egui::Pos2::new(rect.max.x, y);
    p.add(egui::Shape::convex_polygon(
        vec![
            tip,
            egui::Pos2::new(tip.x - 9.0, y - 4.5),
            egui::Pos2::new(tip.x - 9.0, y + 4.5),
        ],
        t.accent,
        egui::Stroke::NONE,
    ));
    if !label.is_empty() {
        let label_font = egui::FontId::new(9.5, egui::FontFamily::Monospace);
        let max_w = (width - 2.0).max(0.0);
        // 标注放在箭头上方的空白区，不再用背景块压住线条。
        p.text(
            egui::Pos2::new(rect.center().x, y - 9.0),
            egui::Align2::CENTER_BOTTOM,
            fit_text(ui, label, label_font.clone(), t.text, max_w),
            label_font,
            t.text,
        );
    }
}

/// 拓扑远程端点行：绿点 + 次数×进程 + 标签/RTT/内外网 + IP。
/// 宽窗口用一行三列铺满，窄窗口退回两行，始终按真实字宽截断避免重叠。
fn peer_row(ui: &mut egui::Ui, t: &Theme, p: &TopoPeer) {
    let row_h = 32.0_f32;
    let (r, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), row_h),
        egui::Sense::hover(),
    );
    let pnt = ui.painter();
    let cy = r.center().y;
    let left_x = r.min.x + 22.0;
    pnt.circle_filled(
        egui::Pos2::new(r.min.x + 10.0, cy),
        3.5,
        if p.established { t.ok } else { t.muted },
    );

    let process = format!("{}× {}", p.conn_count, p.process);
    let meta = format!(
        "{}  ·  {}  ·  {}",
        p.label,
        p.rtt,
        if p.is_local { "局域网" } else { "公网" }
    );
    let proc_font = egui::FontId::new(11.5, egui::FontFamily::Proportional);
    let meta_font = egui::FontId::new(10.5, egui::FontFamily::Proportional);
    let ip_font = egui::FontId::new(11.5, egui::FontFamily::Monospace);

    if r.width() >= 620.0 {
        let usable = r.width() - 34.0;
        let mut proc_w = (usable * 0.44).max(220.0);
        let mut meta_w = (usable * 0.30).max(150.0);
        let mut ip_w = usable - proc_w - meta_w - 24.0;
        if ip_w < 120.0 {
            ip_w = 120.0;
            proc_w = ((usable - ip_w - 24.0) * 0.60).max(180.0);
            meta_w = (usable - ip_w - proc_w - 24.0).max(100.0);
        }
        let meta_x = left_x + proc_w + 12.0;
        pnt.text(
            egui::Pos2::new(left_x, cy),
            egui::Align2::LEFT_CENTER,
            fit_text(ui, &process, proc_font.clone(), t.text, proc_w),
            proc_font,
            t.text,
        );
        pnt.text(
            egui::Pos2::new(meta_x, cy),
            egui::Align2::LEFT_CENTER,
            fit_text(ui, &meta, meta_font.clone(), t.muted, meta_w),
            meta_font,
            t.muted,
        );
        pnt.text(
            egui::Pos2::new(r.max.x - 8.0, cy),
            egui::Align2::RIGHT_CENTER,
            fit_text(ui, &p.ip, ip_font.clone(), t.text, ip_w),
            ip_font,
            t.text,
        );
    } else {
        let ip_w = (r.width() * 0.34).clamp(96.0, 180.0);
        pnt.text(
            egui::Pos2::new(left_x, r.min.y + 10.0),
            egui::Align2::LEFT_CENTER,
            fit_text(
                ui,
                &process,
                proc_font.clone(),
                t.text,
                (r.width() - 34.0 - ip_w).max(0.0),
            ),
            proc_font,
            t.text,
        );
        pnt.text(
            egui::Pos2::new(r.max.x - 4.0, r.min.y + 10.0),
            egui::Align2::RIGHT_CENTER,
            fit_text(ui, &p.ip, ip_font.clone(), t.text, ip_w),
            ip_font,
            t.text,
        );
        pnt.text(
            egui::Pos2::new(left_x, r.min.y + 23.0),
            egui::Align2::LEFT_CENTER,
            fit_text(ui, &meta, meta_font.clone(), t.muted, r.width() - 30.0),
            meta_font,
            t.muted,
        );
    }
    pnt.line_segment(
        [
            egui::Pos2::new(r.min.x, r.max.y),
            egui::Pos2::new(r.max.x, r.max.y),
        ],
        egui::Stroke::new(1.0_f32, t.grid),
    );
}

fn section(
    ui: &mut egui::Ui,
    t: &Theme,
    title: &str,
    sub: &str,
    body: impl FnOnce(&mut egui::Ui),
) {
    ui.add_space(3.0);
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(3.0, 14.0), egui::Sense::hover());
        ui.painter()
            .rect_filled(r, egui::CornerRadius::same(1), t.chevron_open);
        ui.add_space(6.0);
        ui.label(egui::RichText::new(title).size(13.0).strong().color(t.text));
        if !sub.is_empty() {
            ui.label(egui::RichText::new(sub).size(11.0).color(t.muted));
        }
    });
    ui.add_space(5.0);
    body(ui);
    ui.add_space(10.0);
}

/// 指标卡：圆角面板 + 左侧语义色细条 + 小标签 + 大号等宽数值。
fn metric(ui: &mut egui::Ui, t: &Theme, label: &str, value: &str, color: egui::Color32, w: f32) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(w, 62.0), egui::Sense::hover());
    let p = ui.painter();
    // 先铺描边色再覆盖内芯，避免依赖不同 egui 版本的 rect_stroke 签名。
    p.rect_filled(r, egui::CornerRadius::same(6), t.border);
    p.rect_filled(r.shrink(1.0), egui::CornerRadius::same(5), t.surface);
    p.rect_filled(
        egui::Rect::from_min_size(r.min, egui::vec2(3.0, r.height())),
        egui::CornerRadius::same(1),
        color,
    );
    p.text(
        egui::Pos2::new(r.min.x + 14.0, r.min.y + 11.0),
        egui::Align2::LEFT_TOP,
        label,
        egui::FontId::new(11.0, egui::FontFamily::Proportional),
        t.muted,
    );
    p.text(
        egui::Pos2::new(r.min.x + 14.0, r.min.y + 29.0),
        egui::Align2::LEFT_TOP,
        value,
        egui::FontId::new(17.0, egui::FontFamily::Monospace),
        color,
    );
}

/// 胶囊状态标签（Fluent 风格），用于顶栏的实时指标。
fn chip(ui: &mut egui::Ui, t: &Theme, text: &str, color: egui::Color32, width: f32) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(width, 24.0), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, egui::CornerRadius::same(12), t.surface2);
    p.circle_filled(egui::Pos2::new(r.min.x + 11.0, r.center().y), 3.5, color);
    p.text(
        egui::Pos2::new(r.min.x + 21.0, r.center().y),
        egui::Align2::LEFT_CENTER,
        text,
        egui::FontId::new(11.0, egui::FontFamily::Monospace),
        t.text,
    );
}

/// 实时吞吐趋势图：柱状 + 折线 + 网格 + 图例。比终端方块图更细，但信息量相当。
fn throughput_chart(ui: &mut egui::Ui, t: &Theme, rx: &[f64], tx: &[f64]) {
    egui::Frame::new()
        .fill(t.surface)
        .stroke(egui::Stroke::new(1.0_f32, t.border))
        .corner_radius(6.0)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            let w = ui.available_width();
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("实时吞吐趋势").size(13.0).strong().color(t.text));
                ui.label(
                    egui::RichText::new(format!("最近 {} 次采样", rx.len()))
                        .size(11.0)
                        .color(t.muted),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(egui::RichText::new("■ 发送").size(11.0).color(t.tx));
                    ui.label(egui::RichText::new("■ 接收").size(11.0).color(t.rx));
                });
            });
            ui.add_space(4.0);
            let (r, _) = ui.allocate_exact_size(egui::vec2(w, 112.0), egui::Sense::hover());
            let p = ui.painter();

            for k in 1..=3 {
                let y = r.min.y + r.height() * k as f32 / 4.0;
                p.line_segment(
                    [egui::Pos2::new(r.min.x, y), egui::Pos2::new(r.max.x, y)],
                    egui::Stroke::new(1.0_f32, t.grid),
                );
            }
            p.line_segment(
                [egui::Pos2::new(r.min.x, r.max.y), egui::Pos2::new(r.max.x, r.max.y)],
                egui::Stroke::new(1.0_f32, t.border),
            );

            let n = rx.len().max(1);
            let max = rx
                .iter()
                .chain(tx.iter())
                .cloned()
                .fold(0.0_f64, f64::max)
                .max(1.0);
            // 柱宽封顶：采样点少时也是细柱 + 折线，而不是铺满整幅的大色块。
            let bw = (r.width() / n as f32).min(12.0);
            let half = (bw / 2.0 - 1.0).max(1.0);
            for (vals, color, xoff) in [(rx, t.rx, 0.0_f32), (tx, t.tx, bw / 2.0)] {
                let mut prev: Option<egui::Pos2> = None;
                for i in 0..n {
                    let Some(&v) = vals.get(i) else { continue; };
                    let x = r.min.x + i as f32 * bw + xoff;
                    let h = ((v / max) as f32 * (r.height() - 6.0)).max(1.0);
                    let y = r.max.y - h;
                    p.rect_filled(
                        egui::Rect::from_min_size(egui::Pos2::new(x + 0.5, y), egui::vec2(half, h)),
                        egui::CornerRadius::same(1),
                        color.gamma_multiply(0.28),
                    );
                    let pt = egui::Pos2::new(x + half / 2.0, y);
                    if let Some(q) = prev {
                        p.line_segment([q, pt], egui::Stroke::new(1.4_f32, color));
                    }
                    prev = Some(pt);
                }
            }

            let peak = format!("峰值 {}", format_rate(max));
            p.text(
                egui::Pos2::new(r.max.x - 4.0, r.min.y + 4.0),
                egui::Align2::RIGHT_TOP,
                peak,
                egui::FontId::new(10.5, egui::FontFamily::Monospace),
                t.muted,
            );
            if rx.len() < 30 {
                p.text(
                    egui::Pos2::new(r.min.x + r.width() * 0.45, r.center().y),
                    egui::Align2::LEFT_CENTER,
                    "采样积累中 · 满 90 次后覆盖整个时间轴",
                    egui::FontId::new(10.5, egui::FontFamily::Proportional),
                    t.muted,
                );
            }
        });
}

/// 出站活动序列：用等宽块字符拼成迷你 sparkline，作为表格里的一列。
fn spark_text(vals: &[u64]) -> String {
    const BARS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    if vals.is_empty() {
        return "········".into();
    }
    let max = vals.iter().copied().max().unwrap_or(1).max(1);
    vals.iter()
        .rev()
        .take(8)
        .map(|v| BARS[((*v as f64 / max as f64) * 7.0) as usize])
        .collect::<String>()
}

/// 顶栏左侧的 logo：外环 + 节点 + 中心脉冲，呼应桌面图标。
fn draw_logo(p: &egui::Painter, center: egui::Pos2, t: &Theme) {
    p.circle_stroke(center, 9.0, egui::Stroke::new(2.0_f32, t.accent));
    for (dx, dy) in [(0.0, -9.0), (8.0, 4.5), (-8.0, 4.5)] {
        p.circle_filled(
            egui::Pos2::new(center.x + dx, center.y + dy),
            2.2,
            t.accent,
        );
    }
    p.circle_filled(center, 2.6, t.text);
}

fn verdict_zh(v: &netwatch::collectors::egress::Verdict) -> String {
    use netwatch::collectors::egress::Verdict;
    match v {
        Verdict::Sni => "符合·域名".into(),
        Verdict::Ip => "符合·IP".into(),
        Verdict::Asn(_) => "宽泛·ASN".into(),
        Verdict::Ech => "名称不可读".into(),
        Verdict::Blocked(_) => "已阻断".into(),
        Verdict::Drift => "偏离基线".into(),
        Verdict::NoRule => "未声明规则".into(),
        Verdict::Undeclared => "未声明·严格".into(),
        Verdict::NoPolicy => "观察中".into(),
    }
}

fn format_rate(bps: f64) -> String {
    if bps >= 1_000_000.0 {
        format!("{:.1} MB/s", bps / 1_000_000.0)
    } else if bps >= 1_000.0 {
        format!("{:.1} KB/s", bps / 1_000.0)
    } else {
        format!("{bps:.0} B/s")
    }
}

/// 出站基线字节：抓包未运行时速率缺失，累计值恒为 0，此时不显示「0 B」
/// 这种看似确证的读数，与命令行版出站页的 `vol()` 一致改为破折号。
fn egress_vol(b: u64) -> String {
    if b == 0 { "—".into() } else { format_bytes(b) }
}

fn format_bytes(b: u64) -> String {
    if b >= 1_000_000_000 {
        format!("{:.2} GB", b as f64 / 1_000_000_000.0)
    } else if b >= 1_000_000 {
        format!("{:.1} MB", b as f64 / 1_000_000.0)
    } else if b >= 1_000 {
        format!("{:.1} KB", b as f64 / 1_000.0)
    } else {
        format!("{b} B")
    }
}

/// 收集器写入的 info 形如 `192.168.0.32:39542 → 199.232.137.176:443 [ACK]
/// Seq=… Win=…`，导出与过滤需要完整端点。但数据包页左侧已有「源」「目的」
/// 两列，摘要再重复端点会挤掉标志位和序号这些真正区分数据包的信息。
/// 与命令行版 `ui::packets::info_after_endpoints` 同一套规则：只有剥掉
/// 两端端点后仍有内容时才剥离，仅含端点的摘要保持原样。
fn info_after_endpoints(info: &str) -> &str {
    let Some((src, rest)) = info.split_once(" → ") else {
        return info;
    };
    if src.contains(' ') {
        return info;
    }
    match rest.split_once(' ') {
        Some((_dst, tail)) if !tail.trim().is_empty() => tail.trim_start(),
        _ => info,
    }
}

// ─────────────────────────── 主循环 ───────────────────────────

impl eframe::App for NetwatchGui {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.paused {
            self.pull_snapshot();
        }
        ctx.request_repaint_after(Duration::from_millis(200));
        let t = theme(self.dark_mode);

        // 键盘：与命令窗口一致的 1-0 切标签 / P 暂停 / Q 退出 / F1 关于。
        // 文本框聚焦时不抢按键。
        let typing = ctx.memory(|m| m.focused().is_some());
        let mut tab_key: Option<usize> = None;
        let mut toggle_pause = false;
        let mut quit = false;
        let mut about = false;
        if !typing {
            ctx.input(|i| {
                let keys = [
                    egui::Key::Num1, egui::Key::Num2, egui::Key::Num3, egui::Key::Num4,
                    egui::Key::Num5, egui::Key::Num6, egui::Key::Num7, egui::Key::Num8,
                    egui::Key::Num9, egui::Key::Num0,
                ];
                for (idx, k) in keys.iter().enumerate() {
                    if i.key_pressed(*k) {
                        tab_key = Some(idx);
                    }
                }
                toggle_pause = i.key_pressed(egui::Key::P);
                quit = i.key_pressed(egui::Key::Q);
                about = i.key_pressed(egui::Key::F1);
            });
        }
        if let Some(i) = tab_key {
            self.tab = i;
        }
        if toggle_pause {
            self.paused = !self.paused;
        }
        if about {
            self.show_about = true;
        }
        if quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }

        // 菜单栏（Windows 习惯：文件 / 帮助）
        let mut want_quit = false;
        let mut want_about = false;
        egui::TopBottomPanel::top("menu_bar")
            .exact_height(30.0)
            .frame(
                egui::Frame::new()
                    .fill(t.surface)
                    .inner_margin(egui::Margin::symmetric(12, 4)),
            )
            .show(ctx, |ui| {
                egui::menu::bar(ui, |ui| {
                    // 不写死文字颜色：让 egui 按 inactive / hovered / active / open
                    // 状态自动取对应前景色，深浅主题与点击态都能保持对比度。
                    let item = |s: &str| egui::RichText::new(s).size(12.5);
                    ui.menu_button(item("文件"), |ui| {
                        if ui.button(item("退出")).clicked() {
                            want_quit = true;
                            ui.close_menu();
                        }
                    });
                    ui.menu_button(item("帮助"), |ui| {
                        if ui.button(item("关于 Netwatch")).clicked() {
                            want_about = true;
                            ui.close_menu();
                        }
                    });
                });
            });
        if want_quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if want_about {
            self.show_about = true;
        }

        // 应用标题栏：logo + 标题 + 实时胶囊指标 + 操作按钮
        let mut theme_clicked = false;
        let mut pause_clicked = false;
        egui::TopBottomPanel::top("app_header")
            .exact_height(52.0)
            .frame(
                egui::Frame::new()
                    .fill(t.surface)
                    .inner_margin(egui::Margin::symmetric(14, 8)),
            )
            .show(ctx, |ui| {
                // 单层水平布局：嵌套 vertical 会把面板撑高并裁掉右侧内容。
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(20.0, 26.0), egui::Sense::hover());
                    draw_logo(ui.painter(), r.center(), &t);
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new("Netwatch 网络监控")
                            .size(14.0)
                            .strong()
                            .color(t.text),
                    );
                    ui.label(
                        egui::RichText::new("实时抓包 · 连接归因 · 出站基线")
                            .size(10.5)
                            .color(t.muted),
                    );

                    let rx: f64 = self.snap.interfaces.iter().map(|i| i.rx_rate).sum();
                    let tx: f64 = self.snap.interfaces.iter().map(|i| i.tx_rate).sum();
                    let drops = self.snap.capture_drops;
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if ui.button(if self.dark_mode { "浅色" } else { "深色" }).clicked() {
                            theme_clicked = true;
                        }
                        if ui.button(if self.paused { "继续" } else { "暂停" }).clicked() {
                            pause_clicked = true;
                        }
                        chip(ui, &t, &format!("丢包 {}", drops),
                            if drops > 0 { t.bad } else { t.muted }, 100.0);
                        chip(ui, &t, &format!("发送 {}", format_rate(tx)), t.tx, 146.0);
                        chip(ui, &t, &format!("接收 {}", format_rate(rx)), t.rx, 146.0);
                    });
                });
            });
        if theme_clicked {
            self.dark_mode = !self.dark_mode;
            apply_theme(ctx, self.dark_mode);
        }
        if pause_clicked {
            self.paused = !self.paused;
        }

        // 标签条：紧凑导航，选中项蓝色底 + 底部 2px 指示线
        let mut clicked_tab: Option<usize> = None;
        egui::TopBottomPanel::top("tab_strip")
            .exact_height(34.0)
            .frame(
                egui::Frame::new()
                    .fill(t.bg)
                    .inner_margin(egui::Margin::symmetric(10, 4)),
            )
            .show(ctx, |ui| {
                // 让 egui 精确等分 10 列，避免手算宽度把末尾标签挤出视口。
                let current = self.tab;
                ui.columns(TABS.len(), |cols| {
                    for (i, col) in cols.iter_mut().enumerate() {
                        let (cell, resp) = col.allocate_exact_size(
                            egui::vec2(col.available_width(), 26.0),
                            egui::Sense::click(),
                        );
                        let p = col.painter();
                        let sel = current == i;
                        if sel {
                            p.rect_filled(
                                cell.shrink2(egui::vec2(2.0, 1.0)),
                                egui::CornerRadius::same(5),
                                t.accent_soft,
                            );
                            p.rect_filled(
                                egui::Rect::from_min_size(
                                    egui::Pos2::new(cell.min.x + 8.0, cell.max.y - 3.0),
                                    egui::vec2(cell.width() - 16.0, 2.0),
                                ),
                                egui::CornerRadius::same(1),
                                t.accent,
                            );
                        } else if resp.hovered() {
                            p.rect_filled(
                                cell.shrink2(egui::vec2(2.0, 1.0)),
                                egui::CornerRadius::same(5),
                                t.hover,
                            );
                        }
                        p.text(
                            cell.center(),
                            egui::Align2::CENTER_CENTER,
                            TABS[i],
                            egui::FontId::new(12.5, egui::FontFamily::Proportional),
                            if sel { t.accent } else { t.text },
                        );
                        if resp.clicked() {
                            clicked_tab = Some(i);
                        }
                    }
                });
            });
        if let Some(i) = clicked_tab {
            self.tab = i;
        }

        // 底部状态栏：当前页 + 采集统计（Windows 状态栏习惯，不写终端式编号提示）
        let status_left = format!(
            "{}   ·   {}",
            TABS[self.tab],
            if self.paused { "已暂停" } else { "实时采集中" }
        );
        egui::TopBottomPanel::bottom("status_bar")
            .exact_height(26.0)
            .frame(
                egui::Frame::new()
                    .fill(t.surface)
                    .inner_margin(egui::Margin::symmetric(12, 4)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(status_left.as_str())
                            .size(10.5)
                            .color(t.muted),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let ratio = if self.snap.capture_received > 0 {
                            self.snap.capture_drops as f64 / self.snap.capture_received as f64 * 100.0
                        } else {
                            0.0
                        };
                        ui.label(
                            egui::RichText::new(format!(
                                "刷新 #{}   ·   缓存 {}   ·   收 {} / 丢 {}   ·   丢包率 {:.3}%   ·   v{}",
                                self.snap.tick_count,
                                self.snap.packet_count,
                                self.snap.capture_received,
                                self.snap.capture_drops,
                                ratio,
                                env!("CARGO_PKG_VERSION")
                            ))
                            .size(10.5)
                            .color(t.muted),
                        );
                    });
                });
            });

        // 中央内容区：整屏铺满，滚动区不做自动收缩
        let tab = self.tab;
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(t.bg)
                    .inner_margin(egui::Margin::symmetric(12, 8)),
            )
            .show(ctx, |ui| {
                if let Some(err) = &self.snap.last_error {
                    ui.colored_label(t.bad, format!("采集提示：{err}"));
                    ui.add_space(4.0);
                }
                if let Some(result) = self.kill_result.clone() {
                    ui.horizontal(|ui| {
                        ui.colored_label(t.accent, &result);
                        if ui.small_button("关闭").clicked() {
                            self.kill_result = None;
                        }
                    });
                    ui.add_space(4.0);
                }
                egui::ScrollArea::vertical()
                    .id_salt("main_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| match tab {
                        0 => self.render_dashboard(ui, &t),
                        1 => self.render_connections(ui, &t),
                        2 => self.render_interfaces(ui, &t),
                        3 => self.render_packets(ui, &t),
                        4 => self.render_stats(ui, &t),
                        5 => self.render_topology(ui, &t),
                        6 => self.render_timeline(ui, &t),
                        7 => self.render_processes(ui, &t),
                        8 => self.render_diagnose(ui, &t),
                        9 => self.render_egress(ui, &t),
                        _ => {}
                    });
            });

        // 「关于」对话框
        if self.show_about {
            let mut open = true;
            let mut close_clicked = false;
            egui::Window::new("关于 Netwatch")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(8.0);
                        let (r, _) = ui.allocate_exact_size(egui::vec2(40.0, 32.0), egui::Sense::hover());
                        draw_logo(ui.painter(), r.center(), &t);
                        ui.add_space(6.0);
                        ui.heading("Netwatch 网络监控");
                        ui.label(
                            egui::RichText::new(format!(
                                "版本 {} · Windows x64 中文版",
                                env!("CARGO_PKG_VERSION")
                            ))
                            .size(11.5)
                            .color(t.muted),
                        );
                        ui.add_space(6.0);
                        ui.separator();
                        ui.label("原生窗口前端（egui）+ 全功能采集核心");
                        ui.label(
                            egui::RichText::new("维护者：wuya51").size(11.5).color(t.text),
                        );
                        ui.hyperlink_to(
                            egui::RichText::new("https://github.com/wuya51/netwatch").size(11.0),
                            "https://github.com/wuya51/netwatch",
                        );
                        ui.label(
                            egui::RichText::new("采集核心基于 matthart1983/netwatch（MIT）二次开发")
                                .size(10.5)
                                .color(t.muted),
                        );
                        ui.label(
                            egui::RichText::new("界面为 Windows 风格深色主题，采集逻辑与命令行版一致")
                                .size(11.0)
                                .color(t.muted),
                        );
                        ui.add_space(10.0);
                        if ui.button("关闭").clicked() {
                            close_clicked = true;
                        }
                        ui.add_space(6.0);
                    });
                });
            if !open || close_clicked {
                self.show_about = false;
            }
        }

        // 右键「结束进程」的二次确认：同名进程的所有 PID 一起结束
        if let Some((name, pids)) = self.confirm_kill.clone() {
            let mut decide: Option<bool> = None;
            egui::Modal::new(egui::Id::new("confirm_kill")).show(ctx, |ui| {
                    ui.set_width(360.0);
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new("结束进程").size(15.0).strong().color(t.text),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(format!(
                            "确定结束 {} 的 {} 个进程吗？",
                            name,
                            pids.len()
                        ))
                        .size(13.0)
                        .strong()
                        .color(t.text),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(format!(
                            "PID：{}",
                            pids.iter()
                                .map(|p| p.to_string())
                                .collect::<Vec<_>>()
                                .join(", ")
                        ))
                        .size(11.0)
                        .color(t.muted),
                    );
                    ui.add_space(6.0);
                    ui.colored_label(
                        t.warn,
                        "结束程序会立即丢弃未保存的数据；系统组件可能导致系统不稳定。",
                    );
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if ui.button("确认结束").clicked() {
                            decide = Some(true);
                        }
                        if ui.button("取消").clicked() {
                            decide = Some(false);
                        }
                    });
                    ui.add_space(4.0);
            });
            if decide == Some(true) {
                let (ok, fail) = terminate_pids(&pids);
                self.kill_result = Some(format!(
                    "{}：已结束 {} 个，失败 {} 个（进程已退出或权限不足）",
                    name, ok, fail
                ));
                self.confirm_kill = None;
            } else if decide == Some(false) {
                self.confirm_kill = None;
            }
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let _ = self._cmd_tx.send(GuiCommand::Shutdown);
    }
}

// ─────────────────────────── 各标签页 ───────────────────────────

impl NetwatchGui {
    fn render_dashboard(&mut self, ui: &mut egui::Ui, t: &Theme) {
        let ifaces = self.snap.interfaces.clone();
        let conns = self.snap.connections.clone();
        let rx_history = self.hist_rx.clone();
        let tx_history = self.hist_tx.clone();

        let total_rx: f64 = ifaces.iter().map(|i| i.rx_rate).sum();
        let total_tx: f64 = ifaces.iter().map(|i| i.tx_rate).sum();
        let total_drops: u64 = ifaces.iter().map(|i| i.drops).sum();

        let cards: Vec<(&str, String, egui::Color32)> = vec![
            ("网络接口", ifaces.len().to_string(), t.accent),
            ("活动连接", conns.len().to_string(), t.accent),
            ("接收速率", format_rate(total_rx), t.rx),
            ("发送速率", format_rate(total_tx), t.tx),
            ("累计丢包", total_drops.to_string(),
                if total_drops > 0 { t.warn } else { t.muted }),
        ];
        ui.columns(5, |cols| {
            for (i, (label, value, color)) in cards.iter().enumerate() {
                let w = cols[i].available_width();
                metric(&mut cols[i], t, label, value, *color, w);
            }
        });
        ui.add_space(6.0);

        throughput_chart(ui, t, &rx_history, &tx_history);

        let cols = [
            Col::new("接口", 2.2),
            Col::new("接收速率", 1.4).right(),
            Col::new("发送速率", 1.4).right(),
            Col::new("接收总量", 1.4).right(),
            Col::new("发送总量", 1.4).right(),
            Col::new("丢包", 0.9).right(),
        ];
        let rows: Vec<Vec<Cell>> = ifaces
            .iter()
            .map(|i| {
                vec![
                    txt(i.name.clone()),
                    tint(num(format_rate(i.rx_rate)), t.rx),
                    tint(num(format_rate(i.tx_rate)), t.tx),
                    num(format_bytes(i.rx_total)),
                    num(format_bytes(i.tx_total)),
                    tint(num(i.drops.to_string()), if i.drops > 0 { t.warn } else { t.muted }),
                ]
            })
            .collect();
        section(ui, t, "接口实时速率", "按接收速率观测的活动网卡", |ui| {
            table(ui, t, &cols, &rows, "正在采集接口数据…");
        });

        let cols2 = [
            Col::new("协议", 0.7),
            Col::new("进程 (PID)", 2.0),
            Col::new("本地地址", 2.0),
            Col::new("远程地址", 2.2),
            Col::new("状态", 1.2),
            Col::new("重传", 0.7).right(),
        ];
        let rows2: Vec<Vec<Cell>> = conns
            .iter()
            .take(20)
            .map(|c| {
                let proc = match (&c.process, c.pid) {
                    (Some(p), Some(pid)) => format!("{p} ({pid})"),
                    (Some(p), None) => p.clone(),
                    // 有 PID 但拿不到进程名，通常是进程已退出或无权读取；
                    // 统一写成「系统残留」，不让人误读成抓包漏抓。
                    (None, Some(pid)) => format!("系统残留 (PID {pid})"),
                    (None, None) => "系统残留 (TIME_WAIT)".into(),
                };
                vec![
                    txt(c.protocol.clone()),
                    txt(proc),
                    num(c.local_addr.clone()),
                    num(c.remote_addr.clone()),
                    tint(txt(c.state.clone()), if c.state.to_uppercase().contains("ESTAB") { t.ok } else { t.muted }),
                    tint(num(c.retransmits.to_string()), if c.retransmits > 10 { t.bad } else { t.muted }),
                ]
            })
            .collect();
        section(ui, t, "活跃连接", "最近 20 条 · 完整列表见「连接」标签", |ui| {
            table(ui, t, &cols2, &rows2, "暂无连接数据…");
        });
    }

    fn render_connections(&mut self, ui: &mut egui::Ui, t: &Theme) {
        let f = self.filter.to_lowercase();
        let conns = self.snap.connections.clone();
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("连接明细").size(13.0).strong().color(t.text));
            ui.label(
                egui::RichText::new(format!(
                    "共 {} 条连接 · 按进程名合并，展开后看各 PID 明细；进程名右键结束全部 PID",
                    conns.len()
                ))
                .size(11.0)
                .color(t.muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.filter)
                        .hint_text("过滤地址 / 进程…")
                        .desired_width(220.0),
                );
            });
        });
        ui.add_space(6.0);

        // 按进程名合并：同名不同 PID 归到一组，标题显示「(N个)」，
        // 展开后再按 PID 分小组；无进程名的统一叫「系统残留」，不再出现「未知」。
        let mut groups: Vec<(String, Vec<ConnRow>)> = Vec::new();
        let mut index: std::collections::HashMap<String, usize> =
            std::collections::HashMap::new();
        for c in &conns {
            let effective = c
                .process
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "系统残留".into());
            let pid_text = c.pid.map(|p| p.to_string()).unwrap_or_default();
            if !f.is_empty()
                && !c.remote_addr.to_lowercase().contains(&f)
                && !c.local_addr.to_lowercase().contains(&f)
                && !effective.to_lowercase().contains(&f)
                && !pid_text.contains(&f)
            {
                continue;
            }
            if let Some(&i) = index.get(&effective) {
                groups[i].1.push(c.clone());
            } else {
                index.insert(effective.clone(), groups.len());
                groups.push((effective, vec![c.clone()]));
            }
        }
        groups.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then_with(|| a.0.cmp(&b.0)));

        let cols = [
            Col::new("协议", 0.7),
            Col::new("本地地址", 2.0),
            Col::new("远程地址", 2.2),
            Col::new("状态", 1.2),
            Col::new("应用", 1.2),
            Col::new("重传", 0.7).right(),
            Col::new("RTT(ms)", 0.9).right(),
        ];
        egui::Frame::new()
            .fill(t.surface)
            .stroke(egui::Stroke::new(1.0_f32, t.border))
            .corner_radius(6.0)
            .inner_margin(egui::Margin::symmetric(6, 4))
            .show(ui, |ui| {
                if groups.is_empty() {
                    ui.label(egui::RichText::new("没有匹配的连接…").color(t.muted));
                    return;
                }
                for (name, rows) in &groups {
                    let open = self.expanded_conn.contains(name);
                    let pids: std::collections::BTreeSet<Option<u32>> =
                        rows.iter().map(|c| c.pid).collect();
                    let label = format!("{} ({}个)", name, pids.len());
                    let n = rows.len();
                    let established = rows
                        .iter()
                        .filter(|c| c.state.to_uppercase().contains("ESTAB"))
                        .count();
                    let retrans: u32 = rows.iter().map(|c| c.retransmits).sum();
                    let right = vec![
                        (format!("{n} 条"), t.text),
                        (format!("已建立 {established}"), t.ok),
                        (format!("重传 {retrans}"), if retrans > 10 { t.bad } else { t.muted }),
                    ];
                    let resp = tree_row(ui, t, open, &label, t.text, &right, 4.0);
                    // 进程名上右键：同名进程的所有 PID 一起结束；
                    // 「系统残留」没有可结束的 PID，不给这个入口。
                    if name != "系统残留" {
                        let kill_pids: Vec<u32> = rows
                            .iter()
                            .filter_map(|c| c.pid)
                            .collect::<std::collections::BTreeSet<_>>()
                            .into_iter()
                            .collect();
                        if !kill_pids.is_empty() {
                            resp.context_menu(|ui| {
                                if ui
                                    .button(format!("结束进程（全部 {} 个 PID）", kill_pids.len()))
                                    .clicked()
                                {
                                    self.confirm_kill = Some((name.clone(), kill_pids.clone()));
                                    ui.close_menu();
                                }
                            });
                        }
                    }
                    if resp.clicked() {
                        if open {
                            self.expanded_conn.remove(name);
                        } else {
                            self.expanded_conn.insert(name.clone());
                        }
                    }
                    if open {
                        // 第二层：同一进程名的各个 PID
                        for pid in &pids {
                            let prows: Vec<&ConnRow> =
                                rows.iter().filter(|c| c.pid == *pid).collect();
                            let pkey = (name.clone(), *pid);
                            let popen = self.expanded_conn_pid.contains(&pkey);
                            let plabel = match pid {
                                Some(p) => format!("PID {p} · {} 条", prows.len()),
                                None => format!("无 PID · {} 条", prows.len()),
                            };
                            let pest = prows
                                .iter()
                                .filter(|c| c.state.to_uppercase().contains("ESTAB"))
                                .count();
                            let pretrans: u32 = prows.iter().map(|c| c.retransmits).sum();
                            let pright = vec![
                                (format!("已建立 {pest}"), t.ok),
                                (format!("重传 {pretrans}"), if pretrans > 10 { t.bad } else { t.muted }),
                            ];
                            let presp = tree_row(ui, t, popen, &plabel, t.muted, &pright, 20.0);
                            if presp.clicked() {
                                if popen {
                                    self.expanded_conn_pid.remove(&pkey);
                                } else {
                                    self.expanded_conn_pid.insert(pkey);
                                }
                            }
                            if popen {
                                let drows: Vec<Vec<Cell>> = prows
                                    .iter()
                                    .map(|c| {
                                        vec![
                                            txt(c.protocol.clone()),
                                            num(c.local_addr.clone()),
                                            num(c.remote_addr.clone()),
                                            tint(
                                                txt(c.state.clone()),
                                                if c.state.to_uppercase().contains("ESTAB") {
                                                    t.ok
                                                } else {
                                                    t.muted
                                                },
                                            ),
                                            txt(c.app_protocol.clone()),
                                            tint(
                                                num(c.retransmits.to_string()),
                                                if c.retransmits > 10 { t.bad } else { t.muted },
                                            ),
                                            num(c.rtt_ms.map(|r| format!("{r:.1}")).unwrap_or_default()),
                                        ]
                                    })
                                    .collect();
                                indented_table(ui, t, &cols, &drows, "");
                            }
                        }
                    }
                }
            });
    }

    fn render_interfaces(&mut self, ui: &mut egui::Ui, t: &Theme) {
        let ifaces = self.snap.interfaces.clone();
        let net = self.snap.net.clone();
        section(
            ui,
            t,
            "网络接口",
            &format!(
                "{} 活跃 · {} 空闲 · IP / 角色 / MTU / MAC / 60 秒速率趋势",
                net.iface_active, net.iface_idle
            ),
            |_| {},
        );
        let cols = [
            Col::new("接口", 1.8),
            Col::new("IPv4", 1.6),
            Col::new("角色", 0.7),
            Col::new("状态", 0.7),
            Col::new("接收速率", 1.1).right(),
            Col::new("发送速率", 1.1).right(),
            Col::new("接收总量", 1.0).right(),
            Col::new("发送总量", 1.0).right(),
            Col::new("接收包", 0.9).right(),
            Col::new("发送包", 0.9).right(),
            Col::new("丢包", 0.7).right(),
            Col::new("错误", 0.7).right(),
            Col::new("MTU", 0.7).right(),
            Col::new("接收 60s", 1.1),
            Col::new("发送 60s", 1.1),
        ];
        let rows: Vec<Vec<Cell>> = ifaces
            .iter()
            .map(|i| {
                let state = if !i.is_up {
                    "down"
                } else if i.active {
                    "活跃"
                } else {
                    "空闲"
                };
                vec![
                    txt(i.name.clone()),
                    num(i.ip.clone()),
                    txt(i.role.clone()),
                    tint(
                        txt(state),
                        if !i.is_up { t.bad } else if i.active { t.ok } else { t.muted },
                    ),
                    tint(num(format_rate(i.rx_rate)), t.rx),
                    tint(num(format_rate(i.tx_rate)), t.tx),
                    num(format_bytes(i.rx_total)),
                    num(format_bytes(i.tx_total)),
                    num(i.rx_packets.to_string()),
                    num(i.tx_packets.to_string()),
                    tint(num(i.drops.to_string()), if i.drops > 0 { t.warn } else { t.muted }),
                    tint(num(i.errors.to_string()), if i.errors > 0 { t.bad } else { t.muted }),
                    num(i.mtu.clone()),
                    tint(num(spark_text(&i.rx_hist)), t.rx),
                    tint(num(spark_text(&i.tx_hist)), t.tx),
                ]
            })
            .collect();
        table(ui, t, &cols, &rows, "暂无接口数据…");

        // 与 TUI detail 面板同源：MAC / 网关 / DNS / errors / drops
        let meta_cols = [
            Col::new("配置项", 1.2),
            Col::new("值", 5.0),
            Col::new("接口", 1.6),
            Col::new("MAC", 2.0),
        ];
        let cfg_rows = vec![
            vec![txt("主机名"), num(net.hostname.clone()), txt("接口"), txt("MAC 地址")],
            vec![txt("默认网关"), num(net.gateway.clone()), txt(""), txt("")],
            vec![txt("DNS 服务器"), txt(net.dns.clone()), txt(""), txt("")],
            vec![txt("网关 RTT"), num(net.gateway_rtt.clone()), txt(""), txt("")],
            vec![txt("连接状态"), tint(num(net.conn_state.clone()), t.ok), txt(""), txt("")],
        ];
        let mut meta_rows = cfg_rows;
        for (k, i) in ifaces.iter().enumerate() {
            let row = meta_rows.get_mut(k);
            match row {
                Some(r) => {
                    r[2] = txt(i.name.clone());
                    r[3] = num(i.mac.clone());
                }
                None => meta_rows.push(vec![
                    txt(""),
                    txt(""),
                    txt(i.name.clone()),
                    num(i.mac.clone()),
                ]),
            }
        }
        section(ui, t, "网络配置与接口元数据", "与命令行版接口详情页同一份数据", |ui| {
            table(ui, t, &meta_cols, &meta_rows, "暂无元数据…");
        });
    }

    fn render_packets(&mut self, ui: &mut egui::Ui, t: &Theme) {
        let packets = self.snap.packets.clone();
        let ratio = if self.snap.capture_received > 0 {
            self.snap.capture_drops as f64 / self.snap.capture_received as f64 * 100.0
        } else {
            0.0
        };
        section(
            ui,
            t,
            "数据包",
            &format!(
                "缓存 {} · 收 {} / 丢 {} · 丢包率 {:.3}%",
                self.snap.packet_count, self.snap.capture_received, self.snap.capture_drops, ratio
            ),
            |_| {},
        );
        let cols = [
            Col::new("时间", 1.3),
            Col::new("源", 2.2),
            Col::new("目的", 2.2),
            Col::new("协议", 0.8),
            Col::new("长度", 0.8).right(),
            Col::new("摘要", 3.2),
        ];
        let rows: Vec<Vec<Cell>> = packets
            .iter()
            .map(|p| {
                vec![
                    num(p.time.clone()),
                    num(p.src.clone()),
                    num(p.dst.clone()),
                    txt(p.protocol.clone()),
                    num(p.length.to_string()),
                    txt(info_after_endpoints(&p.info).to_string()),
                ]
            })
            .collect();
        table(ui, t, &cols, &rows, "暂无数据包。请确认 Npcap 已安装且抓包接口可用。");
    }

    fn render_stats(&mut self, ui: &mut egui::Ui, t: &Theme) {
        let ifaces = self.snap.interfaces.clone();
        let conns = self.snap.connections.clone();
        let mut established = 0usize;
        let mut tcp = 0usize;
        let mut udp = 0usize;
        for c in &conns {
            if c.state.to_uppercase().contains("ESTAB") {
                established += 1;
            }
            match c.protocol.to_uppercase().as_str() {
                "TCP" => tcp += 1,
                "UDP" => udp += 1,
                _ => {}
            }
        }
        let cards: Vec<(&str, String, egui::Color32)> = vec![
            ("总连接", conns.len().to_string(), t.accent),
            ("TCP", tcp.to_string(), t.tx),
            ("UDP", udp.to_string(), t.rx),
            ("已建立", established.to_string(), t.ok),
            ("其他状态", (conns.len() - established).to_string(), t.muted),
        ];
        ui.columns(5, |cols| {
            for (i, (label, value, color)) in cards.iter().enumerate() {
                let w = cols[i].available_width();
                metric(&mut cols[i], t, label, value, *color, w);
            }
        });
        ui.add_space(6.0);

        let total_rx: u64 = ifaces.iter().map(|i| i.rx_total).sum();
        let total_tx: u64 = ifaces.iter().map(|i| i.tx_total).sum();
        let total_rxpkt: u64 = ifaces.iter().map(|i| i.rx_packets).sum();
        let total_txpkt: u64 = ifaces.iter().map(|i| i.tx_packets).sum();
        let total_drops: u64 = ifaces.iter().map(|i| i.drops).sum();
        let total_errors: u64 = ifaces.iter().map(|i| i.errors).sum();
        let cols = [Col::new("指标", 2.0), Col::new("数值", 1.4).right()];
        let rows: Vec<Vec<Cell>> = [
            ("累计接收字节", format_bytes(total_rx)),
            ("累计发送字节", format_bytes(total_tx)),
            ("接收包数", total_rxpkt.to_string()),
            ("发送包数", total_txpkt.to_string()),
            ("接口丢包", total_drops.to_string()),
            ("接口错误", total_errors.to_string()),
            ("抓包接收包", self.snap.capture_received.to_string()),
            ("抓包丢弃包", self.snap.capture_drops.to_string()),
        ]
        .iter()
        .map(|(k, v)| vec![txt(*k), num(v.clone())])
        .collect();
        section(ui, t, "累计统计", "自进程启动以来的接口与抓包计数", |ui| {
            table(ui, t, &cols, &rows, "暂无统计…");
        });

        let cols2 = [Col::new("连接状态", 2.0), Col::new("数量", 1.0).right()];
        let rows2 = vec![
            vec![txt("ESTABLISHED / 已建立"), num(established.to_string())],
            vec![txt("其他状态"), num((conns.len() - established).to_string())],
            vec![txt("TCP"), num(tcp.to_string())],
            vec![txt("UDP"), num(udp.to_string())],
        ];
        section(ui, t, "连接分布", "协议与状态", |ui| {
            table(ui, t, &cols2, &rows2, "暂无连接…");
        });
    }

    fn render_topology(&mut self, ui: &mut egui::Ui, t: &Theme) {
        let net = self.snap.net.clone();
        let peers = self.snap.topo_peers.clone();
        let hops = self.snap.hops.clone();
        let have_trace = !hops.is_empty();
        section(
            ui,
            t,
            "网络拓扑",
            &format!(
                "本机 {}  ·  {} 个远程端点  ·  追踪 {}",
                net.self_ip, peers.len(), net.trace_status
            ),
            |_| {},
        );

        // ── 横向链路：本机 → 网关 → ISP → 互联网，四节点等宽、整宽居中 ──
        let mut want_trace = false;
        let mut want_clear = false;
        // 链路标注必须短到能放进连线里；无 RTT 时给明确含义而不是“—”。
        let isp_link_label = if net.trace_status == "追踪中" {
            "追踪中".to_string()
        } else if net.isp_rtt != "—" && !net.isp_rtt.is_empty() {
            net.isp_rtt.clone()
        } else if net.isp_direct {
            "直达".to_string()
        } else {
            "第二跳".to_string()
        };
        let peer_link_label = format!("{} 端点", peers.len());
        egui::Frame::new()
            .fill(t.surface)
            .stroke(egui::Stroke::new(1.0_f32, t.border))
            .corner_radius(7.0)
            .inner_margin(egui::Margin::symmetric(12, 10))
            .show(ui, |ui| {
                let avail = ui.available_width();
                // 留出足够宽度让“22 端点”这类链路标注完整显示，不截断成难懂的缩写。
                let gap = 58.0_f32;
                let node_w = ((avail - 3.0 * gap) / 4.0).max(120.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
                    // 本机
                    topo_node(
                        ui, t, "本机", &net.hostname,
                        &[
                            ("地址".into(), net.self_ip.clone(), t.text),
                            ("接口".into(), net.self_iface.clone(), t.muted),
                        ],
                        node_w,
                    );
                    topo_link(ui, t, &net.gateway_rtt, gap);
                    // 网关
                    topo_node(
                        ui, t, "默认网关", "router / hop 1",
                        &[
                            ("地址".into(), net.gateway.clone(), t.text),
                            ("状态".into(), "up".into(), t.ok),
                        ],
                        node_w,
                    );
                    topo_link(ui, t, &isp_link_label, gap);
                    // 目标首跳直达时没有第二跳，节点改成“远程目标”而不是“无响应”。
                    let isp_title = if net.isp_direct { "远程目标" } else { "ISP 网关" };
                    let isp_subtitle = if net.isp_direct {
                        "目标 1 跳直达"
                    } else {
                        "isp gateway / hop 2"
                    };
                    let isp_addr = if net.isp_direct {
                        net.isp_ip.clone()
                    } else if have_trace && net.isp_ip != "—" {
                        net.isp_ip.clone()
                    } else if net.trace_status == "追踪中" {
                        "追踪中…".into()
                    } else if net.trace_status == "已完成" {
                        "第二跳无响应".into()
                    } else {
                        "未追踪".into()
                    };
                    topo_node(
                        ui, t, isp_title, isp_subtitle,
                        &[
                            ("地址".into(), isp_addr, if net.isp_direct { t.ok } else if have_trace { t.text } else { t.muted }),
                            ("RTT".into(), net.isp_rtt.clone(), t.tx),
                            ("目标".into(), net.trace_target.clone(), t.muted),
                        ],
                        node_w,
                    );
                    topo_link(ui, t, &peer_link_label, gap);
                    // 互联网
                    topo_node(
                        ui, t, "互联网", "internet / remote",
                        &[
                            ("公网".into(), peers.iter().filter(|p| !p.is_local).count().to_string(), t.tx),
                            ("局域网".into(), peers.iter().filter(|p| p.is_local).count().to_string(), t.rx),
                            ("连接".into(), net.conn_state.clone(), t.ok),
                            ("说明".into(), net.conn_detail.clone(), t.muted),
                        ],
                        node_w,
                    );
                });

                ui.add_space(8.0);
                ui.separator();
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!("traceroute 目标 {}", net.trace_target))
                            .size(11.0)
                            .color(t.muted),
                    );
                    ui.label(
                        egui::RichText::new(format!("状态 {}", net.trace_status))
                            .size(11.0)
                            .color(if net.trace_status == "已完成" { t.ok } else { t.muted }),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if ui.button("清除").clicked() {
                            want_clear = true;
                        }
                        if ui.button(if net.trace_status == "追踪中" { "追踪中…" } else { "重新追踪" }).clicked() {
                            want_trace = true;
                        }
                    });
                });
            });

        if want_trace {
            let target = if net.trace_target.is_empty() || net.trace_target == "—" {
                netwatch::collectors::traceroute::STARTUP_TARGET.to_string()
            } else {
                net.trace_target.clone()
            };
            let _ = self._cmd_tx.send(GuiCommand::Trace(target));
        }
        if want_clear {
            let _ = self._cmd_tx.send(GuiCommand::ClearTrace);
        }

        ui.add_space(8.0);
        let hcols = [
            Col::new("跳", 0.5),
            Col::new("主机", 1.8),
            Col::new("IP", 1.8),
            Col::new("RTT", 0.9).right(),
            Col::new("丢包", 0.8).right(),
            Col::new("抖动", 0.9).right(),
        ];
        let hrows: Vec<Vec<Cell>> = hops
            .iter()
            .map(|h| {
                vec![
                    num(h.hop.clone()),
                    txt(clip(&h.host, 26)),
                    num(h.ip.clone()),
                    num(h.rtt.clone()),
                    tint(num(h.loss.clone()), if h.loss != "0%" { t.warn } else { t.muted }),
                    num(h.jitter.clone()),
                ]
            })
            .collect();
        let empty = if net.trace_status == "追踪中" {
            "traceroute 进行中，正在接收跃点…"
        } else if net.trace_status.starts_with("失败") {
            "追踪失败：系统 tracert 无法执行，请检查命令行环境"
        } else {
            "未运行 traceroute · 点击上方「重新追踪」"
        };
        section(
            ui,
            t,
            "跃点明细",
            &format!("目标 {}  ·  {} 跳  ·  {}", net.trace_target, hops.len(), net.trace_status),
            |ui| {
                if hops.iter().any(|h| h.rtt == "未应答") {
                    ui.label(
                        egui::RichText::new(
                            "「未应答」= 该跳路由器不回复 ICMP 超时报文，属正常现象，不代表链路中断。",
                        )
                        .size(11.0)
                        .color(t.muted),
                    );
                    ui.add_space(4.0);
                }
                table(ui, t, &hcols, &hrows, empty)
            },
        );

        section(
            ui,
            t,
            "远程端点",
            &format!(
                "按连接数排序 · 局域网 {} / 公网 {} · 显示前 80",
                peers.iter().filter(|p| p.is_local).count(),
                peers.iter().filter(|p| !p.is_local).count()
            ),
            |ui| {
                egui::Frame::new()
                    .fill(t.surface)
                    .stroke(egui::Stroke::new(1.0_f32, t.border))
                    .corner_radius(6.0)
                    .inner_margin(egui::Margin::symmetric(8, 4))
                    .show(ui, |ui| {
                        if peers.is_empty() {
                            ui.label(egui::RichText::new("暂无远程端点…").color(t.muted));
                            return;
                        }
                        for p in peers.iter().take(80) {
                            peer_row(ui, t, p);
                        }
                    });
            },
        );
    }

    fn render_timeline(&mut self, ui: &mut egui::Ui, t: &Theme) {
        let events = self.snap.events.clone();
        let packets = self.snap.packets.clone();
        let activity = self.snap.activity.clone();
        let filter_names = ["全部", "严重", "警告", "连接", "DNS", "RTT", "接口"];

        section(
            ui,
            t,
            "时间线",
            &format!(
                "采样 {} 次 · 事件 {} 条 · 连接 {} 条 · 缓存 {} 包",
                self.snap.tick_count,
                events.len(),
                self.snap.connections.len(),
                self.snap.packet_count
            ),
            |_| {},
        );
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (i, name) in filter_names.iter().enumerate() {
                let sel = self.event_filter == i;
                let text = egui::RichText::new(*name)
                    .size(11.0)
                    .color(if sel { t.accent } else { t.muted });
                let n = match i {
                    0 => events.len(),
                    1 => events.iter().filter(|e| e.kind == "crit").count(),
                    2 => events.iter().filter(|e| e.kind == "warn").count(),
                    3 => events.iter().filter(|e| e.category == "conn").count(),
                    4 => events.iter().filter(|e| e.category == "dns").count(),
                    5 => events.iter().filter(|e| e.category == "rtt").count(),
                    _ => events.iter().filter(|e| e.category == "iface").count(),
                };
                if ui
                    .selectable_label(sel, format!("{name} {n}"))
                    .on_hover_text(text.clone())
                    .clicked()
                {
                    self.event_filter = i;
                }
            }
            ui.label(
                egui::RichText::new("最新在前 · 相同事件自动折叠")
                    .size(10.5)
                    .color(t.muted),
            );
        });
        ui.add_space(6.0);
        activity_strip(ui, t, &activity);
        ui.add_space(6.0);

        let keep = |e: &EventRow| match self.event_filter {
            1 => e.kind == "crit",
            2 => e.kind == "warn",
            3 => e.category == "conn",
            4 => e.category == "dns",
            5 => e.category == "rtt",
            6 => e.category == "iface",
            _ => true,
        };
        let ecols = [
            Col::new("时间", 0.9),
            Col::new("级别", 0.7),
            Col::new("类别", 0.8),
            Col::new("事件", 4.0),
            Col::new("详情", 2.0),
            Col::new("重复", 0.6).right(),
        ];
        let erows: Vec<Vec<Cell>> = events
            .iter()
            .filter(|e| keep(e))
            .take(200)
            .map(|e| {
                let kc = match e.kind.as_str() {
                    "crit" => t.bad,
                    "warn" => t.warn,
                    "ok" => t.ok,
                    _ => t.muted,
                };
                vec![
                    num(e.age.clone()),
                    tint(txt(e.kind.clone()), kc),
                    txt(e.category.clone()),
                    txt(clip(&e.summary, 78)),
                    txt(clip(&e.detail, 40)),
                    tint(
                        num(if e.count > 1 { format!("×{}", e.count) } else { String::new() }),
                        t.accent,
                    ),
                ]
            })
            .collect();
        section(ui, t, "事件", "告警 / 连接生命周期 / RTT / 接口变化 / DNS 错误", |ui| {
            table(ui, t, &ecols, &erows, "暂无事件…");
        });

        let cols = [
            Col::new("时间", 1.3),
            Col::new("端点", 3.2),
            Col::new("协议 / 长度", 1.2),
        ];
        let rows: Vec<Vec<Cell>> = packets
            .iter()
            .rev()
            .take(30)
            .map(|p| {
                vec![
                    num(p.time.clone()),
                    num(format!("{} → {}", p.src, p.dst)),
                    txt(format!("{} / {}B", p.protocol, p.length)),
                ]
            })
            .collect();
        section(ui, t, "最近数据包", "最新 30 条", |ui| {
            table(ui, t, &cols, &rows, "暂无数据包…");
        });
    }

    fn render_processes(&mut self, ui: &mut egui::Ui, t: &Theme) {
        let procs = self.snap.processes.clone();
        section(
            ui,
            t,
            "进程带宽",
            "同名进程合并 · 右键进程名可结束该进程全部 PID",
            |_| {},
        );

        let mut ranked = procs;
        ranked.sort_by(|a, b| {
            b.rx_rate
                .partial_cmp(&a.rx_rate)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let mut groups: Vec<(String, Vec<ProcRow>)> = Vec::new();
        let mut index: std::collections::HashMap<String, usize> =
            std::collections::HashMap::new();
        for p in ranked {
            let name = if p.name.trim().is_empty() {
                "未知进程".to_string()
            } else {
                p.name.clone()
            };
            if let Some(&i) = index.get(&name) {
                groups[i].1.push(p);
            } else {
                index.insert(name.clone(), groups.len());
                groups.push((name, vec![p]));
            }
        }

        let cols = [
            Col::new("进程", 2.6),
            Col::new("PID", 0.8).right(),
            Col::new("接收", 1.3).right(),
            Col::new("发送", 1.3).right(),
            Col::new("连接数", 0.9).right(),
            Col::new("RTT(ms)", 1.0).right(),
        ];
        egui::Frame::new()
            .fill(t.surface)
            .stroke(egui::Stroke::new(1.0_f32, t.border))
            .corner_radius(6.0)
            .inner_margin(egui::Margin::symmetric(6, 4))
            .show(ui, |ui| {
                if groups.is_empty() {
                    ui.label(egui::RichText::new("暂无进程带宽数据…").color(t.muted));
                    return;
                }
                for (name, rows) in &groups {
                    let open = self.expanded_proc.contains(name);
                    let pids: Vec<u32> = rows
                        .iter()
                        .filter_map(|p| p.pid.parse::<u32>().ok())
                        .collect::<std::collections::BTreeSet<_>>()
                        .into_iter()
                        .collect();
                    let count = if pids.is_empty() { rows.len() } else { pids.len() };
                    let label = format!("{} ({}个)", name, count);
                    let total_rx: f64 = rows.iter().map(|p| p.rx_rate).sum();
                    let total_tx: f64 = rows.iter().map(|p| p.tx_rate).sum();
                    let pid_text = if pids.is_empty() {
                        "无 PID".to_string()
                    } else {
                        format!("{} PID", pids.len())
                    };
                    let right = vec![
                        (pid_text, t.text),
                        (format!("收 {}", format_rate(total_rx)), t.rx),
                        (format!("发 {}", format_rate(total_tx)), t.tx),
                    ];
                    let resp = tree_row(ui, t, open, &label, t.text, &right, 4.0);
                    // 关键系统进程只查看不结束，避免误操作把系统搞崩。
                    if !is_critical_process(name) && !pids.is_empty() {
                        let kill_pids = pids.clone();
                        resp.context_menu(|ui| {
                            if ui
                                .button(format!("结束进程（全部 {} 个 PID）", kill_pids.len()))
                                .clicked()
                            {
                                self.confirm_kill = Some((name.clone(), kill_pids.clone()));
                                ui.close_menu();
                            }
                        });
                    }
                    if resp.clicked() {
                        if open {
                            self.expanded_proc.remove(name);
                        } else {
                            self.expanded_proc.insert(name.clone());
                        }
                    }
                    if open {
                        let drows: Vec<Vec<Cell>> = rows
                            .iter()
                            .map(|p| {
                                vec![
                                    txt(p.name.clone()),
                                    num(p.pid.clone()),
                                    tint(num(format_rate(p.rx_rate)), t.rx),
                                    tint(num(format_rate(p.tx_rate)), t.tx),
                                    num(p.connections.to_string()),
                                    num(p.rtt_ms.map(|r| format!("{r:.1}")).unwrap_or_default()),
                                ]
                            })
                            .collect();
                        indented_table(ui, t, &cols, &drows, "");
                    }
                }
            });
    }

    fn render_diagnose(&mut self, ui: &mut egui::Ui, t: &Theme) {
        section(ui, t, "诊断", "基于实时采集数据的快速健康检查", |_| {});
        let capturing = self.snap.tick_count > 0 && !self.snap.capture_iface.is_empty();
        let total_pkts: u64 = self.snap.interfaces.iter().map(|i| i.rx_packets + i.tx_packets).sum();
        let total_drops: u64 = self.snap.interfaces.iter().map(|i| i.drops).sum();
        let drop_ratio = if total_pkts > 0 { total_drops as f64 / total_pkts as f64 * 100.0 } else { 0.0 };
        let cap_ratio = if self.snap.capture_received > 0 {
            self.snap.capture_drops as f64 / self.snap.capture_received as f64 * 100.0
        } else {
            0.0
        };
        let retrans: usize = self.snap.connections.iter().filter(|c| c.retransmits > 10).count();
        let slow: usize = self
            .snap
            .connections
            .iter()
            .filter(|c| c.rtt_ms.map(|r| r > 200.0).unwrap_or(false))
            .count();

        let checks: Vec<(&str, bool, String)> = vec![
            (
                "抓包接口",
                !capturing,
                if capturing {
                    format!("{} · 抓包已启动", self.snap.capture_iface)
                } else {
                    "抓包未启动，请检查 Npcap".into()
                },
            ),
            ("接口丢包率", drop_ratio > 0.1,
                format!("{:.4}% · 丢 {}/{} 包", drop_ratio, total_drops, total_pkts)),
            ("抓包丢包率", cap_ratio > 0.1,
                format!("{:.4}% · 丢 {}/收 {}（门槛 0.1%）", cap_ratio, self.snap.capture_drops, self.snap.capture_received)),
            ("高重传连接", retrans > 0, format!("{retrans} 条连接重传 > 10 次")),
            ("高延迟连接", slow > 0, format!("{slow} 条连接 RTT > 200ms")),
        ];
        let cols = [
            Col::new("状态", 0.8),
            Col::new("检查项", 1.6),
            Col::new("详情", 4.0),
        ];
        let rows: Vec<Vec<Cell>> = checks
            .iter()
            .map(|(name, bad, detail)| {
                vec![
                    tint(txt(if *bad { "异常" } else { "正常" }), if *bad { t.bad } else { t.ok }),
                    txt(*name),
                    txt(detail.clone()),
                ]
            })
            .collect();
        table(ui, t, &cols, &rows, "暂无检查结果…");
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new("完整诊断规则、基线学习与事件报告请使用命令行 netwatch diagnose")
                .size(11.0)
                .color(t.muted),
        );
    }

    fn render_egress(&mut self, ui: &mut egui::Ui, t: &Theme) {
        let profiles = self.snap.egress_profiles.clone();
        let violations = self.snap.egress_violations.clone();
        let total_dests: usize = profiles.iter().map(|p| p.dest_count).sum();
        let mode = if self.snap.egress_has_policy { "策略已加载" } else { "观察模式（无策略文件）" };

        section(
            ui, t, "出站监控",
            &format!("{} 个进程 · {} 个目的地 · {} · 按出站字节排序",
                profiles.len(), total_dests, mode),
            |ui| {
                ui.label(
                    egui::RichText::new("基线学习每个进程的 {SNI, ASN, 端口} 组合；加载策略后才产生合规判定与违规记录。")
                        .size(11.0)
                        .color(t.muted),
                );
            },
        );

        // 菜单式树：进程一行（▶/▼），展开后缩进列出目的地，与 TUI 出站页同形
        let dcols = [
            Col::new("目标 : 端口", 2.4),
            Col::new("解析 IP", 1.8),
            Col::new("出站", 1.1).right(),
            Col::new("入站", 1.1).right(),
            Col::new("观测", 0.8).right(),
            Col::new("活动", 1.0),
            Col::new("判定", 1.3),
        ];
        egui::Frame::new()
            .fill(t.surface)
            .stroke(egui::Stroke::new(1.0_f32, t.border))
            .corner_radius(6.0)
            .inner_margin(egui::Margin::symmetric(6, 4))
            .show(ui, |ui| {
                if profiles.is_empty() {
                    ui.label(
                        egui::RichText::new("正在学习出站基线，暂无进程数据…").color(t.muted),
                    );
                    return;
                }
                for p in &profiles {
                    let open = self.expanded_egress.contains(&p.process);
                    let danger =
                        p.worst.contains("阻断") || p.worst.contains("偏离");
                    let right = vec![
                        (format!("{} 目的地", p.dest_count), t.muted),
                        (format!("↑ {}", egress_vol(p.bytes_out)), t.tx),
                        (format!("↓ {}", egress_vol(p.bytes_in)), t.rx),
                        (
                            if p.active { "活跃".into() } else { "历史".into() },
                            if p.active { t.ok } else { t.muted },
                        ),
                        (p.worst.clone(), if danger { t.bad } else { t.muted }),
                    ];
                    let color = if p.active { t.text } else { t.muted };
                    let resp = tree_row(ui, t, open, &p.process, color, &right, 4.0);
                    if resp.clicked() {
                        if open {
                            self.expanded_egress.remove(&p.process);
                        } else {
                            self.expanded_egress.insert(p.process.clone());
                        }
                    }
                    if open {
                        let drows: Vec<Vec<Cell>> = p
                            .dests
                            .iter()
                            .map(|d| {
                                let bad = d.verdict.contains("阻断") || d.verdict.contains("偏离");
                                vec![
                                    txt(format!("{}:{}", d.label, d.port)),
                                    num(if d.ip == d.label { "—".into() } else { d.ip.clone() }),
                                    tint(num(egress_vol(d.bytes_out)), t.tx),
                                    num(egress_vol(d.bytes_in)),
                                    num(d.count.to_string()),
                                    tint(num(spark_text(&d.activity)), t.accent),
                                    tint(txt(d.verdict.clone()), if bad { t.bad } else { t.muted }),
                                ]
                            })
                            .collect();
                        indented_table(ui, t, &dcols, &drows, "暂无目的地…");
                    }
                }
            });

        if !violations.is_empty() {
            let cols = [Col::new("进程 / 目标", 3.0), Col::new("违规次数", 1.0).right()];
            let rows: Vec<Vec<Cell>> = violations
                .iter()
                .map(|(proc, count)| vec![txt(proc.clone()), tint(num(count.to_string()), t.bad)])
                .collect();
            section(ui, t, "违规记录", "仅在加载出站策略后产生", |ui| {
                table(ui, t, &cols, &rows, "暂无违规…");
            });
        }
    }
}

// ─────────────────────────── 启动错误可见化 ───────────────────────────
// windows_subsystem = "windows" 没有控制台；过去任何启动失败都只表现为「双击闪退」。
// 这里把 panic 与 eframe 初始化失败都弹窗，并写一份日志，便于在没有控制台时排查。
#[cfg(target_os = "windows")]
mod startup_diag {
    #![allow(unsafe_code)] // 调用 Win32 MessageBoxW 需要 FFI
    use std::ffi::{c_void, OsStr};
    use std::os::windows::ffi::OsStrExt;

    const MB_OK: u32 = 0x0000_0000;
    const MB_ICONERROR: u32 = 0x0000_0010;
    const MB_SETFOREGROUND: u32 = 0x0001_0000;

    unsafe extern "system" {
        fn MessageBoxW(
            hwnd: *mut c_void,
            text: *const u16,
            caption: *const u16,
            flags: u32,
        ) -> i32;
    }

    fn wide(s: &str) -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    pub fn show(title: &str, body: &str) {
        let t = wide(title);
        let b = wide(body);
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                b.as_ptr(),
                t.as_ptr(),
                MB_OK | MB_ICONERROR | MB_SETFOREGROUND,
            );
        }
    }

    /// 必须在 eframe 初始化之前安装，否则 OpenGL 创建失败时只会静默退出。
    pub fn install() {
        let log_path = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("netwatch-error.log")));
        std::panic::set_hook(Box::new(move |info| {
            let detail = info.to_string();
            if let Some(ref path) = log_path {
                let _ = std::fs::write(path, format!("Netwatch panic:\n{detail}\n"));
            }
            show(
                "Netwatch 启动失败",
                &format!(
                    "程序遇到错误，无法继续运行。\n\n{detail}\n\n详情已写入 netwatch-error.log。"
                ),
            );
        }));
    }
}

fn main() {
    #[cfg(target_os = "windows")]
    startup_diag::install();

    // 可选启动参数（不影响正常双击）：--tab=N 指定初始标签，--light 以浅色主题启动，
    // 便于对照检查两套主题下的配色与折叠行观感。
    let args: Vec<String> = std::env::args().collect();
    let start_tab = args
        .iter()
        .find_map(|a| a.strip_prefix("--tab=").and_then(|v| v.parse::<usize>().ok()))
        .filter(|i| *i < TABS.len());
    let start_light = args.iter().any(|a| a == "--light");

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Netwatch 网络监控")
            .with_inner_size([1060.0, 700.0])
            .with_min_inner_size([900.0, 560.0]),
        ..Default::default()
    };
    let result = eframe::run_native(
        "Netwatch 网络监控",
        options,
        Box::new(move |cc| {
            let mut gui = NetwatchGui::new(cc);
            if let Some(i) = start_tab {
                gui.tab = i;
            }
            if start_light {
                gui.dark_mode = false;
                apply_theme(&cc.egui_ctx, false);
            }
            Ok(Box::new(gui))
        }),
    );

    if let Err(e) = result {
        let detail = format!("{e}");
        #[cfg(target_os = "windows")]
        {
            if let Ok(mut path) = std::env::current_exe() {
                path.set_file_name("netwatch-error.log");
                let _ = std::fs::write(
                    &path,
                    format!("Netwatch 图形界面初始化失败:\n{detail}\n"),
                );
            }
            startup_diag::show(
                "Netwatch 启动失败",
                &format!(
                    "图形界面初始化失败，通常是显卡驱动或 OpenGL 不可用。\n\n{detail}\n\n\
                     请尝试：更新显卡驱动、开启硬件加速，或不要在远程桌面/虚拟机中运行。\
                     详情已写入 netwatch-error.log。"
                ),
            );
        }
        #[cfg(not(target_os = "windows"))]
        eprintln!("Netwatch 图形界面初始化失败: {detail}");
    }
}
