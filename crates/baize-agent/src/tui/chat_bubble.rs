use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;

struct BubbleTheme {
    label: &'static str,
    fg: Color,
    bg: Color,
}

fn theme_for_role(role: &str) -> BubbleTheme {
    match role {
        "user" => BubbleTheme {
            label: "你",
            fg: Color::White,
            bg: Color::Rgb(35, 85, 115),
        },
        "assistant" => BubbleTheme {
            label: "助手",
            fg: Color::White,
            bg: Color::Rgb(42, 72, 52),
        },
        _ => BubbleTheme {
            label: "系统",
            fg: Color::Gray,
            bg: Color::Rgb(48, 48, 56),
        },
    }
}

/// Wrap `text` to at most `width` terminal columns.
pub fn wrap_text(text: &str, width: usize) -> Vec<String> {
    if width == 0 {
        return vec![text.to_string()];
    }
    let mut out = Vec::new();
    for paragraph in text.split('\n') {
        if paragraph.is_empty() {
            out.push(String::new());
            continue;
        }
        let mut line = String::new();
        let mut line_width = 0usize;
        for ch in paragraph.chars() {
            let ch_w = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
            if line_width + ch_w > width && !line.is_empty() {
                out.push(line);
                line = String::new();
                line_width = 0;
            }
            line.push(ch);
            line_width += ch_w;
        }
        out.push(line);
    }
    out
}

/// Solid fill to the right edge (normal spaces are trimmed by ratatui/terminal).
fn fill_span(fill_cols: usize, bg: Color) -> Span<'static> {
    if fill_cols == 0 {
        return Span::raw(String::new());
    }
    Span::styled(
        "█".repeat(fill_cols),
        Style::default().fg(bg).bg(bg),
    )
}

fn full_width_line(text: &str, width: usize, fg: Color, bg: Color) -> Line<'static> {
    let used = UnicodeWidthStr::width(text);
    let fill_cols = width.saturating_sub(used);
    let text_style = Style::default().fg(fg).bg(bg);
    if text.is_empty() {
        return Line::from(fill_span(fill_cols.max(width), bg));
    }
    Line::from(vec![
        Span::styled(text.to_string(), text_style),
        fill_span(fill_cols, bg),
    ])
}

/// Full-width background block per message.
pub fn push_message_bubble(lines: &mut Vec<Line<'static>>, role: &str, content: &str, panel_width: u16) {
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return;
    }

    let theme = theme_for_role(role);
    let width = panel_width.max(1) as usize;
    let text_w = width.saturating_sub(2).max(8);

    lines.push(full_width_line(
        &format!(" {} ", theme.label),
        width,
        theme.fg,
        theme.bg,
    ));

    for row in wrap_text(trimmed, text_w) {
        let line = if row.is_empty() {
            String::new()
        } else {
            format!(" {row}")
        };
        lines.push(full_width_line(&line, width, theme.fg, theme.bg));
    }

    lines.push(Line::from(""));
}

/// Full-width status strip while a task is running.
pub fn push_status_bubble(lines: &mut Vec<Line<'static>>, text: &str, color: Color, panel_width: u16) {
    let theme = theme_for_role("assistant");
    let width = panel_width.max(1) as usize;
    let line = format!(" {text} ");
    let used = UnicodeWidthStr::width(line.as_str());
    lines.push(Line::from(vec![
        Span::styled(
            line,
            Style::default()
                .fg(color)
                .bg(theme.bg)
                .add_modifier(Modifier::ITALIC),
        ),
        fill_span(width.saturating_sub(used), theme.bg),
    ]));
    lines.push(Line::from(""));
}
