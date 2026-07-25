//! TUI 主控（daemon 的瘦客户端）：终端初始化、事件循环、按键→IPC 命令、
//! 页面状态机。隧道状态每 ~0.5s 从 daemon 拉一次快照渲染。
//!
//! 退出语义：`q` / Ctrl-C = 退出 TUI，daemon + 隧道继续后台跑（保活仍在线）；
//! `Q`（Shift+q）= 停掉 daemon + 所有隧道再退出（彻底关服务，带二次确认）。

mod detail;
mod form;
mod table;

use std::io::{self, Stdout};
use std::time::{Duration, Instant};

use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph, TableState};
use ratatui::{Frame, Terminal};

use crate::client;
use crate::ipc::{Request, Response, TunnelView};
use form::{FormMode, FormOutcome, FormState};

type Tui = Terminal<CrosstermBackend<Stdout>>;

/// 从 daemon 拉取快照的节奏。
const POLL: Duration = Duration::from_millis(500);

/// 当前页面/模态。
enum Screen {
    /// 主列表
    List,
    /// 新增/编辑表单
    Form(FormState),
    /// 详情 + 日志
    Detail,
    /// 删除确认（携带待删隧道名）
    ConfirmDelete(String),
    /// 彻底关停确认（Q）
    ConfirmShutdown,
}

pub struct App {
    /// 从 daemon 拉来的隧道快照（渲染数据源）。
    tunnels: Vec<TunnelView>,
    screen: Screen,
    table_state: TableState,
    /// 底部一次性提示（操作反馈）。
    flash: Option<String>,
    should_quit: bool,
    last_poll: Instant,
}

impl App {
    pub fn new() -> Self {
        let mut app = App {
            tunnels: Vec::new(),
            screen: Screen::List,
            table_state: TableState::default(),
            flash: None,
            should_quit: false,
            last_poll: Instant::now(),
        };
        app.refresh();
        if !app.tunnels.is_empty() {
            app.table_state.select(Some(0));
        }
        app
    }

    /// 运行 TUI 直到用户退出。
    pub fn run(mut self) -> Result<()> {
        let mut terminal = setup_terminal()?;
        let res = self.event_loop(&mut terminal);
        restore_terminal(&mut terminal)?;
        res
    }

    fn event_loop(&mut self, terminal: &mut Tui) -> Result<()> {
        loop {
            terminal.draw(|f| self.draw(f))?;

            let timeout = POLL
                .checked_sub(self.last_poll.elapsed())
                .unwrap_or(Duration::ZERO);
            if event::poll(timeout)? {
                if let Event::Key(key) = event::read()? {
                    if key.kind == KeyEventKind::Press {
                        self.on_key(key);
                    }
                }
            }

            if self.last_poll.elapsed() >= POLL {
                self.refresh();
                self.last_poll = Instant::now();
            }

            if self.should_quit {
                return Ok(());
            }
        }
    }

    // ---- 与 daemon 交互 ----

    /// 拉一次快照刷新本地缓存。
    fn refresh(&mut self) {
        match client::request(&Request::Snapshot) {
            Ok(Response::Snapshot(v)) => {
                self.tunnels = v;
                self.fix_selection();
            }
            Ok(Response::Error(e)) => self.flash = Some(format!("daemon 出错: {e}")),
            Ok(_) => {}
            Err(e) => self.flash = Some(format!("与 daemon 断连: {e}")),
        }
    }

    /// 发一个命令，成功则显示 ok_msg，随后刷新快照。
    fn send(&mut self, req: Request, ok_msg: &str) {
        match client::request(&req) {
            Ok(Response::Ok) => self.flash = Some(ok_msg.to_string()),
            Ok(Response::Error(e)) => self.flash = Some(format!("失败: {e}")),
            Ok(_) => {}
            Err(e) => self.flash = Some(format!("与 daemon 断连: {e}")),
        }
        self.refresh();
    }

    fn selected_name(&self) -> Option<String> {
        self.table_state
            .selected()
            .and_then(|i| self.tunnels.get(i))
            .map(|t| t.name.clone())
    }

    fn selected_view(&self) -> Option<&TunnelView> {
        self.table_state.selected().and_then(|i| self.tunnels.get(i))
    }

    // ---- 按键分发 ----

    fn on_key(&mut self, key: KeyEvent) {
        // 全局 Ctrl-C：等同 q（退出 TUI，daemon 留守）。
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            self.should_quit = true;
            return;
        }

