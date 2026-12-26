// SPDX-License-Identifier: GPL-3.0-only

use crate::editor;
use crate::port::Global;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use graphite_ui::color::RED_500;
use graphite_ui::{Command, Font, Shape, Theme};
use n0120_hardware::Rect;

const LIMIT: usize = 16 * 1024;
const LINE: usize = 32;
const LINE_LIMIT: usize = 8 * 1024;
const TAB: usize = 4;
pub const TOP: i16 = 22;
pub const WIDTH: i16 = 320;
pub const HEIGHT: i16 = 240 - TOP;
const PADDING: (i16, i16) = (8, 4);
const LIVE_INTERVAL_US: u64 = 50_000;

/// What a console line is: output, a traceback, a note like the banner, or what was entered
/// after the prompt.
#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Output,
    Error,
    Note,
    Input,
}

#[derive(Clone, Copy)]
pub struct Style {
    pub theme: Theme,
    pub font: Font,
}

pub static STYLE: Global<Style> = Global::new(Style {
    theme: graphite_ui::DARK,
    font: Font::Code,
});
/// The console's lines; the last one is unfinished.
static LOG: Global<Vec<(Kind, String)>> = Global::new(Vec::new());
static LAST_LIVE: Global<u64> = Global::new(0);
static CHANGED: Global<bool> = Global::new(false);

pub fn print(text: &str, kind: Kind) {
    CHANGED.with(|changed| *changed = true);
    LOG.with(|log| {
        // Prompts, notes and tracebacks start on a line of their own.
        if log
            .last()
            .is_none_or(|line| kind != Kind::Output && line.0 != kind && !line.1.is_empty())
        {
            log.push((kind, String::new()));
        }
        for (index, part) in text.split('\n').enumerate() {
            if index > 0 {
                log.push((kind, String::new()));
            }
            let line = log.last_mut().unwrap();
            if line.1.is_empty() {
                line.0 = kind;
            }
            for (index, part) in part.split('\t').enumerate() {
                if index > 0 {
                    let column = line.1.chars().count();
                    line.1.extend(core::iter::repeat_n(' ', TAB - column % TAB));
                }
                line.1.extend(part.chars().filter(|&c| c != '\r'));
            }
            // A line printed without end keeps only its last bytes.
            if let Some(cut) = line.1.len().checked_sub(LINE_LIMIT) {
                line.1.drain(..line.1.ceil_char_boundary(cut));
            }
        }
        let mut size: usize = log.iter().map(|line| line.1.len() + LINE).sum();
        let old = log
            .iter()
            .take_while(|line| {
                let full = size > LIMIT;
                size -= line.1.len() + LINE;
                full
            })
            .count();
        log.drain(..old);
    });
}

/// The width of a character and the height of a line.
pub fn metrics(font: Font) -> (i16, i16) {
    let size = graphite_ui::text_size("0", font);
    (size.width, size.height)
}

pub fn rows(style: Style) -> usize {
    ((HEIGHT - 2 * PADDING.1) / metrics(style.font).1).max(1) as usize
}

/// `chars` from `x`, one text command per stretch of a color; spaces join any stretch.
pub fn text(
    chars: &[char],
    colors: &[u16],
    (x, y): (i16, i16),
    font: Font,
    clip: Rect,
    commands: &mut Vec<Command>,
) {
    let width = metrics(font).0;
    let mut start = 0;
    while start < chars.len() {
        if matches!(chars[start], ' ' | '\t') {
            start += 1;
            continue;
        }
        let color = colors[start];
        let end = (start..chars.len())
            .find(|&index| !matches!(chars[index], ' ' | '\t') && colors[index] != color)
            .unwrap_or(chars.len());
        let text: String = chars[start..end]
            .iter()
            .map(|&c| if c == '\t' { ' ' } else { c })
            .collect();
        commands.push(Command {
            rect: Rect {
                x: x + start as i16 * width,
                y,
                ..graphite_ui::text_size(&text, font)
            },
            clip,
            color,
            shape: Shape::Text(text, font),
        });
        start = end;
    }
}

pub fn fill(rect: Rect, clip: Rect, color: u16) -> Command {
    Command {
        rect,
        clip,
        color,
        shape: Shape::Fill {
            radius: 0,
            alpha: 255,
        },
    }
}

