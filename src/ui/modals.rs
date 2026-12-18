use ratatui::{
    Frame,
    layout::{Constraint, Flex, Layout, Position, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Clear, List, ListItem, ListState, Paragraph, Wrap},
};

use super::{ACCENT, BAD, DIM, OK, SEL_BG, WARN, clickable_line, dim, hint_bar, hit, key, key_for, tilde, title};
use crate::{
    app::{AddFlow, AddStep, Click, DetailsFocus, Hits, RemoveChoice},
    fmt,
    fsbrowse::{self, Browser},
};

fn centered(area: Rect, w: u16, h: u16) -> Rect {
    let [v] = Layout::vertical([Constraint::Length(h.min(area.height))]).flex(Flex::Center).areas(area);
    let [r] = Layout::horizontal([Constraint::Length(w.min(area.width))]).flex(Flex::Center).areas(v);
    r
}

fn frame(f: &mut Frame, area: Rect, name: &str, color: Color) -> Rect {
    f.render_widget(Clear, area);
    let b = Block::bordered().border_type(BorderType::Rounded).border_style(Style::new().fg(color)).title(title(name));
    let inner = b.inner(area);
    f.render_widget(b, area);
    // One column of padding inside the border.
    Rect::new(inner.x + 1, inner.y, inner.width.saturating_sub(2), inner.height)
}

fn button(label: &str, focused: bool, color: Color) -> Span<'static> {
    if focused {
        Span::styled(format!("  {label}  "), Style::new().fg(Color::Black).bg(color).add_modifier(Modifier::BOLD))
    } else {
        Span::styled(format!("[ {label} ]"), Style::new().fg(color))
    }
}

/// Last `w` chars of `s`, prefixed with `…` when cut.
fn tail(s: &str, w: usize) -> String {
    let n = s.chars().count();
    if n <= w {
        return s.to_owned();
    }
    let keep = w.saturating_sub(1);
    format!("…{}", s.chars().skip(n - keep).collect::<String>())
}

pub fn help(f: &mut Frame, area: Rect, hits: &Hits) {
    let r = centered(area, 64, 26);
    let inner = frame(f, r, "Keyboard shortcuts", ACCENT);
    let rows: &[(&str, &str)] = &[
        ("Torrents", ""),
        ("↑ ↓  click", "select (click anything on screen to use it)"),
        ("space", "pause / resume"),
        ("a  or paste", "add torrent (drag a .torrent file in to paste its path)"),
        ("o  enter", "open download folder"),
        ("d", "remove (choose keep or delete files)"),
        ("1 2 3 4  tab", "files / peers / speed / info"),
        ("J K  wheel", "scroll files or peers"),
        ("q  ctrl-c", "quit"),
        ("Adding", ""),
        ("type / paste", "magnet link, URL or path"),
        ("↑ ↓ ← →", "browse for a .torrent"),
        ("enter", "next step / start download"),
        ("tab", "move between Save to, Files, buttons"),
        ("c  1-5", "change folder / quick-pick a recent one"),
        ("space  a", "toggle file / all files"),
        ("esc", "back"),
        ("Folder picker", ""),
        ("enter  ←", "open folder / go up"),
        ("s  space", "use the current folder"),
        ("ctrl-h  ~", "hidden folders / home"),
    ];
    let lines: Vec<Line> = rows
        .iter()
        .map(|(k, v)| {
            if v.is_empty() {
                Line::from(Span::styled(k.to_string(), Style::new().fg(WARN).add_modifier(Modifier::BOLD)))
            } else {
                Line::from(vec![Span::styled(format!("  {k:<14}"), Style::new().fg(ACCENT)), Span::raw(v.to_string())])
            }
        })
        .collect();
    let n = lines.len() as u16;
    f.render_widget(Paragraph::new(lines), inner);
    if inner.height > n + 1 {
        let r = Rect::new(inner.x, inner.y + n + 1, inner.width, 1);
        hint_bar(f, r, &[("esc", "close")], hits);
    }
}

