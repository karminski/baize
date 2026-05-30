use crate::error::{AgentError, Result};
use crate::events::AgentEvent;
use crate::service::AgentService;
use crate::session::{AgentPhase, AgentSession};
use crate::tools::tool_display_name;
use baize_llm::{LlmClient, LlmConfig};
use baize_core::FeatureSearchSnapshot;
use baize_tui::{SectorMapSnapshot, MAP_COLS};
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Wrap};
use ratatui::Frame;
use std::sync::Arc;
use std::time::Duration;
use tokio::runtime::Runtime;
use tokio::sync::{broadcast, Mutex};

pub struct AgentApp {
    service: Arc<AgentService>,
    event_rx: broadcast::Receiver<AgentEvent>,
    input: String,
    chat_scroll: usize,
    stick_to_bottom: bool,
    status_lines: Vec<String>,
    sector_snapshot: Option<SectorMapSnapshot>,
    feature_search_snapshot: Option<FeatureSearchSnapshot>,
    runtime: Runtime,
    confirm_selection: bool,
    anim_frame: u8,
    quit_requested: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RunningTaskKind {
    None,
    Llm,
    Scan,
    FeatureSearch,
    Recover,
}

const SPINNER_FRAMES: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

fn with_session<F, T>(session: &Arc<Mutex<AgentSession>>, f: F) -> T
where
    F: FnOnce(&mut AgentSession) -> T,
{
    let mut guard = session.blocking_lock();
    f(&mut guard)
}

impl AgentApp {
    pub fn new_with_config(
        config: LlmConfig,
        output_dir: String,
        carve_threads: usize,
        probe_workers: Option<usize>,
    ) -> Result<Self> {
        let llm_summary = config.redacted_summary();
        let client = LlmClient::new(config)?;
        let service = Arc::new(AgentService::new(
            output_dir,
            carve_threads,
            probe_workers,
            client,
        ));
        let event_rx = service.subscribe();

        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .map_err(|e| AgentError::Message(e.to_string()))?;

        Ok(Self {
            service,
            event_rx,
            input: String::new(),
            chat_scroll: 0,
            stick_to_bottom: true,
            status_lines: vec![
                "白泽恢复向导".into(),
                "阶段: 欢迎".into(),
                llm_summary,
            ],
            sector_snapshot: None,
            feature_search_snapshot: None,
            runtime,
            confirm_selection: true,
            anim_frame: 0,
            quit_requested: false,
        })
    }

    fn session_handle(&self) -> Arc<Mutex<AgentSession>> {
        self.service.session_handle()
    }

    fn scroll_chat_to_bottom(&mut self) {
        self.stick_to_bottom = true;
    }

    fn chat_scroll_offset(&self, total_lines: usize, viewport_height: u16) -> u16 {
        if total_lines == 0 {
            return 0;
        }
        let viewport = viewport_height.max(1) as usize;
        let max_scroll = total_lines.saturating_sub(viewport);
        let offset = if self.stick_to_bottom {
            max_scroll
        } else {
            self.chat_scroll.min(max_scroll)
        };
        offset.min(u16::MAX as usize) as u16
    }

    fn spinner_frame(&self) -> &'static str {
        SPINNER_FRAMES[(self.anim_frame as usize) % SPINNER_FRAMES.len()]
    }

    fn running_kind(&self) -> RunningTaskKind {
        if !self.service.is_busy() {
            return RunningTaskKind::None;
        }
        let phase = self.session_handle().blocking_lock().phase;
        match phase {
            AgentPhase::Scanning => RunningTaskKind::Scan,
            AgentPhase::Recovering => RunningTaskKind::Recover,
            AgentPhase::FeatureSearch => RunningTaskKind::FeatureSearch,
            _ => RunningTaskKind::Llm,
        }
    }

    fn pending_status_label(&self) -> Option<String> {
        let spin = self.spinner_frame();
        Some(match self.running_kind() {
            RunningTaskKind::None => return None,
            RunningTaskKind::Llm => format!("AI 思考中 {spin}"),
            RunningTaskKind::Scan => format!("磁盘扫描进行中 {spin}"),
            RunningTaskKind::FeatureSearch => format!("特征检索进行中 {spin}"),
            RunningTaskKind::Recover => format!("文件恢复进行中 {spin}"),
        })
    }

