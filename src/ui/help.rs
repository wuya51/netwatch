use crate::app::{App, Tab};
use crate::theme::Theme;
use crate::ui::widgets;
use ratatui::{
    prelude::*,
    widgets::{Clear, Paragraph},
};

pub fn render(f: &mut Frame, app: &App, area: Rect) {
    let popup_width = (area.width * 80 / 100).max(60).min(area.width);
    let popup_height = (area.height * 80 / 100).max(20).min(area.height);

    let x = area.x + (area.width.saturating_sub(popup_width)) / 2;
    let y = area.y + (area.height.saturating_sub(popup_height)) / 2;
    let popup = Rect::new(x, y, popup_width, popup_height);

    f.render_widget(Clear, popup);
    crate::ui::widgets::paint_overlay_bg(f, &app.theme, popup);

    let block = widgets::panel_block(&app.theme)
        .title(" help ")
        .border_style(Style::default().fg(app.theme.brand));
    let inner = block.inner(popup);
    f.render_widget(block, popup);

    // Lite gets its own compact key list — dumping the full TUI's ~40
    // bindings into a view built around six keys would undercut the point.
    let lines = match app.ui.view_mode {
        crate::app::ViewMode::Lite => build_lite_help_lines(&app.theme),
        crate::app::ViewMode::Dense => build_dense_help_lines(&app.theme),
        crate::app::ViewMode::Full => build_help_lines(&app.theme),
    };

    // Reserve 1 line for the footer hint
    let visible_height = inner.height.saturating_sub(1) as usize;
    let max_scroll = lines.len().saturating_sub(visible_height);
    let offset = app.ui.scroll.help_scroll.min(max_scroll);

    let visible: Vec<Line> = lines
        .into_iter()
        .skip(offset)
        .take(visible_height)
        .collect();

    let content = Paragraph::new(visible);
    f.render_widget(
        content,
        Rect::new(
            inner.x,
            inner.y,
            inner.width,
            inner.height.saturating_sub(1),
        ),
    );

    // Footer hint, in the one key-hint rendering the rest of the tool uses.
    let footer = Paragraph::new(Line::from(crate::ui::widgets::hint_spans(
        &app.theme,
        &[
            crate::ui::widgets::hint("↑↓", "scroll"),
            crate::ui::widgets::hint("? esc", "close"),
        ],
    )))
    .alignment(Alignment::Center);
    let footer_area = Rect::new(
        inner.x,
        inner.y + inner.height.saturating_sub(1),
        inner.width,
        1,
    );
    f.render_widget(footer, footer_area);
}

fn section_header(theme: &Theme, title: &str) -> Line<'static> {
    Line::from(Span::styled(
        // Lowercase, like every other heading in the tool. The section
        // tables keep their capitals so the generated docs are unchanged.
        title.to_lowercase(),
        Style::default().fg(theme.brand).bold(),
    ))
}

fn key_line(theme: &Theme, key: &str, desc: &str) -> Line<'static> {
    Line::from(vec![
        Span::raw("  "),
        Span::styled(
            format!("{:<16}", key),
            Style::default().fg(theme.key_hint).bold(),
        ),
        Span::styled(desc.to_string(), Style::default().fg(theme.text_primary)),
    ])
}

