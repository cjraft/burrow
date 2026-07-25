//! TUI 主控：终端初始化、事件循环、按键分发、页面状态机、退出确认。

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

use crate::manager::Manager;
use form::{FormOutcome, FormState};

type Tui = Terminal<CrosstermBackend<Stdout>>;

/// tick 周期：保活/探活/刷新的节奏。
const TICK: Duration = Duration::from_millis(500);

/// 当前页面/模态。
enum Screen {
    /// 主列表
    List,
    /// 新增/编辑表单
    Form(FormState),
    /// 详情 + 日志
    Detail,
    /// 删除确认（携带待删索引）
    ConfirmDelete(usize),
    /// 退出确认（还有隧道在跑时询问：保留/停止/取消）
    ConfirmQuit,
}

pub struct App {
    mgr: Manager,
    screen: Screen,
    table_state: TableState,
    /// 主列表底部的一次性提示（操作反馈）。
    flash: Option<String>,
    should_quit: bool,
    last_tick: Instant,
}

impl App {
    pub fn new(mgr: Manager) -> Self {
        let mut table_state = TableState::default();
        if !mgr.is_empty() {
            table_state.select(Some(0));
        }
        App {
            mgr,
            screen: Screen::List,
            table_state,
            flash: None,
            should_quit: false,
            last_tick: Instant::now(),
        }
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

            // 有事件就处理；否则每 TICK 推进一次保活。
            let timeout = TICK
                .checked_sub(self.last_tick.elapsed())
                .unwrap_or(Duration::ZERO);
            if event::poll(timeout)? {
                if let Event::Key(key) = event::read()? {
                    if key.kind == KeyEventKind::Press {
                        self.on_key(key);
                    }
                }
            }

            if self.last_tick.elapsed() >= TICK {
                self.mgr.tick();
                self.last_tick = Instant::now();
            }

            if self.should_quit {
                return Ok(());
            }
        }
    }

    // ---- 按键分发 ----

    fn on_key(&mut self, key: KeyEvent) {
        // 全局 Ctrl-C：等同请求退出（走退出确认）。
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            self.request_quit();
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
            Screen::ConfirmQuit => self.on_key_confirm_quit(key),
        }
    }

    fn on_key_list(&mut self, key: KeyEvent) {
        self.flash = None;
        match key.code {
            KeyCode::Char('q') => self.request_quit(),
            KeyCode::Down | KeyCode::Char('j') => self.move_selection(1),
            KeyCode::Up | KeyCode::Char('k') => self.move_selection(-1),
            KeyCode::Char('s') => {
                if let Some(i) = self.table_state.selected() {
                    self.mgr.start(i);
                    self.flash = Some("已启动".into());
                }
            }
            KeyCode::Char('x') => {
                if let Some(i) = self.table_state.selected() {
                    self.mgr.stop(i);
                    self.flash = Some("已停止".into());
                }
            }
            KeyCode::Char('r') => {
                if let Some(i) = self.table_state.selected() {
                    self.mgr.restart(i);
                    self.flash = Some("已重启".into());
                }
            }
            KeyCode::Char('a') => {
                self.screen = Screen::Form(FormState::new_add());
            }
            KeyCode::Char('e') => {
                if let Some(i) = self.table_state.selected() {
                    let cfg = self.mgr.tunnels[i].config.clone();
                    self.screen = Screen::Form(FormState::from_config(i, &cfg));
                }
            }
            KeyCode::Char('d') => {
                if let Some(i) = self.table_state.selected() {
                    self.screen = Screen::ConfirmDelete(i);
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
                let mode = state.mode;
                // 查重（改名时跳过自身）。
                let skip = match mode {
                    form::FormMode::Edit(i) => Some(i),
                    form::FormMode::Add => None,
                };
                if self.mgr.name_exists(&cfg.name, skip) {
                    state.error = Some(format!("名字 “{}” 已存在", cfg.name));
                    return;
                }
                let result = match mode {
                    form::FormMode::Add => self.mgr.add(cfg),
                    form::FormMode::Edit(i) => self.mgr.update(i, cfg),
                };
                match result {
                    Ok(()) => {
                        if matches!(mode, form::FormMode::Add) && self.table_state.selected().is_none()
                        {
                            self.table_state.select(Some(0));
                        }
                        self.flash = Some("已保存".into());
                        self.screen = Screen::List;
                    }
                    Err(e) => state.error = Some(format!("保存失败: {e}")),
                }
            }
        }
    }

    fn on_key_confirm_delete(&mut self, key: KeyEvent) {
        let Screen::ConfirmDelete(idx) = self.screen else {
            return;
        };
        match key.code {
            KeyCode::Char('y') | KeyCode::Enter => {
                let _ = self.mgr.remove(idx);
                self.fix_selection();
                self.flash = Some("已删除".into());
                self.screen = Screen::List;
            }
            KeyCode::Char('n') | KeyCode::Esc => self.screen = Screen::List,
            _ => {}
        }
    }

    fn on_key_confirm_quit(&mut self, key: KeyEvent) {
        match key.code {
            // k = keep（后台保留），s = stop（全部停止），Esc/n = 取消
            KeyCode::Char('k') => {
                self.mgr.detach_and_persist_runtime();
                self.should_quit = true;
            }
            KeyCode::Char('s') => {
                self.mgr.stop_all();
                self.should_quit = true;
            }
            KeyCode::Char('n') | KeyCode::Esc => self.screen = Screen::List,
            _ => {}
        }
    }

    /// 请求退出：有隧道在跑就弹确认，否则直接退。
    fn request_quit(&mut self) {
        let any_running = self.mgr.tunnels.iter().any(|t| t.pid.is_some());
        if any_running {
            self.screen = Screen::ConfirmQuit;
        } else {
            self.should_quit = true;
        }
    }

    fn move_selection(&mut self, delta: i32) {
        let len = self.mgr.len();
        if len == 0 {
            return;
        }
        let cur = self.table_state.selected().unwrap_or(0) as i32;
        let next = (cur + delta).rem_euclid(len as i32) as usize;
        self.table_state.select(Some(next));
    }

    /// 删除后修正选中项，避免越界。
    fn fix_selection(&mut self) {
        let len = self.mgr.len();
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
                if let Some(i) = self.table_state.selected() {
                    if let Some(t) = self.mgr.tunnels.get(i) {
                        detail::render(f, chunks[1], t);
                    }
                }
            }
            _ => {
                table::render(f, chunks[1], &self.mgr, &mut self.table_state);
                if self.mgr.is_empty() {
                    draw_empty_hint(f, chunks[1]);
                }
            }
        }

        self.draw_footer(f, chunks[2]);

        // 模态叠加
        match &self.screen {
            Screen::Form(state) => state.render(f, area),
            Screen::ConfirmDelete(i) => {
                let name = self
                    .mgr
                    .tunnels
                    .get(*i)
                    .map(|t| t.config.name.clone())
                    .unwrap_or_default();
                draw_confirm(
                    f,
                    area,
                    " 删除隧道 ",
                    &format!("确认删除隧道 “{name}” ？"),
                    "y 确认 · n/Esc 取消",
                    Color::Red,
                );
            }
            Screen::ConfirmQuit => {
                draw_confirm(
                    f,
                    area,
                    " 退出 ",
                    "还有隧道在运行，如何处理？",
                    "k 后台保留 · s 全部停止 · Esc 取消",
                    Color::Yellow,
                );
            }
            _ => {}
        }
    }

    fn draw_header(&self, f: &mut Frame, area: Rect) {
        let total = self.mgr.len();
        let connected = self.mgr.connected_count();
        let title = Line::from(vec![
            Span::styled(
                " tunnel-manager ",
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw("  "),
            Span::styled(
                format!("共 {total} 条"),
                Style::default().fg(Color::White),
            ),
            Span::raw(" · "),
            Span::styled(
                format!("已连 {connected} 条"),
                Style::default().fg(Color::Green),
            ),
        ]);
        let block = Block::default().borders(Borders::ALL);
        f.render_widget(Paragraph::new(title).block(block), area);
    }

    fn draw_footer(&self, f: &mut Frame, area: Rect) {
        let help = match self.screen {
            Screen::Detail => "Esc/Enter 返回列表",
            Screen::List => {
                "↑↓/jk 选择 · s 启动 · x 停止 · r 重启 · a 新增 · e 编辑 · d 删除 · Enter 详情 · q 退出"
            }
            _ => "",
        };
        let text = if let Some(flash) = &self.flash {
            Line::from(vec![
                Span::styled(
                    format!("✓ {flash}   "),
                    Style::default().fg(Color::Green),
                ),
                Span::styled(help, Style::default().fg(Color::DarkGray)),
            ])
        } else {
            Line::from(Span::styled(help, Style::default().fg(Color::DarkGray)))
        };
        f.render_widget(Paragraph::new(text), area);
    }
}

fn draw_empty_hint(f: &mut Frame, area: Rect) {
    // 表格内居中提示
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
fn draw_confirm(
    f: &mut Frame,
    area: Rect,
    title: &str,
    prompt: &str,
    help: &str,
    color: Color,
) {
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
    f.render_widget(
        Paragraph::new(prompt).alignment(Alignment::Center),
        rows[0],
    );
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