    fn chat_input_disabled(&self) -> bool {
        self.service.is_busy() || self.session_pending_confirm()
    }

    fn input_area_title(&self) -> String {
        if self.session_pending_confirm() {
            return "请在弹窗中确认（←→ 选择，Enter 确认）— 输入已禁用".into();
        }
        if let Some(label) = self.pending_status_label() {
            return format!("{label} — 输入已禁用");
        }
        "输入消息 (Enter 发送, Esc/Ctrl+D 退出)".into()
    }

    fn input_area_body_and_style(&self) -> (String, Style) {
        if self.session_pending_confirm() {
            return (
                "任务等待确认，请使用弹窗操作…".into(),
                Style::default()
                    .fg(Color::DarkGray)
                    .add_modifier(Modifier::ITALIC),
            );
        }
        if self.service.is_busy() {
            let hint = self
                .pending_status_label()
                .unwrap_or_else(|| "任务进行中 …".into());
            return (
                format!("{hint} 请稍候，完成后可继续输入"),
                Style::default()
                    .fg(Color::DarkGray)
                    .add_modifier(Modifier::ITALIC),
            );
        }
        (self.input.clone(), Style::default())
    }

    fn drain_events(&mut self) {
        loop {
            match self.event_rx.try_recv() {
                Ok(event) => self.handle_event(event),
                Err(broadcast::error::TryRecvError::Empty) => break,
                Err(broadcast::error::TryRecvError::Lagged(_)) => continue,
                Err(broadcast::error::TryRecvError::Closed) => break,
            }
        }
    }

    fn handle_event(&mut self, event: AgentEvent) {
        match event {
            AgentEvent::SessionUpdated { .. } => {
                self.scroll_chat_to_bottom();
            }
            AgentEvent::ScanProgress { snapshot } => {
                self.sector_snapshot = Some(snapshot);
            }
            AgentEvent::ScanComplete { recoverable_count, .. } => {
                self.sector_snapshot = None;
                self.status_lines.push(format!(
                    "扫描完成: 找到 {recoverable_count} 个可恢复项"
                ));
                self.scroll_chat_to_bottom();
            }
            AgentEvent::DiskLayoutProgress { .. } | AgentEvent::DiskLayoutComplete { .. } => {}
            AgentEvent::RecoverProgress { snapshot } => {
                self.sector_snapshot = Some(snapshot);
            }
            AgentEvent::RecoverComplete {
                recovered_count,
                output_dir,
            } => {
                self.sector_snapshot = None;
                self.status_lines
                    .push(format!("已恢复 {recovered_count} 个文件到 {output_dir}"));
                self.scroll_chat_to_bottom();
            }
            AgentEvent::FeatureSearchProgress { snapshot } => {
                self.feature_search_snapshot = Some(snapshot);
            }
            AgentEvent::FeatureSearchComplete { .. } => {
                self.feature_search_snapshot = None;
                self.scroll_chat_to_bottom();
            }
            AgentEvent::Error { .. } => {
                self.scroll_chat_to_bottom();
            }
            AgentEvent::LlmLog { .. } => {}
        }
    }

    pub fn tick(&mut self) -> Result<bool> {
        if self.service.is_busy() {
            self.anim_frame = self.anim_frame.wrapping_add(1);
        }
        self.drain_events();
        self.update_status_header();
        let done = with_session(&self.session_handle(), |s| s.phase == AgentPhase::Done);
        Ok(!done)
    }

    fn update_status_header(&mut self) {
        self.status_lines.clear();
        with_session(&self.session_handle(), |s| {
            self.status_lines.extend(crate::prompts::build_status_lines(s));
        });
        if let Some(snapshot) = &self.sector_snapshot {
            for line in snapshot.render_lines_plain() {
                self.status_lines.push(line);
            }
        }
        if let Some(fs) = &self.feature_search_snapshot {
            self.status_lines
                .push(format!("特征检索: {}", fs.phase_label));
            match fs.phase.as_str() {
                "filtering" if fs.filtered_candidates > 0 => self.status_lines.push(format!(
                    "候选 {} 个，将探测 {} 个（扫描结果 {} 项）",
                    fs.filtered_candidates, fs.files_to_probe, fs.total_in_scan
                )),
                "filtering" => self.status_lines.push(format!(
                    "从 {} 项扫描结果中筛选…",
                    fs.total_in_scan
                )),
                "probing" => self.status_lines.push(format!(
                    "探测 {}/{} · 匹配 {}",
                    fs.files_probed, fs.files_to_probe, fs.match_count
                )),
                "ranking" => self.status_lines.push(format!(
                    "初步匹配 {} 个，排序中…",
                    fs.match_count
                )),
                _ => {}
            }
            if let Some(path) = &fs.current_path {
                self.status_lines.push(path.clone());
            }
        }
    }