/// Lite's complete key surface — including the keys the footer deliberately
/// doesn't advertise (navigation and `Esc`, which are `less`/`vim`/`top`
/// conventions). This overlay is the one place the full set is written down.
/// Dense advertises its bindings in the box borders, so this overlay exists to
/// explain what the screen *means* — the keys are only half of it.
fn build_dense_help_lines(theme: &Theme) -> Vec<Line<'static>> {
    let mut lines = Vec::new();

    lines.push(section_header(theme, "NETWATCH 密集视图"));
    lines.push(key_line(theme, "q / Ctrl+C", "退出"));
    lines.push(key_line(theme, "V", "切换视图：完整 → 精简 → 密集"));
    lines.push(key_line(
        theme,
        "1-4",
        "将该面板放大到全屏；再按一次恢复",
    ));
    lines.push(key_line(
        theme,
        "Esc",
        "恢复网格，再返回完整视图",
    ));
    lines.push(key_line(theme, "p", "暂停/继续"));
    lines.push(key_line(theme, ",", "设置"));
    lines.push(key_line(theme, "?", "显示/隐藏此浮层"));
    lines.push(Line::from(""));

    lines.push(section_header(theme, "导航"));
    lines.push(key_line(theme, "↑ / k", "选择上一条连接"));
    lines.push(key_line(theme, "↓ / j", "选择下一条连接"));
    lines.push(key_line(theme, "Home / End", "第一条/最后一条连接"));
    lines.push(key_line(
        theme,
        "space / Enter",
        "折叠/展开光标下的进程",
    ));
    lines.push(key_line(theme, "z", "折叠/展开所有进程"));
    lines.push(Line::from(""));

    lines.push(section_header(theme, "界面说明"));
    lines.push(key_line(
        theme,
        "graph",
        "下载向上增长，上传向下增长",
    ));
    lines.push(key_line(
        theme,
        "colour",
        "图中高度表示数值大小，不代表数据系列",
    ));
    lines.push(key_line(
        theme,
        "meters",
        "红区是固定阈值，可提前预警",
    ));
    lines.push(key_line(
        theme,
        crate::ui::widgets::NO_VALUE,
        "未测量：不等于零",
    ));
    lines.push(Line::from(""));

    lines.push(section_header(theme, "说明"));
    lines.push(key_line(theme, "RTT", "仅来自捕获到的 TCP 握手"));
    lines.push(key_line(theme, "cwnd", "内核 TCP 状态；Linux + macOS"));
    lines.push(key_line(theme, "size", "需要 130×44，随后自适应放大"));

    lines
}

fn build_lite_help_lines(theme: &Theme) -> Vec<Line<'static>> {
    let mut lines = Vec::new();

    lines.push(section_header(theme, "NETWATCH 精简视图"));
    lines.push(key_line(theme, "q / Ctrl+C", "退出"));
    lines.push(key_line(theme, "p", "暂停/继续"));
    lines.push(key_line(theme, "/", "按进程或主机过滤"));
    lines.push(key_line(theme, "↵", "展开/折叠选中的通信方"));
    lines.push(key_line(theme, "L", "切换到完整视图"));
    lines.push(key_line(theme, "V", "切换视图：完整 → 精简 → 密集"));
    lines.push(key_line(theme, "?", "显示/隐藏此浮层"));
    lines.push(Line::from(""));

    lines.push(section_header(theme, "导航"));
    lines.push(key_line(theme, "↑ / k", "向上移动选择"));
    lines.push(key_line(theme, "↓ / j", "向下移动选择"));
    lines.push(key_line(
        theme,
        "Esc",
        "先关闭详情，再清除过滤器",
    ));
    lines.push(Line::from(""));

    lines.push(section_header(theme, "说明"));
    // The overlay is ~64 columns wide; keep these inside it.
    lines.push(key_line(theme, "RTT", "仅来自捕获到的 TCP 握手"));
    lines.push(key_line(theme, "HOST", "捕获到则用 SNI，否则用远程 IP"));

    lines
}

/// Where a section's keys work. The test below reads `handle_main_key` and
/// requires every key it handles to appear in a section of the matching
/// scope, so a binding added without a help line fails the build.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Scope {
    Global,
    Tab(Tab),
    StreamView,
    DiagnoseCoverage,
    /// Syntax and legends: not keys, and not checked.
    Reference,
}

struct Section {
    title: &'static str,
    // Read only by the tests, which check it against the key handler.
    #[cfg_attr(not(test), allow(dead_code))]
    scope: Scope,
    keys: &'static [(&'static str, &'static str)],
}

