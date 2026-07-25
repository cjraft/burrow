//! 单条隧道的详情 + stderr 日志视图。

use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Wrap};
use ratatui::Frame;

use crate::tunnel::{Tunnel, TunnelState};

pub fn render(f: &mut Frame, area: Rect, t: &Tunnel) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(9), Constraint::Min(3)])
        .split(area);

    // ---- 上半：字段详情 ----
    let state_color = match &t.state {
        TunnelState::Connected => Color::Green,
        TunnelState::Starting => Color::Yellow,
        TunnelState::Reconnecting => Color::Magenta,
        TunnelState::Stopped => Color::DarkGray,
        TunnelState::Error(_) => Color::Red,
    };

    let mut lines = vec![
        kv("Name", &t.config.name),
        kv("SSH Host", &t.config.ssh_host),
        kv("Route", &t.config.route_summary()),
        Line::from(vec![
            Span::styled("Status      : ", Style::default().fg(Color::Gray)),
            Span::styled(
                t.state.label(),
                Style::default().fg(state_color).add_modifier(Modifier::BOLD),
            ),
        ]),
        kv(
            "Keepalive",
            if t.config.keepalive { "on" } else { "off" },
        ),
        kv(
            "PID",
            &t.pid.map(|p| p.to_string()).unwrap_or_else(|| "-".into()),
        ),
        kv("Restarts", &t.restarts.to_string()),
    ];
    if let TunnelState::Error(msg) = &t.state {
        lines.push(Line::from(vec![
            Span::styled("Last error  : ", Style::default().fg(Color::Gray)),
            Span::styled(msg.clone(), Style::default().fg(Color::Red)),
        ]));
    }

    let detail = Paragraph::new(lines)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(format!(" 详情 · {} ", t.config.name)),
        )
        .wrap(Wrap { trim: true });
    f.render_widget(detail, chunks[0]);

    // ---- 下半：stderr 日志（取尾部若干行）----
    let inner_h = chunks[1].height.saturating_sub(2) as usize;
    let tail = t.log_tail(inner_h.max(1));
    let log_lines: Vec<Line> = if tail.is_empty() {
        vec![Line::from(Span::styled(
            "（暂无日志）",
            Style::default().fg(Color::DarkGray),
        ))]
    } else {
        tail.into_iter()
            .map(|l| Line::from(Span::styled(l, Style::default().fg(Color::Gray))))
            .collect()
    };

    let log = Paragraph::new(log_lines)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" ssh stderr 日志 "),
        )
        .wrap(Wrap { trim: false });
    f.render_widget(log, chunks[1]);
}

fn kv<'a>(key: &'a str, value: &str) -> Line<'a> {
    Line::from(vec![
        Span::styled(
            format!("{key:<12}: "),
            Style::default().fg(Color::Gray),
        ),
        Span::styled(value.to_string(), Style::default().fg(Color::White)),
    ])
}
