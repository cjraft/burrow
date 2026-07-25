//! 隧道列表表格渲染。

use ratatui::layout::{Constraint, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Text;
use ratatui::widgets::{Block, Borders, Cell, Row, Table, TableState};
use ratatui::Frame;

use crate::manager::Manager;
use crate::tunnel::{Tunnel, TunnelState};

/// 状态对应的颜色。
fn state_color(state: &TunnelState) -> Color {
    match state {
        TunnelState::Connected => Color::Green,
        TunnelState::Starting => Color::Yellow,
        TunnelState::Reconnecting => Color::Magenta,
        TunnelState::Stopped => Color::DarkGray,
        TunnelState::Error(_) => Color::Red,
    }
}

/// 把 uptime 格式化成 `1h02m` / `03m12s` / `08s`。
fn fmt_uptime(t: &Tunnel) -> String {
    match t.uptime() {
        None => "-".to_string(),
        Some(d) => {
            let secs = d.as_secs();
            let (h, m, s) = (secs / 3600, (secs % 3600) / 60, secs % 60);
            if h > 0 {
                format!("{h}h{m:02}m")
            } else if m > 0 {
                format!("{m:02}m{s:02}s")
            } else {
                format!("{s:02}s")
            }
        }
    }
}

pub fn render(f: &mut Frame, area: Rect, mgr: &Manager, state: &mut TableState) {
    let header = Row::new(vec![
        Cell::from("Name"),
        Cell::from("SSH Host"),
        Cell::from("Local → Remote"),
        Cell::from("Status"),
        Cell::from("PID"),
        Cell::from("Restarts"),
        Cell::from("Uptime"),
    ])
    .style(
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    );

    let rows: Vec<Row> = mgr
        .tunnels
        .iter()
        .map(|t| {
            let color = state_color(&t.state);
            let pid = t.pid.map(|p| p.to_string()).unwrap_or_else(|| "-".into());
            Row::new(vec![
                Cell::from(t.config.name.clone()),
                Cell::from(t.config.ssh_host.clone()),
                Cell::from(t.config.route_summary()),
                Cell::from(Text::styled(
                    t.state.label().to_string(),
                    Style::default().fg(color).add_modifier(Modifier::BOLD),
                )),
                Cell::from(pid),
                Cell::from(t.restarts.to_string()),
                Cell::from(fmt_uptime(t)),
            ])
        })
        .collect();

    let widths = [
        Constraint::Length(16),
        Constraint::Length(12),
        Constraint::Length(26),
        Constraint::Length(13),
        Constraint::Length(8),
        Constraint::Length(9),
        Constraint::Length(8),
    ];

    let table = Table::new(rows, widths)
        .header(header)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" 隧道列表 "),
        )
        .row_highlight_style(
            Style::default()
                .bg(Color::Rgb(40, 44, 52))
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▶ ");

    f.render_stateful_widget(table, area, state);
}