/// The console's screen: the log, then `live` (the line being typed and its cursor), `scroll`
/// rows up from the bottom.
pub fn commands(
    live: Option<(Kind, &str, usize)>,
    scroll: &mut usize,
    style: Style,
) -> Vec<Command> {
    let (width, height) = metrics(style.font);
    let columns = ((WIDTH - 2 * PADDING.0) / width).max(1) as usize;
    let shown = rows(style);
    let (mut commands, mut total, mut start) = (Vec::new(), 0, 0);
    let clip = Rect {
        x: 0,
        y: 0,
        width: WIDTH,
        height: HEIGHT,
    };
    let mut cursor = None;
    LOG.with(|log| {
        let finished = log.len() - usize::from(log.last().is_some_and(|line| line.1.is_empty()));
        let mut lines: Vec<(Kind, &str)> = log[..finished]
            .iter()
            .map(|(kind, line)| (*kind, line.as_str()))
            .collect();
        // The prompt starts its own line; what input() reads continues the script's prompt.
        let mut joined = String::new();
        if let Some((kind, text, at)) = live {
            let mut before = 0;
            if kind != Kind::Input
                && finished == log.len()
                && let Some((_, open)) = lines.pop()
            {
                joined.push_str(open);
                before = open.chars().count();
            }
            joined.push_str(text);
            lines.push((kind, &joined));
            let length = joined.chars().count();
            cursor = Some((before + at, length.div_ceil(columns).max(1)));
        }
        let count = |line: &str| line.chars().count().div_ceil(columns).max(1);
        total = lines.iter().map(|line| count(line.1)).sum();
        *scroll = (*scroll).min(total.saturating_sub(shown));
        let end = total - *scroll;
        start = end.saturating_sub(shown);
        // Only what can be seen is laid out: the whole log doesn't fit in memory.
        let mut row = 0;
        for (kind, line) in lines {
            let first = row;
            row += count(line);
            if row <= start || first >= end {
                continue;
            }
            let from = start.saturating_sub(first) * columns;
            let part = (end - first) * columns - from;
            let chars: Vec<char> = line.chars().skip(from).take(part).collect();
            let colors = match kind {
                // The prompt, then the code colored as in the editor.
                Kind::Input => {
                    let code = line.get(4..).unwrap_or("");
                    let tokens = editor::tokens(code, &editor::modules([code]), &mut (0, None));
                    let prompt = line.chars().count() - tokens.len();
                    core::iter::repeat_n(style.theme.accent, prompt)
                        .chain(tokens.into_iter().map(|token| editor::color(token, style)))
                        .skip(from)
                        .take(part)
                        .collect()
                }
                Kind::Error => vec![RED_500; chars.len()],
                Kind::Note => vec![style.theme.secondary; chars.len()],
                Kind::Output => vec![style.theme.text; chars.len()],
            };
            let rows = chars.chunks(columns).zip(colors.chunks(columns));
            for (index, (chars, colors)) in rows.enumerate() {
                let row = first + from / columns + index - start;
                let at = (PADDING.0, PADDING.1 + row as i16 * height);
                text(chars, colors, at, style.font, clip, &mut commands);
            }
        }
    });
    let y = |row: usize| PADDING.1 + (row - start) as i16 * height;
    // The cursor sits on the last line, in the row its position wraps to.
    if let (Some((at, wrapped)), 0) = (cursor, *scroll) {
        let row = (at / columns).min(wrapped - 1);
        if total - wrapped + row >= start {
            let rect = Rect {
                x: PADDING.0 + (at - row * columns) as i16 * width,
                y: y(total - wrapped + row),
                width: 1,
                height,
            };
            commands.push(fill(rect, clip, style.theme.accent));
        }
    }
    if *scroll > 0 {
        let track = HEIGHT - 2 * PADDING.1;
        let length = (track as usize * shown / total).max(8) as i16;
        let rect = Rect {
            x: WIDTH - 4,
            y: PADDING.1 + ((track - length) as usize * start / (total - shown)) as i16,
            width: 2,
            height: length,
        };
        commands.push(fill(rect, clip, style.theme.track));
    }
    commands
}

pub fn draw_direct(mut commands: Vec<Command>, top: i16, height: i16, background: u16) {
    const ROWS: i16 = 16;
    let area = Rect {
        x: 0,
        y: top,
        width: WIDTH,
        height,
    };
    for command in &mut commands {
        command.rect.y += top;
        command.clip = Rect {
            y: command.clip.y + top,
            ..command.clip
        };
    }
    commands.insert(0, fill(area, area, background));
    let mut pixels = vec![0u16; WIDTH as usize * ROWS as usize];
    for y in (top..top + height).step_by(ROWS as usize) {
        let strip = Rect {
            x: 0,
            y,
            width: WIDTH,
            height: ROWS.min(top + height - y),
        };
        let pixels = &mut pixels[..WIDTH as usize * strip.height as usize];
        graphite_ui::draw(&commands, pixels, strip);
        let _ = librecalc_abi::display_push_rect(strip, pixels);
    }
}

/// Draws the console straight to the screen while a script runs, with what input() reads.
pub fn draw_live(input: Option<(&str, usize)>) {
    let style = STYLE.with(|style| *style);
    let live = input.map(|(text, at)| (Kind::Output, text, at));
    draw_direct(
        commands(live, &mut 0, style),
        TOP,
        HEIGHT,
        style.theme.background,
    );
    CHANGED.with(|changed| *changed = false);
    LAST_LIVE.with(|last| *last = librecalc_abi::uptime().unwrap_or(0));
}

pub fn draw_live_throttled() {
    if !CHANGED.with(|changed| *changed) {
        return;
    }
    let now = librecalc_abi::uptime().unwrap_or(0);
    if now.saturating_sub(LAST_LIVE.with(|last| *last)) >= LIVE_INTERVAL_US {
        draw_live(None);
    }
}