    pub fn submit_input(&mut self) -> Result<()> {
        if self.service.is_busy() {
            return Ok(());
        }
        let text = self.input.trim().to_string();
        if text.is_empty() {
            return Ok(());
        }
        self.input.clear();

        let in_confirm = with_session(&self.session_handle(), |s| s.phase == AgentPhase::ConfirmRisk);
        if in_confirm {
            return Ok(());
        }

        self.scroll_chat_to_bottom();
        self.anim_frame = 0;

        let service = Arc::clone(&self.service);
        self.runtime.spawn(async move {
            if let Err(e) = service.submit_message(text).await {
                let session = service.session_handle();
                let mut guard = session.lock().await;
                guard.push_message("system", format!("{e}"));
                drop(guard);
                service.emit_session().await;
            }
        });

        Ok(())
    }

    pub fn handle_confirm_yes(&mut self) -> Result<()> {
        self.scroll_chat_to_bottom();
        let service = Arc::clone(&self.service);
        self.runtime
            .block_on(async { service.confirm_risk(true).await })?;
        self.scroll_chat_to_bottom();
        Ok(())
    }

    pub fn handle_confirm_no(&mut self) {
        let service = Arc::clone(&self.service);
        let _ = self
            .runtime
            .block_on(async { service.confirm_risk(false).await });
    }

    fn session_phase(&self) -> AgentPhase {
        self.session_handle().blocking_lock().phase
    }

    fn session_pending_confirm(&self) -> bool {
        self.session_handle()
            .blocking_lock()
            .pending_confirm
            .is_some()
    }

