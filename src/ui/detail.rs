//! 单条隧道的详情 + stderr 日志视图（数据来自 TunnelView 快照）。

use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Wrap};
use ratatui::Frame;

use super::table::state_color;
use crate::ipc::TunnelView;

pub fn render(f: &mut Frame, area: Rect, t: &TunnelView) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(9), Constraint::Min(3)])
        .split(area);

    // ---- 上半：字段详情 ----
    let color = state_color(&t.state);

    let mut lines = vec![
        kv("Name", &t.name),
        kv("SSH Host", &t.ssh_host),
        kv("Route", &t.route),
        Line::from(vec![
            Span::styled("Status      : ", Style::default().fg(Color::Gray)),
            Span::styled(
                t.state.clone(),
                Style::default().fg(color).add_modifier(Modifier::BOLD),
            ),
        ]),
        kv("Keepalive", if t.keepalive { "on" } else { "off" }),
        kv(
            "PID",
            &t.pid.map(|p| p.to_string()).unwrap_or_else(|| "-".into()),
        ),
        kv("Restarts", &t.restarts.to_string()),
    ];
    if let Some(msg) = &t.last_error {
        lines.push(Line::from(vec![
            Span::styled("Last error  : ", Style::default().fg(Color::Gray)),
            Span::styled(msg.clone(), Style::default().fg(Color::Red)),
        ]));
    }

    let detail = Paragraph::new(lines)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(format!(" 详情 · {} ", t.name)),
        )
        .wrap(Wrap { trim: true });
    f.render_widget(detail, chunks[0]);

    // ---- 下半：stderr 日志（取尾部若干行）----
    let inner_h = chunks[1].height.saturating_sub(2) as usize;
    let n = inner_h.max(1);
    let tail: Vec<String> = t.log_tail.iter().rev().take(n).rev().cloned().collect();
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