pub fn remove(f: &mut Frame, name: &str, choice: RemoveChoice, dir: &str, area: Rect, hits: &Hits) {
    let r = centered(area, 70, 11);
    let inner = frame(f, r, "Remove torrent", if choice == RemoveChoice::Delete { BAD } else { ACCENT });
    let [title_r, _, buttons, _, explain_r, hint] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(1),
        Constraint::Length(1),
    ])
    .areas(inner);
    f.render_widget(Paragraph::new(Span::styled(name.to_owned(), Style::new().add_modifier(Modifier::BOLD))), title_r);
    let b = |c: RemoveChoice, label: &str, color| (button(label, choice == c, color), Some(Click::Remove(c)));
    clickable_line(
        f,
        buttons,
        vec![
            b(RemoveChoice::Keep, "Keep files", ACCENT),
            (Span::raw("  "), None),
            b(RemoveChoice::Delete, "Delete files", BAD),
            (Span::raw("  "), None),
            b(RemoveChoice::Cancel, "Cancel", DIM),
        ],
        hits,
    );
    let explain = match choice {
        RemoveChoice::Keep => Line::from(vec![dim("Removes it from the list. Files stay in "), Span::raw(dir.to_owned())]),
        RemoveChoice::Delete => Line::from(Span::styled("Removes it and deletes the downloaded files. Can't be undone.", Style::new().fg(BAD))),
        RemoveChoice::Cancel => Line::from(dim("Leave everything as it is.")),
    };
    f.render_widget(Paragraph::new(explain).wrap(Wrap { trim: false }), explain_r);
    hint_bar(f, hint, &[("← →", "choose"), ("enter", "confirm"), ("esc", "cancel")], hits);
}

pub fn add(f: &mut Frame, flow: &AddFlow, area: Rect, hits: &Hits) {
    match &flow.step {
        AddStep::Source => add_source(f, flow, area, hits),
        AddStep::Details => add_details(f, flow, area, hits),
        AddStep::PickFolder(b) => pick_folder(f, b, area, hits),
    }
}

fn browser_list(f: &mut Frame, b: &Browser, area: Rect, highlight: bool, hits: &Hits) {
    let w = area.width as usize;
    let items: Vec<ListItem> = b
        .entries
        .iter()
        .map(|e| {
            if e.is_dir {
                ListItem::new(Line::from(vec![
                    Span::styled("▸ ", Style::new().fg(ACCENT)),
                    Span::styled(format!("{}/", e.name), Style::new().fg(ACCENT)),
                ]))
            } else {
                let right = format!("{:>10}  {:>12}", fmt::bytes(e.size), fsbrowse::age(e.modified));
                let name_w = w.saturating_sub(right.chars().count() + 4);
                let name: String = if e.name.chars().count() > name_w {
                    let mut s: String = e.name.chars().take(name_w.saturating_sub(1)).collect();
                    s.push('…');
                    s
                } else {
                    e.name.clone()
                };
                let pad = name_w.saturating_sub(name.chars().count());
                ListItem::new(Line::from(vec![Span::raw("  "), Span::raw(name), Span::raw(" ".repeat(pad + 2)), dim(right)]))
            }
        })
        .collect();
    let list = List::new(items).highlight_style(if highlight {
        Style::new().bg(SEL_BG).add_modifier(Modifier::BOLD)
    } else {
        Style::new()
    });
    let mut st = ListState::default().with_selected(Some(b.selected));
    f.render_stateful_widget(list, area, &mut st);
    // Click selects; clicking the selected entry again opens / chooses it.
    let shown = (area.height as usize).min(b.entries.len().saturating_sub(st.offset()));
    for i in 0..shown {
        hit(hits, Rect::new(area.x, area.y + i as u16, area.width, 1), Click::Entry(st.offset() + i));
    }
}