        match &mut self.screen {
            Screen::List => self.on_key_list(key),
            Screen::Detail => {
                if matches!(key.code, KeyCode::Esc | KeyCode::Char('q') | KeyCode::Enter) {
                    self.screen = Screen::List;
                }
            }
            Screen::Form(_) => self.on_key_form(key),
            Screen::ConfirmDelete(_) => self.on_key_confirm_delete(key),
            Screen::ConfirmShutdown => self.on_key_confirm_shutdown(key),
        }
    }

    fn on_key_list(&mut self, key: KeyEvent) {
        self.flash = None;
        match key.code {
            // 大写 Q：彻底关停 daemon + 所有隧道（带确认）
            KeyCode::Char('Q') => self.screen = Screen::ConfirmShutdown,
            // 小写 q：只退出 TUI，daemon 与隧道继续后台跑
            KeyCode::Char('q') => self.should_quit = true,
            KeyCode::Down | KeyCode::Char('j') => self.move_selection(1),
            KeyCode::Up | KeyCode::Char('k') => self.move_selection(-1),
            KeyCode::Char('s') => {
                if let Some(name) = self.selected_name() {
                    self.send(Request::Start(name), "已启动");
                }
            }
            KeyCode::Char('x') => {
                if let Some(name) = self.selected_name() {
                    self.send(Request::Stop(name), "已停止");
                }
            }
            KeyCode::Char('r') => {
                if let Some(name) = self.selected_name() {
                    self.send(Request::Restart(name), "已重启");
                }
            }
            KeyCode::Char('a') => {
                self.screen = Screen::Form(FormState::new_add());
            }
            KeyCode::Char('e') => {
                if let Some(v) = self.selected_view() {
                    let form = FormState::from_config(&v.name, &v.to_config());
                    self.screen = Screen::Form(form);
                }
            }
            KeyCode::Char('d') => {
                if let Some(name) = self.selected_name() {
                    self.screen = Screen::ConfirmDelete(name);
                }
            }
            KeyCode::Enter if self.table_state.selected().is_some() => {
                self.screen = Screen::Detail;
            }
            _ => {}
        }
    }

    fn on_key_form(&mut self, key: KeyEvent) {
        let Screen::Form(state) = &mut self.screen else {
            return;
        };
        match state.handle_key(key) {
            FormOutcome::Continue => {}
            FormOutcome::Cancel => self.screen = Screen::List,
            FormOutcome::Submit(cfg) => {
                let req = match &state.mode {
                    FormMode::Add => Request::Add(cfg),
                    FormMode::Edit(orig) => Request::Update {
                        name: orig.clone(),
                        config: cfg,
                    },
                };
                // 直接发给 daemon，由 daemon 做查重/校验并落盘。
                match client::request(&req) {
                    Ok(Response::Ok) => {
                        self.flash = Some("已保存".into());
                        self.screen = Screen::List;
                        self.refresh();
                        if self.table_state.selected().is_none() && !self.tunnels.is_empty() {
                            self.table_state.select(Some(0));
                        }
                    }
                    Ok(Response::Error(e)) => {
                        if let Screen::Form(s) = &mut self.screen {
                            s.error = Some(e);
                        }
                    }
                    Ok(_) => {}
                    Err(e) => {
                        if let Screen::Form(s) = &mut self.screen {
                            s.error = Some(format!("与 daemon 断连: {e}"));
                        }
                    }
                }
            }
        }
    }

    fn on_key_confirm_delete(&mut self, key: KeyEvent) {
        let Screen::ConfirmDelete(name) = &self.screen else {
            return;
        };
        match key.code {
            KeyCode::Char('y') | KeyCode::Enter => {
                let name = name.clone();
                self.send(Request::Remove(name), "已删除");
                self.screen = Screen::List;
            }
            KeyCode::Char('n') | KeyCode::Esc => self.screen = Screen::List,
            _ => {}
        }
    }

    fn on_key_confirm_shutdown(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('y') | KeyCode::Enter => {
                // 让 daemon 停掉所有隧道并自我退出，然后 TUI 也退。
                let _ = client::request(&Request::Shutdown { stop_tunnels: true });
                self.should_quit = true;
            }
            KeyCode::Char('n') | KeyCode::Esc => self.screen = Screen::List,
            _ => {}
        }
    }

    fn move_selection(&mut self, delta: i32) {
        let len = self.tunnels.len();
        if len == 0 {
            return;
        }
        let cur = self.table_state.selected().unwrap_or(0) as i32;
        let next = (cur + delta).rem_euclid(len as i32) as usize;
        self.table_state.select(Some(next));
    }

    /// 快照刷新/删除后修正选中项，避免越界。
    fn fix_selection(&mut self) {
        let len = self.tunnels.len();
        if len == 0 {
            self.table_state.select(None);
        } else {
            let cur = self.table_state.selected().unwrap_or(0);
            self.table_state.select(Some(cur.min(len - 1)));
        }
    }

    // ---- 渲染 ----

    fn draw(&mut self, f: &mut Frame) {
        let area = f.area();
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(3), // 顶部标题/汇总
                Constraint::Min(3),    // 主区
                Constraint::Length(1), // 底部帮助条
            ])
            .split(area);

        self.draw_header(f, chunks[0]);

        match &self.screen {
            Screen::Detail => {
                if let Some(t) = self.selected_view() {
                    detail::render(f, chunks[1], t);
                }
            }
            _ => {
                table::render(f, chunks[1], &self.tunnels, &mut self.table_state);
                if self.tunnels.is_empty() {
                    draw_empty_hint(f, chunks[1]);
                }
            }
        }

        self.draw_footer(f, chunks[2]);

        // 模态叠加
        match &self.screen {
            Screen::Form(state) => state.render(f, area),
            Screen::ConfirmDelete(name) => {
                draw_confirm(
                    f,
                    area,
                    " 删除隧道 ",
                    &format!("确认删除隧道 “{name}” ？"),
                    "y 确认 · n/Esc 取消",
                    Color::Red,
                );
            }
            Screen::ConfirmShutdown => {
                draw_confirm(
                    f,
                    area,
                    " 彻底关停 ",
                    "停掉后台 daemon 和所有隧道？（连接会中断）",
                    "y 确认关停 · n/Esc 取消",
                    Color::Red,
                );
            }
            _ => {}
        }
    }

    fn draw_header(&self, f: &mut Frame, area: Rect) {
        let total = self.tunnels.len();
        let connected = self
            .tunnels
            .iter()
            .filter(|t| t.state == "Connected")
            .count();
        let title = Line::from(vec![
            Span::styled(
                " tunnel-manager ",
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw("  "),
            Span::styled(format!("共 {total} 条"), Style::default().fg(Color::White)),
            Span::raw(" · "),
            Span::styled(
                format!("已连 {connected} 条"),
                Style::default().fg(Color::Green),
            ),
            Span::raw("  "),
            Span::styled(
                "(daemon 常驻，掉线自动重连)",
                Style::default().fg(Color::DarkGray),
            ),
        ]);
        let block = Block::default().borders(Borders::ALL);
        f.render_widget(Paragraph::new(title).block(block), area);
    }

    fn draw_footer(&self, f: &mut Frame, area: Rect) {
        // 底部帮助条：键用青色加粗、说明用亮灰、分隔用暗灰，保证深色终端可读。
        let items: &[(&str, &str)] = match self.screen {
            Screen::Detail => &[("Esc/Enter", "返回列表")],
            Screen::List => &[
                ("↑↓/jk", "选择"),
                ("s", "启动"),
                ("x", "停止"),
                ("r", "重启"),
                ("a", "新增"),
                ("e", "编辑"),
                ("d", "删除"),
                ("Enter", "详情"),
                ("q", "退出(后台留守)"),
                ("Q", "彻底关停"),
            ],
            _ => &[],
        };

        let key_style = Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD);
        let desc_style = Style::default().fg(Color::Gray);
        let sep_style = Style::default().fg(Color::DarkGray);

        let mut spans: Vec<Span> = Vec::new();
        if let Some(flash) = &self.flash {
            spans.push(Span::styled(
                format!("✓ {flash}   "),
                Style::default().fg(Color::Green).add_modifier(Modifier::BOLD),
            ));
        }
        for (i, (k, d)) in items.iter().enumerate() {
            if i > 0 {
                spans.push(Span::styled(" · ", sep_style));
            }
            spans.push(Span::styled(*k, key_style));
            spans.push(Span::raw(" "));
            spans.push(Span::styled(*d, desc_style));
        }
        f.render_widget(Paragraph::new(Line::from(spans)), area);
    }
}

