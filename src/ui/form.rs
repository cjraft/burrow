//! 新增/编辑隧道的表单：字段状态、渲染、按键处理。

use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph};
use ratatui::Frame;

use crossterm::event::{KeyCode, KeyEvent};

use crate::config::TunnelConfig;

/// 表单模式：新增，或编辑某条隧道（携带其原名字，供 daemon 定位）。
#[derive(Debug, Clone)]
pub enum FormMode {
    Add,
    Edit(String),
}

/// 焦点字段：5 个文本 + 2 个布尔开关。
const TEXT_FIELDS: usize = 5;
const FIELD_COUNT: usize = 7;

const LABELS: [&str; FIELD_COUNT] = [
    "name        ",
    "ssh_host    ",
    "local_port  ",
    "remote_host ",
    "remote_port ",
    "keepalive   ",
    "autostart   ",
];

/// 表单按键处理的结果。
pub enum FormOutcome {
    /// 继续编辑
    Continue,
    /// 用户取消
    Cancel,
    /// 用户提交，携带解析好的配置
    Submit(TunnelConfig),
}

pub struct FormState {
    pub mode: FormMode,
    /// 文本字段：name, ssh_host, local_port, remote_host, remote_port
    text: [String; TEXT_FIELDS],
    keepalive: bool,
    autostart: bool,
    /// 当前焦点字段索引 0..FIELD_COUNT
    focus: usize,
    pub error: Option<String>,
}

impl FormState {
    pub fn new_add() -> Self {
        FormState {
            mode: FormMode::Add,
            text: [
                String::new(),
                String::new(),
                String::new(),
                "127.0.0.1".to_string(),
                String::new(),
            ],
            keepalive: true,
            autostart: false,
            focus: 0,
            error: None,
        }
    }

    /// 从现有配置构造编辑表单；`orig_name` 是编辑前的名字（供 daemon 定位）。
    pub fn from_config(orig_name: &str, c: &TunnelConfig) -> Self {
        FormState {
            mode: FormMode::Edit(orig_name.to_string()),
            text: [
                c.name.clone(),
                c.ssh_host.clone(),
                c.local_port.to_string(),
                c.remote_host.clone(),
                c.remote_port.to_string(),
            ],
            keepalive: c.keepalive,
            autostart: c.autostart,
            focus: 0,
            error: None,
        }
    }

    /// 把表单解析成配置；端口非法时返回错误串。
    fn to_config(&self) -> Result<TunnelConfig, String> {
        let name = self.text[0].trim().to_string();
        let ssh_host = self.text[1].trim().to_string();
        let local_port = parse_port(&self.text[2], "local_port")?;
        let remote_host = self.text[3].trim().to_string();
        let remote_port = parse_port(&self.text[4], "remote_port")?;

        let cfg = TunnelConfig {
            name,
            ssh_host,
            local_port,
            remote_host,
            remote_port,
            keepalive: self.keepalive,
            autostart: self.autostart,
        };
        cfg.validate()?;
        Ok(cfg)
    }

    pub fn handle_key(&mut self, key: KeyEvent) -> FormOutcome {
        match key.code {
            KeyCode::Esc => return FormOutcome::Cancel,
            KeyCode::Tab | KeyCode::Down => {
                self.focus = (self.focus + 1) % FIELD_COUNT;
            }
            KeyCode::BackTab | KeyCode::Up => {
                self.focus = (self.focus + FIELD_COUNT - 1) % FIELD_COUNT;
            }
            KeyCode::Enter => match self.to_config() {
                Ok(cfg) => return FormOutcome::Submit(cfg),
                Err(e) => self.error = Some(e),
            },
            KeyCode::Char(c) if self.focus >= TEXT_FIELDS => {
                // 布尔字段：空格/y/n/t/f 均触发切换
                if c == ' ' || c == 'y' || c == 'n' || c == 't' || c == 'f' {
                    self.toggle_bool();
                }
            }
            KeyCode::Char(c) if self.focus < TEXT_FIELDS => {
                self.text[self.focus].push(c);
            }
            KeyCode::Backspace if self.focus < TEXT_FIELDS => {
                self.text[self.focus].pop();
            }
            _ => {}
        }
        FormOutcome::Continue
    }

    fn toggle_bool(&mut self) {
        match self.focus {
            5 => self.keepalive = !self.keepalive,
            6 => self.autostart = !self.autostart,
            _ => {}
        }
    }