    pub fn draw(&self, frame: &mut Frame) {
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Min(8),
                Constraint::Length(3),
                Constraint::Length(1),
            ])
            .split(frame.area());

        if self.session_pending_confirm() {
            self.draw_confirm_modal(frame, chunks[0]);
        } else {
            let h_chunks = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Percentage(55), Constraint::Percentage(45)])
                .split(chunks[0]);

            self.draw_chat(frame, h_chunks[0]);
            self.draw_status(frame, h_chunks[1]);
        }

        let (input_body, input_style) = self.input_area_body_and_style();
        let input_block_style = if self.chat_input_disabled() {
            Style::default().fg(Color::DarkGray)
        } else {
            Style::default()
        };
        let input = Paragraph::new(input_body)
            .style(input_style)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(self.input_area_title())
                    .border_style(input_block_style),
            );
        frame.render_widget(input, chunks[1]);

        let help = Paragraph::new(Line::from(vec![
            Span::styled("Esc", Style::default().add_modifier(Modifier::BOLD)),
            Span::raw("/"),
            Span::styled("Ctrl+D", Style::default().add_modifier(Modifier::BOLD)),
            Span::raw(" 退出  "),
            Span::styled("↑↓", Style::default().add_modifier(Modifier::BOLD)),
            Span::raw(" 滚动聊天"),
        ]));
        frame.render_widget(help, chunks[2]);
    }

    fn draw_chat(&self, frame: &mut Frame, area: Rect) {
        let messages = self.session_handle().blocking_lock().messages.clone();
        let chat_block = Block::default().borders(Borders::ALL).title("对话");
        let inner = chat_block.inner(area);
        let panel_width = inner.width;
        let mut lines: Vec<Line<'static>> = Vec::new();
        for msg in &messages {
            if msg.role == "tool_call" {
                lines.push(Self::tool_call_badge_line(msg));
                lines.push(Line::from(""));
                continue;
            }

            super::chat_bubble::push_message_bubble(
                &mut lines,
                msg.role.as_str(),
                msg.content.as_str(),
                panel_width,
            );
        }

        if self.service.is_busy() {
            let spin = self.spinner_frame();
            let (label, color) = match self.running_kind() {
                RunningTaskKind::Llm => (format!("助手正在思考 {spin}"), Color::Yellow),
                RunningTaskKind::Scan => (format!("正在扫描磁盘 {spin}"), Color::Magenta),
                RunningTaskKind::FeatureSearch => (format!("特征检索中 {spin}"), Color::Cyan),
                RunningTaskKind::Recover => (format!("正在恢复文件 {spin}"), Color::Magenta),
                RunningTaskKind::None => (format!("处理中 {spin}"), Color::Yellow),
            };
            super::chat_bubble::push_status_bubble(&mut lines, &label, color, panel_width);
        }

        let scroll_y = self.chat_scroll_offset(lines.len(), inner.height);
        let p = Paragraph::new(lines)
            .block(chat_block)
            .scroll((scroll_y, 0));
        frame.render_widget(p, area);
    }

    fn tool_call_badge_line(msg: &crate::session::ChatLine) -> Line<'static> {
        let raw_name = msg.tool_name.as_deref().unwrap_or("tool");
        let label = tool_display_name(raw_name);
        let badge_name = format!(" {label} ");
        let detail = msg.content.as_str();

        let (status_text, status_color, name_bg) = match msg.tool_ok {
            None => (" … ", Color::Yellow, Color::Rgb(58, 95, 138)),
            Some(true) => (" ✓ ", Color::Green, Color::Rgb(46, 110, 76)),
            Some(false) => (" ✗ ", Color::Red, Color::Rgb(120, 52, 52)),
        };

        Line::from(vec![
            Span::raw("  ".to_string()),
            Span::styled(
                " TOOL ".to_string(),
                Style::default()
                    .fg(Color::White)
                    .bg(Color::Rgb(62, 62, 72))
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                badge_name,
                Style::default()
                    .fg(Color::White)
                    .bg(name_bg)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!(" {raw_name} "),
                Style::default().fg(Color::Rgb(140, 150, 170)),
            ),
            Span::styled(detail.to_string(), Style::default().fg(Color::Gray)),
            Span::styled(
                status_text.to_string(),
                Style::default().fg(status_color).add_modifier(Modifier::BOLD),
            ),
        ])
    }

    fn sector_map_line_to_rich(line: &str) -> Line<'static> {
        if line.chars().count() == MAP_COLS && line.chars().all(|c| matches!(c, '░' | '█' | '▓')) {
            Line::from(
                line.chars()
                    .map(|c| {
                        let style = match c {
                            '█' => Style::default().fg(Color::Green),
                            '▓' => Style::default().fg(Color::Magenta),
                            _ => Style::default().fg(Color::DarkGray),
                        };
                        Span::styled(c.to_string(), style)
                    })
                    .collect::<Vec<_>>(),
            )
        } else {
            Line::from(line.to_string())
        }
    }

    fn draw_status(&self, frame: &mut Frame, area: Rect) {
        let text: Vec<Line> = self
            .status_lines
            .iter()
            .map(|l| Self::sector_map_line_to_rich(l))
            .collect();
        let p = Paragraph::new(text).block(
            Block::default()
                .borders(Borders::ALL)
                .title("状态 / 扇区图"),
        );
        frame.render_widget(p, area);
    }

    fn draw_confirm_modal(&self, frame: &mut Frame, area: Rect) {
        let prompt = match self.session_handle().blocking_lock().pending_confirm.clone() {
            Some(p) => p,
            None => return,
        };

        const DIM_BG: Color = Color::Rgb(28, 28, 36);
        const PANEL_BG: Color = Color::Rgb(40, 44, 52);

        frame.render_widget(Clear, area);
        frame.render_widget(
            Block::default().style(Style::default().bg(DIM_BG)),
            area,
        );

        let confirm_area = centered_rect(62, 42, area);
        frame.render_widget(Clear, confirm_area);

        let yes_style = if self.confirm_selection {
            Style::default()
                .fg(Color::Green)
                .bg(PANEL_BG)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::Gray).bg(PANEL_BG)
        };
        let no_style = if !self.confirm_selection {
            Style::default()
                .fg(Color::Yellow)
                .bg(PANEL_BG)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::Gray).bg(PANEL_BG)
        };
        let panel_style = Style::default().bg(PANEL_BG).fg(Color::White);
        let text = vec![
            Line::from(Span::styled(prompt.title.as_str(), panel_style.add_modifier(Modifier::BOLD))),
            Line::from(""),
            Line::from(Span::styled(prompt.body.as_str(), panel_style)),
            Line::from(""),
            Line::from(vec![
                Span::styled(format!("[{}] ", prompt.yes_label), yes_style),
                Span::styled(format!("[{}]", prompt.no_label), no_style),
            ]),
            Line::from(Span::styled(
                "←/→ 选择  Enter 确认",
                Style::default().fg(Color::DarkGray).bg(PANEL_BG),
            )),
        ];
        let p = Paragraph::new(text)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(Color::Cyan).bg(PANEL_BG))
                    .title("请确认")
                    .title_style(
                        Style::default()
                            .fg(Color::Cyan)
                            .bg(PANEL_BG)
                            .add_modifier(Modifier::BOLD),
                    )
                    .style(Style::default().bg(PANEL_BG)),
            )
            .style(panel_style)
            .wrap(Wrap { trim: true });
        frame.render_widget(p, confirm_area);
    }
}