/// The full view's help, in display order.
const FULL_HELP: &[Section] = &[
    Section {
        title: "全局按键",
        scope: Scope::Global,
        keys: &[
            ("q / Ctrl+C", "退出"),
            (":", "Command palette: find and run any action by name"),
            ("Esc", "Back to the tab ↵ drilled in from"),
            (
                "1-9, 0",
                "切换标签（仪表盘/连接/接口/数据包/统计/拓扑/时间线/进程/诊断/出站）",
            ),
            ("↑↓ / j/k", "移动光标或滚动"),
            ("PgUp/PgDn", "按页滚动列表"),
            ("p", "暂停/继续数据采集"),
            ("r", "立即刷新所有数据"),
            (
                "s / S",
                "Sort picker on tabs with a table · S reverses the order",
            ),
            (
                "V / v",
                "Cycle view: full → lite → dense (dense needs 130×44)",
            ),
            ("L (shift)", "切换到精简视图"),
            ("R (shift)", "启用/停用飞行记录仪"),
            ("F (shift)", "冻结当前事件窗口"),
            ("E (shift)", "预览并导出冻结的事件包"),
            ("?", "显示/隐藏帮助浮层"),
            ("g", "切换 GeoIP 位置显示"),
            (
                "P (shift)",
                "Promote observed egress baseline → egress-policy.toml (warn on drift)",
            ),
            (",", "Open settings menu (←→ / h/l to cycle theme)"),
            (
                "M (shift)",
                "内存浮层：各有限集合的大小",
            ),
        ],
    },
    Section {
        title: "排序选择器（任意表格标签）",
        scope: Scope::Reference,
        keys: &[
            ("↑↓ / j/k", "移动选择"),
            ("Enter", "应用选中的排序列"),
            ("S (shift)", "切换升序/降序"),
            ("/", "Filter columns by name"),
            ("Esc / s / q", "关闭选择器"),
        ],
    },
    Section {
        title: "仪表盘（标签 1）",
        scope: Scope::Tab(Tab::Dashboard),
        keys: &[
            (
                "↑↓ / j/k",
                "Move the cursor in the connections panel (↑ off the top hides it)",
            ),
            ("space / Enter", "折叠/展开光标下的进程"),
            ("z", "折叠/展开所有进程"),
            ("t", "Throughput graph: linear or log scale"),
        ],
    },
    Section {
        title: "连接（标签 2）",
        scope: Scope::Tab(Tab::Connections),
        keys: &[
            ("↑↓ / j/k", "滚动连接列表"),
            ("/", "过滤连接（进程、状态、远程地址）"),
            ("f", "切换状态：全部/已建立/监听/时间等待"),
            ("G (shift)", "Group by process / remote / none"),
            (
                "space",
                "折叠/展开光标下的分组（分组模式）",
            ),
            ("z", "折叠/展开所有分组"),
            (
                "Enter",
                "跳转到数据包标签并过滤选中连接；在分组行上则折叠它",
            ),
            ("e", "导出连接为 JSON + CSV"),
            (
                "W (shift)",
                "查询选中连接远程 IP 的 Whois",
            ),
            ("T (shift)", "对选中连接的远程 IP 进行路由追踪"),
            ("Esc", "先关闭路由追踪浮层，否则清除过滤器"),
        ],
    },
    Section {
        title: "接口（标签 3）",
        scope: Scope::Tab(Tab::Interfaces),
        keys: &[
            ("↑↓ / j/k", "Select interface"),
            ("f", "切换列表：活跃/全部/Wi-Fi/VPN/空闲"),
        ],
    },
    Section {
        title: "数据包（标签 4）",
        scope: Scope::Tab(Tab::Packets),
        keys: &[
            ("↑↓ / j/k", "滚动数据包列表"),
            ("Enter", "Select packet at cursor"),
            ("c", "开始/停止抓包"),
            ("i", "切换抓包接口（抓包进行中会重启）"),
            ("/", "打开显示过滤器栏"),
            ("Esc", "清除显示过滤器"),
            ("s", "为选中数据包打开流视图"),
            ("d", "展开/收起数据包详情面板"),
            ("y", "复制选中数据包的详情"),
            ("w", "预览并导出显示的数据包（PCAPNG 或 PCAP）"),
            ("f", "切换自动跟随"),
            ("x", "只显示专家发现（警告和错误）"),
            ("n", "跳到下一个专家发现"),
            ("N (shift)", "跳到上一个专家发现"),
            ("m", "为选中数据包切换书签"),
            ("] / [", "跳到下一个/上一个书签"),
            ("X (shift)", "清除所有捕获的数据包和书签"),
            ("W (shift)", "查询选中数据包 IP 的 Whois"),
        ],
    },
    Section {
        title: "导出预览（数据包页按 w，任意处按 E）",
        scope: Scope::Reference,
        keys: &[
            ("Enter", "在后台写入导出文件"),
            ("f", "PCAPNG 或传统 PCAP（仅数据包导出）"),
            ("a", "数据包注释开关（PCAPNG）"),
            ("↑↓ / j/k", "滚动预览"),
            ("Esc / q", "Close, or cancel a write in progress"),
        ],
    },
    Section {
        title: "流视图（位于数据包标签）",
        scope: Scope::StreamView,
        keys: &[
            ("Esc", "关闭流视图"),
            ("↑↓ / j/k", "滚动流内容"),
            ("→←", "Filter direction (A→B / B→A)"),
            ("a", "显示双向"),
            ("h", "切换十六进制/文本模式"),
        ],
    },
    Section {
        title: "统计（标签 5）",
        scope: Scope::Tab(Tab::Stats),
        keys: &[
            ("↑↓ / j/k", "滚动协议列表"),
            ("t", "切换范围：1分/5分/15分/1时/24时/本次会话"),
        ],
    },
    Section {
        title: "拓扑（标签 6）",
        scope: Scope::Tab(Tab::Topology),
        keys: &[
            ("↑↓ / j/k", "滚动拓扑视图"),
            ("Enter", "跳转到连接标签"),
            ("T (shift)", "对选中的远程主机进行路由追踪"),
            ("Esc", "关闭路由追踪浮层"),
        ],
    },
    Section {
        title: "时间线（标签 7）",
        scope: Scope::Tab(Tab::Timeline),
        keys: &[
            ("↑↓ / j/k", "滚动连接列表"),
            ("t", "切换时间窗口（1分/5分/15分/30分/1时）"),
            (
                "f",
                "切换事件：全部/严重/警告/连接/DNS/RTT/接口",
            ),
            ("Enter", "跳转到连接标签"),
        ],
    },
    Section {
        title: "进程（标签 8）",
        scope: Scope::Tab(Tab::Processes),
        keys: &[
            ("↑↓ / j/k", "滚动进程列表"),
            ("e", "导出连接为 JSON + CSV"),
        ],
    },
    Section {
        title: "诊断（标签 9）",
        scope: Scope::Tab(Tab::Diagnose),
        keys: &[
            ("↑↓ / j/k", "Select issue"),
            (
                "↵",
                "--demo: simulate the first remediation (asks first); live, run the command shown",
            ),
            ("a", "Acknowledge — stays open, leaves the verdict line"),
            ("m", "静音一小时"),
            ("t", "运行最能区分剩余原因的测试"),
            ("d", "将该问题的下一步手动操作标记为完成"),
            ("c", "切换覆盖度视图"),
            ("o", "切换报告预览"),
            ("e", "导出 report.md + report.json"),
            ("y", "复制单行摘要"),
            ("i", "重新生成 AI 叙述（启用时）"),
        ],
    },
    Section {
        title: "诊断覆盖度（标签 9 中按 c）",
        scope: Scope::DiagnoseCoverage,
        keys: &[
            ("↑↓ / j/k", "Select a check"),
            ("t", "运行所选检查的测试"),
            ("] / [", "Select the next/previous configured target"),
            (
                "d",
                "启用/禁用所选目标（在 target.* 检查上）",
            ),
            ("r", "从 config.toml 重新加载目标和探针"),
            ("x", "Cancel running active and target probes"),
        ],
    },
    Section {
        title: "出站（标签 0）",
        scope: Scope::Tab(Tab::Egress),
        keys: &[
            ("↑↓ / j/k", "Move cursor (click also selects)"),
            ("space", "Fold / unfold a process (or click its ▼)"),
            (
                "s / S",
                "Sort picker (volume / active / process / last seen / risk) · S reverses",
            ),
            ("/", "按进程或目标过滤"),
            ("d", "切换目标详情面板"),
            ("H (shift)", "包含此前会话中出现过的进程"),
            (
                "Enter",
                "将选中进程添加到策略（基于其观察到的基线）",
            ),
            ("P (shift)", "添加所有观察到的进程"),
            (
                "x / Del",
                "从策略中移除选中进程（按 y 确认）",
            ),
            ("z", "折叠/展开所有进程"),
            ("e", "导出基线为 NDJSON"),
            ("", ""),
            ("✓ sni / ✓ ip", "Matched a declared name or address"),
            (
                "~ asn",
                "Admitted by autonomous system — broad, not one endpoint",
            ),
            ("? ech", "Name encrypted (ECH) — cannot judge"),
            ("✗ drift", "Outside the allowlist"),
            ("— no rule", "Process undeclared — nothing was checked"),
            (
                "✗ undeclared",
                "No rule, under strict = true — the absence is the finding",
            ),
            ("", ""),
            (
                "strict = true",
                "在 egress-policy.toml 中设置以对任何未声明进程告警",
            ),
        ],
    },
    Section {
        title: "显示过滤器语法",
        scope: Scope::Reference,
        keys: &[
            ("tcp, udp, dns, icmp, arp", "按协议过滤"),
            ("192.168.1.1", "匹配源或目标 IP"),
            ("ip.addr == X", "The same; IPv6 in any spelling"),
            ("ip.src == X / ip.dst == X", "匹配指定方向"),
            ("ip.src == 10.0.0.0/8", "匹配网段（CIDR）、IPv4 或 IPv6"),
            ("ip.src != X, port != N", "不等于"),
            ("port 443", "匹配源或目标端口"),
            ("stream 7", "匹配流编号"),
            ("contains \"text\"", "Search in info/payload"),
            ("and, or, not / !", "组合过滤器"),
            ("bare word", "包含匹配的简写"),
        ],
    },
    Section {
        title: "TCP 握手耗时",
        scope: Scope::Reference,
        keys: &[
            ("⏱ in stream header", "Total 3-way handshake time (SYN→ACK)"),
            ("SYN→SA", "Client→Server network RTT (SYN to SYN-ACK)"),
            ("SA→ACK", "Server→Client network RTT (SYN-ACK to ACK)"),
            ("显示于：", "Stream view header, status bar, packet detail"),
        ],
    },
    Section {
        title: "专家信息指示",
        scope: Scope::Reference,
        keys: &[
            ("● (red)", "Error: TCP RST, DNS NXDOMAIN/SERVFAIL"),
            (
                "▲ (yellow)",
                "Warning: Zero window, ICMP unreachable, HTTP 4xx/5xx",
            ),
            ("· (cyan)", "Note: TCP FIN, DNS response, TLS Server Hello"),
            ("(space)", "Chat: SYN, DNS query, ARP, normal traffic"),
        ],
    },
];