    fn bool_value(&self, idx: usize) -> bool {
        match idx {
            5 => self.keepalive,
            6 => self.autostart,
            _ => false,
        }
    }

    pub fn render(&self, f: &mut Frame, area: Rect) {
        let title = match self.mode {
            FormMode::Add => " 新增隧道 ",
            FormMode::Edit(_) => " 编辑隧道 ",
        };

        // 弹窗：居中，宽 60，高 = 字段数 + 边框 + 帮助 + 错误
        let popup = centered_rect(64, FIELD_COUNT as u16 + 6, area);
        f.render_widget(Clear, popup);

        let block = Block::default()
            .title(title)
            .borders(Borders::ALL)
            .border_style(Style::default().fg(Color::Cyan));
        let inner = block.inner(popup);
        f.render_widget(block, popup);

        // 逐字段一行 + 底部帮助/错误
        let mut constraints: Vec<Constraint> =
            (0..FIELD_COUNT).map(|_| Constraint::Length(1)).collect();
        constraints.push(Constraint::Length(1)); // 空行
        constraints.push(Constraint::Length(1)); // 帮助/错误
        let rows = Layout::default()
            .direction(Direction::Vertical)
            .constraints(constraints)
            .split(inner);

        for i in 0..FIELD_COUNT {
            let focused = i == self.focus;
            let label_style = if focused {
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::Gray)
            };

            let value: String = if i < TEXT_FIELDS {
                let cursor = if focused { "▏" } else { "" };
                format!("{}{}", self.text[i], cursor)
            } else {
                let on = self.bool_value(i);
                format!("[{}] {}", if on { "x" } else { " " }, if on { "开" } else { "关" })
            };

            let line = Line::from(vec![
                Span::styled(LABELS[i], label_style),
                Span::raw(": "),
                Span::styled(
                    value,
                    if focused {
                        Style::default().fg(Color::White)
                    } else {
                        Style::default().fg(Color::Gray)
                    },
                ),
            ]);
            f.render_widget(Paragraph::new(line), rows[i]);
        }

        // 帮助 / 错误行
        let help_area = rows[FIELD_COUNT + 1];
        if let Some(err) = &self.error {
            f.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    format!("⚠ {err}"),
                    Style::default().fg(Color::Red),
                ))),
                help_area,
            );
        } else {
            f.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    "Tab/↑↓ 切换字段 · 空格切换开关 · Enter 保存 · Esc 取消",
                    Style::default().fg(Color::DarkGray),
                ))),
                help_area,
            );
        }
    }
}

fn parse_port(s: &str, field: &str) -> Result<u16, String> {
    let t = s.trim();
    if t.is_empty() {
        return Err(format!("{field} 不能为空"));
    }
    t.parse::<u16>()
        .map_err(|_| format!("{field} 必须是 1-65535 的数字"))
        .and_then(|p| {
            if p == 0 {
                Err(format!("{field} 必须为 1-65535"))
            } else {
                Ok(p)
            }
        })
}

/// 在 area 内取一个居中的、指定宽高（列/行）的矩形。
pub fn centered_rect(width: u16, height: u16, area: Rect) -> Rect {
    let w = width.min(area.width);
    let h = height.min(area.height);
    let x = area.x + (area.width.saturating_sub(w)) / 2;
    let y = area.y + (area.height.saturating_sub(h)) / 2;
    Rect {
        x,
        y,
        width: w,
        height: h,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_port() {
        assert_eq!(parse_port("27017", "p"), Ok(27017));
        assert_eq!(parse_port("  8080 ", "p"), Ok(8080)); // 允许前后空白
    }

    #[test]
    fn rejects_empty_port() {
        assert!(parse_port("", "p").is_err());
        assert!(parse_port("   ", "p").is_err());
    }

    #[test]
    fn rejects_zero_port() {
        assert!(parse_port("0", "p").is_err());
    }

    #[test]
    fn rejects_out_of_range_port() {
        assert!(parse_port("65536", "p").is_err()); // 超 u16
        assert!(parse_port("-1", "p").is_err());
        assert!(parse_port("abc", "p").is_err());
    }

    #[test]
    fn centered_rect_clamps_to_area() {
        let area = Rect { x: 0, y: 0, width: 20, height: 10 };
        // 请求超出 area 的尺寸时应被裁到 area 内
        let r = centered_rect(100, 100, area);
        assert!(r.width <= area.width && r.height <= area.height);
    }
}