fn centered_rect(percent_x: u16, percent_y: u16, r: Rect) -> Rect {
    let popup_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(r);
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(popup_layout[1])[1]
}

fn is_quit_key(key: &KeyEvent) -> bool {
    if key.kind == KeyEventKind::Repeat {
        return false;
    }
    matches!(
        key.code,
        KeyCode::Esc | KeyCode::Char('d') if key.modifiers.contains(KeyModifiers::CONTROL)
    )
}

pub fn run_agent_tui(
    output_dir: String,
    carve_threads: usize,
    probe_workers: Option<usize>,
) -> Result<()> {
    let (config, env_report) = LlmConfig::from_env_with_report()?;
    LlmConfig::print_startup_diagnostics(&env_report, &config);
    config
        .validate_for_use()
        .map_err(AgentError::Llm)?;

    let mut terminal = ratatui::init();
    let mut app = AgentApp::new_with_config(config, output_dir, carve_threads, probe_workers)?;
    let mut should_run = true;

    while should_run {
        terminal.draw(|f| app.draw(f))?;

        let poll_ms = if app.service.is_busy() { 80 } else { 120 };
        if event::poll(Duration::from_millis(poll_ms))? {
            if let Event::Key(key) = event::read()? {
                if is_quit_key(&key) {
                    app.quit_requested = true;
                    continue;
                }

                if key.kind != KeyEventKind::Press {
                    continue;
                }

                if app.session_pending_confirm() {
                    match key.code {
                        KeyCode::Left | KeyCode::Char('h') => app.confirm_selection = true,
                        KeyCode::Right | KeyCode::Char('l') => app.confirm_selection = false,
                        KeyCode::Enter => {
                            if app.confirm_selection {
                                if let Err(e) = app.handle_confirm_yes() {
                                    with_session(&app.session_handle(), |s| {
                                        s.push_message("system", format!("无法开始扫描: {e}"));
                                    });
                                }
                            } else {
                                app.handle_confirm_no();
                            }
                        }
                        _ => {}
                    }
                    continue;
                }

                match key.code {
                    KeyCode::Up => {
                        app.stick_to_bottom = false;
                        app.chat_scroll = app.chat_scroll.saturating_sub(1);
                    }
                    KeyCode::Down => {
                        app.stick_to_bottom = false;
                        app.chat_scroll = app.chat_scroll.saturating_add(1);
                    }
                    _ if app.chat_input_disabled() => {}
                    KeyCode::Enter => {
                        if let Err(e) = app.submit_input() {
                            with_session(&app.session_handle(), |s| {
                                s.push_message("system", format!("{e}"));
                            });
                        }
                    }
                    KeyCode::Backspace => {
                        app.input.pop();
                    }
                    KeyCode::Char(c) => {
                        if !key.modifiers.contains(KeyModifiers::CONTROL) {
                            app.input.push(c);
                        }
                    }
                    _ => {}
                }
            }
        }

        if app.quit_requested {
            should_run = false;
        } else if let Ok(cont) = app.tick() {
            should_run = cont;
        }

        if app.session_phase() == AgentPhase::Done && !app.service.is_busy() {
            with_session(&app.session_handle(), |s| {
                if !s.messages.iter().any(|m| m.content.contains("会话已结束")) {
                    s.push_message("assistant", "会话已结束。按 Esc 或 Ctrl+D 退出。");
                }
            });
        }
    }

    ratatui::restore();
    Ok(())
}