fn add_source(f: &mut Frame, flow: &AddFlow, area: Rect, hits: &Hits) {
    let r = centered(area, 96, area.height.saturating_sub(4).clamp(12, 34));
    let inner = frame(f, r, "Add torrent · step 1 of 2 · choose source", ACCENT);
    let [intro, input, state, _, path, list, err, hint] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(1),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(inner);

    f.render_widget(Paragraph::new(dim("Paste a magnet link or URL, type a path — or pick a .torrent file below")), intro);
    let w = input.width.saturating_sub(4) as usize;
    let shown = tail(&flow.input, w);
    f.render_widget(
        Paragraph::new(Line::from(vec![key("› "), Span::raw(shown.clone())])).style(Style::new().bg(SEL_BG)),
        input,
    );
    if input.width > 3 {
        let x = input.x + 2 + (shown.chars().count() as u16).min(input.width.saturating_sub(3));
        f.set_cursor_position(Position::new(x, input.y));
    }
    if flow.resolving() {
        f.render_widget(
            Paragraph::new(Span::styled("⟳ reading torrent… (magnet links can take a little while)", Style::new().fg(WARN))),
            state,
        );
    } else if !flow.input.is_empty() {
        let enter = key_for("enter").map(Click::Key);
        clickable_line(
            f,
            state,
            vec![(dim("press "), None), (key("enter"), enter.clone()), (dim(" or "), None), (button("Continue", false, ACCENT), enter)],
            hits,
        );
    }

    let b = &flow.browser;
    f.render_widget(Paragraph::new(Line::from(vec![dim("in "), Span::styled(tilde(&b.cwd), Style::new().fg(WARN))])), path);
    if b.entries.iter().all(|e| e.name == "..") {
        f.render_widget(Paragraph::new(dim("  no .torrent files or folders here — ← goes up")), list);
    } else {
        browser_list(f, b, list, flow.input.is_empty(), hits);
    }
    if let Some(e) = &b.error {
        f.render_widget(Paragraph::new(Span::styled(e.as_str(), Style::new().fg(BAD))), err);
    }
    hint_bar(f, hint, &[("↑↓", "move"), ("enter", "open / choose"), ("←", "up"), ("ctrl-h", "hidden"), ("esc", "cancel")], hits);
}

fn add_details(f: &mut Frame, flow: &AddFlow, area: Rect, hits: &Hits) {
    let Some(p) = &flow.preview else { return };
    let n = p.files.len() as u16;
    let r = centered(area, 96, 16 + n.clamp(1, 12));
    let inner = frame(f, r, "Add torrent · step 2 of 2 · what & where", ACCENT);
    let [name, _, save, quick, space, _, fhead, flist, _, buttons, _, hint] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(inner);

    let total: u64 = p.files.iter().map(|(_, l)| l).sum();
    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(p.name.clone(), Style::new().add_modifier(Modifier::BOLD)),
            dim(format!("  ·  {}  ·  {} file{}", fmt::bytes(total), p.files.len(), if p.files.len() == 1 { "" } else { "s" })),
        ])),
        name,
    );

    // Save to row.
    let focused = flow.focus == DetailsFocus::SaveTo;
    let dir = tilde(&flow.out_dir);
    let dir_w = save.width.saturating_sub(24) as usize;
    let change = key_for("c").map(Click::Key);
    clickable_line(
        f,
        save,
        vec![
            (Span::styled("Save to  ", Style::new().fg(if focused { ACCENT } else { DIM }).add_modifier(Modifier::BOLD)), change.clone()),
            (Span::styled(format!(" {} ", tail(&dir, dir_w)), Style::new().bg(SEL_BG)), change.clone()),
            (Span::raw("  "), None),
            (button("change", focused, ACCENT), change),
        ],
        hits,
    );
    let mut q = vec![(dim("         "), None)];
    for (i, d) in flow.recent.iter().enumerate() {
        let current = *d == flow.out_dir;
        let c = char::from_digit(i as u32 + 1, 10).and_then(|c| key_for(&c.to_string())).map(Click::Key);
        q.push((key(&format!("{}", i + 1)), c.clone()));
        q.push((Span::styled(format!(" {}", tilde(d)), if current { Style::new().fg(OK) } else { Style::new().fg(DIM) }), c));
        q.push((Span::raw("  "), None));
    }
    clickable_line(f, quick, q, hits);
    let need = flow.selected_bytes();
    let space_line = match (flow.free, flow.fits()) {
        (Some(free), Some(true)) => Line::from(vec![
            dim("         "),
            Span::styled(format!("✓ {} free", fmt::bytes(free)), Style::new().fg(OK)),
            dim(format!(" · needs {}", fmt::bytes(need))),
        ]),
        (Some(free), _) => Line::from(vec![
            dim("         "),
            Span::styled(
                format!("⚠ not enough space: needs {}, only {} free", fmt::bytes(need), fmt::bytes(free)),
                Style::new().fg(BAD).add_modifier(Modifier::BOLD),
            ),
        ]),
        _ => Line::from(dim("         free space unknown")),
    };
    f.render_widget(Paragraph::new(space_line), space);

    // Files.
    let ffocus = flow.focus == DetailsFocus::Files;
    let sel = flow.checked.iter().filter(|c| **c).count();
    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled("Files    ", Style::new().fg(if ffocus { ACCENT } else { DIM }).add_modifier(Modifier::BOLD)),
            Span::raw(format!("{sel} of {} selected", p.files.len())),
            dim(format!(" · {}", fmt::bytes(need))),
            dim(if ffocus { "   space toggle · a all" } else { "   tab here to choose files" }),
        ])),
        fhead,
    );
    let name_w = (flist.width as usize).saturating_sub(6 + 12);
    let items: Vec<ListItem> = p
        .files
        .iter()
        .zip(&flow.checked)
        .map(|((name, len), c)| {
            let mark = if *c { Span::styled("  [x] ", Style::new().fg(OK)) } else { dim("  [ ] ") };
            let mut n: String = name.chars().take(name_w).collect();
            if name.chars().count() > name_w && name_w > 1 {
                n.pop();
                n.push('…');
            }
            let pad = name_w.saturating_sub(n.chars().count());
            ListItem::new(Line::from(vec![mark, Span::raw(n), Span::raw(" ".repeat(pad)), dim(format!("{:>12}", fmt::bytes(*len)))]))
        })
        .collect();
    let list = List::new(items).highlight_style(if ffocus { Style::new().bg(SEL_BG).add_modifier(Modifier::BOLD) } else { Style::new() });
    let mut st = ListState::default().with_selected(Some(flow.file_sel));
    f.render_stateful_widget(list, flist, &mut st);
    let shown = (flist.height as usize).min(p.files.len().saturating_sub(st.offset()));
    for i in 0..shown {
        hit(hits, Rect::new(flist.x, flist.y + i as u16, flist.width, 1), Click::File(st.offset() + i));
    }

    let adding = flow.adding;
    clickable_line(
        f,
        buttons,
        vec![
            (dim("         "), None),
            (
                button(if adding { "Starting…" } else { "Start download" }, flow.focus == DetailsFocus::Start, OK),
                Some(Click::Button(DetailsFocus::Start)),
            ),
            (Span::raw("   "), None),
            (button("Start paused", flow.focus == DetailsFocus::StartPaused, ACCENT), Some(Click::Button(DetailsFocus::StartPaused))),
        ],
        hits,
    );
    hint_bar(f, hint, &[("enter", "start"), ("tab ↑↓", "move"), ("c", "change folder"), ("1-5", "quick folder"), ("esc", "back")], hits);
}