fn draw_empty_hint(f: &mut Frame, area: Rect) {
    let hint = Paragraph::new(vec![
        Line::from(""),
        Line::from(Span::styled(
            "还没有隧道，按 a 新增一条。",
            Style::default().fg(Color::DarkGray),
        )),
        Line::from(Span::styled(
            "例如：name=cz-mongo ssh_host=cz local=27017 remote=127.0.0.1:27017",
            Style::default().fg(Color::DarkGray),
        )),
    ])
    .alignment(Alignment::Center);
    let inner = Rect {
        x: area.x + 1,
        y: area.y + area.height / 2,
        width: area.width.saturating_sub(2),
        height: 3.min(area.height),
    };
    f.render_widget(hint, inner);
}

/// 通用确认弹窗。
fn draw_confirm(f: &mut Frame, area: Rect, title: &str, prompt: &str, help: &str, color: Color) {
    let popup = form::centered_rect(56, 6, area);
    f.render_widget(Clear, popup);
    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(color));
    let inner = block.inner(popup);
    f.render_widget(block, popup);

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .split(inner);
    f.render_widget(Paragraph::new(prompt).alignment(Alignment::Center), rows[0]);
    f.render_widget(
        Paragraph::new(Line::from(Span::styled(
            help,
            Style::default().fg(Color::DarkGray),
        )))
        .alignment(Alignment::Center),
        rows[2],
    );
}

// ---- 终端初始化/恢复 ----

fn setup_terminal() -> Result<Tui> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let terminal = Terminal::new(backend)?;
    Ok(terminal)
}

fn restore_terminal(terminal: &mut Tui) -> Result<()> {
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;
    Ok(())
}