fn build_help_lines(theme: &Theme) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    for (n, section) in FULL_HELP.iter().enumerate() {
        if n > 0 {
            lines.push(Line::raw(""));
        }
        lines.push(section_header(theme, section.title));
        for (key, desc) in section.keys {
            if key.is_empty() {
                lines.push(Line::raw(""));
            } else {
                lines.push(key_line(theme, key, desc));
            }
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// The keys a help label names: "q / Ctrl+C" is q and Ctrl+C, "R/F/E"
    /// is three keys, "1-9, 0" is ten.
    fn label_keys(label: &str) -> BTreeSet<String> {
        if label == "/" || label == "," {
            return BTreeSet::from([label.to_string()]);
        }
        let mut keys = BTreeSet::new();
        let label = label.replace("(shift)", "").replace('↵', "Enter");
        for word in label.split([' ', ',']).filter(|w| !w.is_empty()) {
            let parts: Vec<&str> = if word.len() > 1 && word.contains('/') {
                word.split('/').collect()
            } else {
                vec![word]
            };
            for part in parts.into_iter().filter(|p| !p.is_empty() && *p != "/") {
                if let Some((a, b)) = part.split_once('-').filter(|_| part.len() == 3) {
                    let (a, b) = (a.as_bytes()[0], b.as_bytes()[0]);
                    keys.extend((a..=b).map(|c| (c as char).to_string()));
                } else if ["↑↓", "→←"].contains(&part) {
                    keys.extend(part.chars().map(String::from));
                } else {
                    keys.insert(part.to_string());
                }
            }
        }
        keys
    }

    /// The name help uses for a `KeyCode::…` pattern.
    fn key_name(code: &str) -> String {
        if let Some(c) = code
            .strip_prefix("Char('")
            .and_then(|c| c.strip_suffix("')"))
        {
            return if c == " " { "space".into() } else { c.into() };
        }
        match code {
            "Up" => "↑",
            "Down" => "↓",
            "Left" => "←",
            "Right" => "→",
            "PageUp" => "PgUp",
            "PageDown" => "PgDn",
            "Delete" => "Del",
            other => other,
        }
        .into()
    }

    /// Every (scope, key) `handle_main_key` acts on, read from its source.
    /// An arm whose guard compares the tab with `==` belongs to those tabs;
    /// one guarded on the stream view or the coverage view belongs to that
    /// view; anything else is global. The y/n remediation prompt is skipped:
    /// it prints its own keys.
    fn handled_keys() -> Vec<(Scope, String, String)> {
        const SRC: &str = include_str!("../app.rs");
        let start = SRC.find("\nfn handle_main_key(").expect("handle_main_key");
        let body = &SRC[start + 1..];
        let body = &body[..body[1..].find("\nfn ").map_or(body.len(), |n| n + 1)];

        let mut handled = Vec::new();
        let mut lines = body.lines().peekable();
        while let Some(line) = lines.next() {
            if !line.starts_with("        KeyCode::") {
                continue;
            }
            let mut arm = line.trim().to_string();
            while !arm.contains("=>") {
                let Some(next) = lines.next() else { break };
                arm.push(' ');
                arm.push_str(next.trim());
            }
            let head = &arm[..arm.find("=>").unwrap()];
            let (patterns, guard) = head.split_once(" if ").unwrap_or((head, ""));
            if guard.contains("pending_apply.is_some()") {
                continue;
            }
            let scopes: Vec<Scope> = if guard.contains("&& app.ui.stream_view_open") {
                vec![Scope::StreamView]
            } else if guard.contains("&& app.diagnose.show_coverage") {
                vec![Scope::DiagnoseCoverage]
            } else if guard.contains("!= Tab::") || !guard.contains("Tab::") {
                vec![Scope::Global]
            } else {
                Tab::ALL
                    .iter()
                    .filter(|t| guard.contains(&format!("== Tab::{t:?}")))
                    .map(|t| Scope::Tab(*t))
                    .collect()
            };
            assert!(!scopes.is_empty(), "no scope read from: {arm}");
            for pattern in patterns.split('|').map(str::trim) {
                let code = pattern.strip_prefix("KeyCode::").expect(pattern);
                let mut name = key_name(code);
                if guard.contains("KeyModifiers::CONTROL") {
                    name = format!("Ctrl+{}", name.to_uppercase());
                }
                for scope in &scopes {
                    handled.push((*scope, name.clone(), arm.clone()));
                }
            }
        }
        assert!(handled.len() > 50, "read only {} keys", handled.len());
        handled
    }

    #[test]
    fn every_handled_key_has_a_help_line() {
        let documented = |scope: Scope, key: &str| {
            FULL_HELP
                .iter()
                .filter(|s| s.scope == scope)
                .flat_map(|s| s.keys.iter())
                .any(|(label, _)| label_keys(label).contains(key))
        };
        let missing: Vec<String> = handled_keys()
            .into_iter()
            .filter(|(scope, key, _)| !documented(*scope, key))
            .map(|(scope, key, arm)| format!("{scope:?} `{key}`: {arm}"))
            .collect();
        assert!(
            missing.is_empty(),
            "keys with no help line:\n{}",
            missing.join("\n")
        );
    }

    #[test]
    fn help_sections_are_unique() {
        let mut seen = BTreeSet::new();
        for section in FULL_HELP {
            assert!(
                seen.insert(section.title),
                "{} appears twice",
                section.title
            );
        }
        for tab in Tab::ALL {
            let count = FULL_HELP
                .iter()
                .filter(|s| s.scope == Scope::Tab(*tab))
                .count();
            assert_eq!(count, 1, "{tab:?} has {count} help sections");
        }
    }

    #[test]
    fn label_keys_reads_the_notations_help_uses() {
        let keys = |l: &str| label_keys(l).into_iter().collect::<Vec<_>>();
        assert_eq!(keys("q / Ctrl+C"), ["Ctrl+C", "q"]);
        assert_eq!(keys("R/F/E"), ["E", "F", "R"]);
        assert_eq!(keys("] / ["), ["[", "]"]);
        assert_eq!(keys("/"), ["/"]);
        assert_eq!(keys(","), [","]);
        assert_eq!(keys("↑↓ / j/k"), ["j", "k", "↑", "↓"]);
        assert_eq!(keys("1-9, 0").len(), 10);
        assert_eq!(keys("N (shift)"), ["N"]);
    }
}