fn pick_folder(f: &mut Frame, b: &Browser, area: Rect, hits: &Hits) {
    let r = centered(area, 90, area.height.saturating_sub(4).clamp(12, 32));
    let inner = frame(f, r, "Choose download folder", ACCENT);
    let [path, list, err, use_row, hint] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(inner);
    f.render_widget(Paragraph::new(Line::from(vec![dim("in "), Span::styled(tilde(&b.cwd), Style::new().fg(WARN))])), path);
    browser_list(f, b, list, true, hits);
    if let Some(e) = &b.error {
        f.render_widget(Paragraph::new(Span::styled(e.as_str(), Style::new().fg(BAD))), err);
    }
    let free = fsbrowse::free_space(&b.cwd).map(|v| format!("  {} free", fmt::bytes(v))).unwrap_or_default();
    let suffix = "  (s)";
    let room = (use_row.width as usize).saturating_sub(free.chars().count() + suffix.len() + 10);
    clickable_line(
        f,
        use_row,
        vec![
            (button(&format!("Use {}", tail(&tilde(&b.cwd), room)), true, OK), key_for("s").map(Click::Key)),
            (dim(free), None),
            (dim(suffix), None),
        ],
        hits,
    );
    hint_bar(f, hint, &[("↑↓", "move"), ("enter →", "open"), ("←", "up"), ("s", "use this folder"), ("~", "home"), ("esc", "back")], hits);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tail_cuts_front() {
        assert_eq!(tail("abcdef", 10), "abcdef");
        assert_eq!(tail("abcdef", 4), "…def");
    }
}
