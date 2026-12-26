// SPDX-License-Identifier: GPL-3.0-only

use crate::console::{self, Style, WIDTH};
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use graphite_ui::color::{NEUTRAL_500, RED_500, WHITE, rgb};
use graphite_ui::{Command, Shape};
use n0120_hardware::Rect;

const MARGIN: i16 = 6;
const TOP: i16 = 4;
const INDENT: &str = "    ";
pub const BLANK: [char; 2] = [' ', '\t'];
/// Brackets and quotes with what closes them: typing one adds the other.
const PAIRS: [(char, char); 5] = [('(', ')'), ('[', ']'), ('{', '}'), ('"', '"'), ('\'', '\'')];
const CONTROL: [&str; 21] = [
    "as", "assert", "await", "break", "continue", "del", "elif", "else", "except", "finally",
    "for", "from", "if", "import", "pass", "raise", "return", "try", "while", "with", "yield",
];
const KEYWORDS: [&str; 16] = [
    "False", "None", "True", "and", "async", "class", "cls", "def", "global", "in", "is", "lambda",
    "nonlocal", "not", "or", "self",
];
const TYPES: [&str; 21] = [
    "bool",
    "bytes",
    "complex",
    "dict",
    "enumerate",
    "filter",
    "float",
    "frozenset",
    "int",
    "list",
    "map",
    "object",
    "range",
    "reversed",
    "set",
    "slice",
    "str",
    "super",
    "tuple",
    "type",
    "zip",
];
/// VS Code's Dark+ and Light+ colors for Python, in `Token` order.
const PALETTES: [[u16; 11]; 2] = [
    [
        rgb(0xC586C0),
        rgb(0x569CD6),
        rgb(0xDCDCAA),
        rgb(0x4EC9B0),
        rgb(0x9CDCFE),
        rgb(0xCE9178),
        rgb(0xB5CEA8),
        rgb(0x6A9955),
        rgb(0xFFD700),
        rgb(0xDA70D6),
        rgb(0x179FFF),
    ],
    [
        rgb(0xAF00DB),
        rgb(0x0000FF),
        rgb(0x795E26),
        rgb(0x267F99),
        rgb(0x001080),
        rgb(0xA31515),
        rgb(0x098658),
        rgb(0x008000),
        rgb(0x0431FA),
        rgb(0x319331),
        rgb(0x7B3814),
    ],
];

#[derive(Clone, Copy, PartialEq)]
pub enum Token {
    Control,
    Keyword,
    Function,
    Class,
    Variable,
    String,
    Number,
    Comment,
    Bracket,
    Bracket2,
    Bracket3,
    Unmatched,
    Other,
}

/// Brackets by nesting depth.
const BRACKETS: [Token; 3] = [Token::Bracket, Token::Bracket2, Token::Bracket3];

pub struct Editor {
    lines: Vec<String>,
    row: usize,
    column: usize,
    top: usize,
    left: usize,
    rows: usize,
}

impl Default for Editor {
    fn default() -> Self {
        Self::new("")
    }
}

impl Editor {
    pub fn new(source: &str) -> Self {
        // MicroPython ends a line at any of these.
        let lines = source
            .split("\r\n")
            .flat_map(|part| part.split(['\r', '\n']))
            .map(String::from)
            .collect();
        Self {
            lines,
            row: 0,
            column: 0,
            top: 0,
            left: 0,
            rows: 1,
        }
    }

    /// With the cursor at the end.
    pub fn end(mut self) -> Self {
        self.row = self.lines.len() - 1;
        self.column = self.lines[self.row].len();
        self
    }

    pub fn text(&self) -> String {
        self.lines.join("\n")
    }

    /// The cursor's column, in characters.
    pub fn cursor(&self) -> usize {
        self.lines[self.row][..self.column].chars().count()
    }

    fn line(&mut self) -> &mut String {
        &mut self.lines[self.row]
    }

    pub fn insert(&mut self, text: &str) {
        let (before, next) = (
            self.lines[self.row][..self.column].chars().next_back(),
            self.lines[self.row][self.column..].chars().next(),
        );
        // Typing the closing bracket or quote that is already there steps over it.
        if let Some(next) = next.filter(|&next| {
            text.len() == 1 && text.starts_with(next) && PAIRS.iter().any(|pair| pair.1 == next)
        }) {
            self.column += next.len_utf8();
            return;
        }
        for (index, part) in text.split('\n').enumerate() {
            if index > 0 {
                self.newline();
            }
            let column = self.column;
            self.line().insert_str(column, part);
            self.column += part.len();
        }
        // Like VS Code: only before space or punctuation, and a quote not right after a word.
        if let Some(&(open, close)) = PAIRS.iter().find(|pair| text.ends_with(pair.0))
            && next.is_none_or(|next| next.is_whitespace() || ")]}:,;.".contains(next))
            && (open != close || !before.is_some_and(char::is_alphanumeric))
        {
            let column = self.column;
            self.line().insert(column, close);
        }
    }

    pub fn newline(&mut self) {
        let column = self.column;
        let before = &self.lines[self.row][..column];
        let mut indent: String = before.chars().take_while(|&c| BLANK.contains(&c)).collect();
        if before.trim_end().ends_with(':') {
            indent.push_str(INDENT);
        }
        let rest = self.line().split_off(column);
        self.row += 1;
        self.column = indent.len();
        indent.push_str(rest.trim_start_matches(BLANK));
        self.lines.insert(self.row, indent);
    }

    pub fn backspace(&mut self) {
        let column = self.column;
        let line = &self.lines[self.row];
        // An empty pair goes as a whole.
        if let (Some(open), Some(close)) = (
            line[..column].chars().next_back(),
            line[column..].chars().next(),
        ) && PAIRS.contains(&(open, close))
        {
            self.line()
                .replace_range(column - open.len_utf8()..column + close.len_utf8(), "");
            self.column -= open.len_utf8();
            return;
        }
        if column == 0 {
            if self.row > 0 {
                let line = self.lines.remove(self.row);
                self.row -= 1;
                self.column = self.lines[self.row].len();
                self.line().push_str(&line);
            }
            return;
        }
        let before = &self.lines[self.row][..column];
        let start = if before.bytes().all(|b| b == b' ') {
            column - (column - 1) % INDENT.len() - 1
        } else {
            before
                .char_indices()
                .next_back()
                .map_or(0, |(index, _)| index)
        };
        self.line().replace_range(start..column, "");
        self.column = start;
    }

    pub fn clear_line(&mut self) {
        self.line().clear();
        self.column = 0;
    }

    pub fn left(&mut self) {
        let line = &self.lines[self.row];
        if let Some((index, _)) = line[..self.column].char_indices().next_back() {
            self.column = index;
        } else if self.row > 0 {
            self.row -= 1;
            self.column = self.lines[self.row].len();
        }
    }

    pub fn right(&mut self) {
        let line = &self.lines[self.row];
        if let Some(character) = line[self.column..].chars().next() {
            self.column += character.len_utf8();
        } else if self.row + 1 < self.lines.len() {
            self.row += 1;
            self.column = 0;
        }
    }

    /// One line, or a screen with `page`, up or down; past the first or last line, to its end.
    pub fn vertical(&mut self, down: bool, page: bool) {
        let rows = if page { self.rows } else { 1 };
        let row = match down {
            true => (self.row + rows).min(self.lines.len() - 1),
            false => self.row.saturating_sub(rows),
        };
        if row == self.row {
            self.column = if down { self.lines[row].len() } else { 0 };
            return;
        }
        let column = self.cursor();
        self.row = row;
        let line = &self.lines[row];
        self.column = line
            .char_indices()
            .nth(column)
            .map_or(line.len(), |(index, _)| index);
    }

    /// The indentation of `row`; a blank line takes the smaller one around it, as VS Code's
    /// indent guides do.
    fn indent(&self, row: usize) -> usize {
        let spaces = |line: &String| {
            (!line.trim().is_empty()).then(|| line.len() - line.trim_start_matches(' ').len())
        };
        spaces(&self.lines[row]).unwrap_or_else(|| {
            let before = self.lines[..row].iter().rev().find_map(spaces);
            let after = self.lines[row + 1..].iter().find_map(spaces);
            before.unwrap_or(0).min(after.unwrap_or(0))
        })
    }

    pub fn commands(&mut self, style: Style, height: i16) -> Vec<Command> {
        let (width, line) = console::metrics(style.font);
        self.rows = ((height - 2 * TOP) / line).max(1) as usize;
        self.top = self
            .top
            .min(self.row)
            .max((self.row + 1).saturating_sub(self.rows));
        let digits = (self.lines.len().ilog10() + 1).max(2) as usize;
        let code = MARGIN + (digits as i16 + 1) * width;
        let columns = ((WIDTH - code - MARGIN) / width).max(1) as usize;
        let column = self.cursor();
        self.left = self
            .left
            .min(column)
            .max((column + 1).saturating_sub(columns));

        let modules = modules(self.lines.iter().map(String::as_str));
        let visible = self.top..(self.top + self.rows).min(self.lines.len());
        let mut open = (0, None);
        // Long scripts don't fit in memory with the tokens of every line.
        let mut shown: Vec<(Vec<char>, Vec<Token>)> = Vec::with_capacity(visible.len());
        let sides = [column.wrapping_sub(1), column].map(|at| (self.row, at));
        let mut pairs = [None; 2];
        let mut unclosed: Vec<(u16, u16)> = Vec::new();
        for (row, line) in self.lines.iter().enumerate() {
            let chars: Vec<char> = line.chars().collect();
            let tokens = tokens(line, &modules, &mut open);
            for (at, _) in (tokens.iter().enumerate()).filter(|(_, token)| BRACKETS.contains(token))
            {
                let here = (row, at);
                let ends = if "([{".contains(chars[at]) {
                    unclosed.push((row as u16, at as u16));
                    [here; 2]
                } else {
                    let start = unclosed
                        .pop()
                        .map_or(here, |(row, at)| (row.into(), at.into()));
                    [start, here]
                };
                for (side, pair) in sides.iter().zip(&mut pairs) {
                    if ends.contains(side) {
                        *pair = Some(ends);
                    }
                }
            }
            if visible.contains(&row) {
                shown.push((chars, tokens));
            }
        }
        let pair = pairs[0].or(pairs[1]).filter(|[start, end]| start != end);

        let theme = style.theme;
        let clip = Rect {
            x: 0,
            y: 0,
            width: WIDTH,
            height,
        };
        let y = |row: usize| TOP + (row - self.top) as i16 * line;
        let x = |column: usize| code + (column as i16 - self.left as i16) * width;
        let band = Rect {
            x: 0,
            y: y(self.row),
            width: WIDTH,
            height: line,
        };
        let mut commands = vec![console::fill(band, clip, theme.surface)];
        for row in visible.clone() {
            for level in 0..self.indent(row) / INDENT.len() {
                let guide = Rect {
                    x: x(level * INDENT.len()),
                    y: y(row),
                    width: 1,
                    height: line,
                };
                if guide.x >= code {
                    commands.push(console::fill(guide, clip, theme.track));
                }
            }
            let number: Vec<char> = format!("{:>digits$}", row + 1).chars().collect();
            let color = if row == self.row {
                theme.text
            } else {
                NEUTRAL_500
            };
            let colors = vec![color; number.len()];
            console::text(
                &number,
                &colors,
                (MARGIN, y(row)),
                style.font,
                clip,
                &mut commands,
            );
        }
        for (row, at) in pair.into_iter().flatten() {
            if visible.contains(&row) && at >= self.left && at < self.left + columns {
                commands.push(Command {
                    rect: Rect {
                        x: x(at),
                        y: y(row),
                        width,
                        height: line,
                    },
                    clip,
                    color: theme.secondary,
                    shape: Shape::Outline {
                        radius: 2,
                        alpha: 160,
                    },
                });
            }
        }
        let code_clip = Rect {
            x: code,
            width: WIDTH - code,
            ..clip
        };
        for (row, (chars, tokens)) in visible.zip(&shown) {
            let length = chars.len();
            let part = self.left.min(length)..(self.left + columns + 1).min(length);
            let colors: Vec<u16> = tokens[part.clone()]
                .iter()
                .map(|&token| color(token, style))
                .collect();
            let at = (code, y(row));
            console::text(
                &chars[part],
                &colors,
                at,
                style.font,
                code_clip,
                &mut commands,
            );
        }
        let caret = Rect {
            x: x(column) - 1,
            y: y(self.row),
            width: 1,
            height: line,
        };
        commands.push(console::fill(caret, clip, theme.accent));
        commands
    }
}

pub fn color(token: Token, style: Style) -> u16 {
    match token {
        Token::Unmatched => RED_500,
        Token::Other => style.theme.text,
        token => PALETTES[usize::from(style.theme.background == WHITE)][token as usize],
    }
}

/// The names that `import` and `from` lines bring in, colored as modules.
pub fn modules<'a>(lines: impl IntoIterator<Item = &'a str>) -> Vec<&'a str> {
    let mut names = Vec::new();
    for line in lines {
        let line = line.trim_start();
        let imported = match line.strip_prefix("from ") {
            Some(rest) => rest.split(" import").next(),
            None => line.strip_prefix("import "),
        };
        let words = imported
            .into_iter()
            .flat_map(|imported| imported.split(|c: char| !(c.is_alphanumeric() || c == '_')));
        names.extend(words.filter(|name| !name.is_empty() && *name != "as"));
    }
    names
}

/// One token per character of `line`. `open` carries what crosses lines: the bracket depth and
/// the quote of an unfinished triple-quoted string.
pub fn tokens(line: &str, modules: &[&str], open: &mut (usize, Option<char>)) -> Vec<Token> {
    let chars: Vec<char> = line.chars().collect();
    let mut tokens = Vec::with_capacity(chars.len());
    let mut previous = String::new();
    let word = |rest: &[char]| {
        rest.iter()
            .position(|&c| !(c.is_alphanumeric() || c == '_'))
            .unwrap_or(rest.len())
    };
    while tokens.len() < chars.len() {
        let rest = &chars[tokens.len()..];
        let (length, token) = if let Some(quote) = open.1 {
            match rest.windows(3).position(|three| three == [quote; 3]) {
                Some(end) => {
                    open.1 = None;
                    (end + 3, Token::String)
                }
                None => (rest.len(), Token::String),
            }
        } else {
            match rest[0] {
                '#' => (rest.len(), Token::Comment),
                '"' | '\'' => (string(rest, open), Token::String),
                '0'..='9' => {
                    let end = rest
                        .iter()
                        .position(|&c| !(c.is_alphanumeric() || "._".contains(c)));
                    (end.unwrap_or(rest.len()), Token::Number)
                }
                '(' | '[' | '{' => {
                    open.0 += 1;
                    (1, BRACKETS[(open.0 - 1) % 3])
                }
                ')' | ']' | '}' => match open.0.checked_sub(1) {
                    Some(depth) => {
                        open.0 = depth;
                        (1, BRACKETS[depth % 3])
                    }
                    None => (1, Token::Unmatched),
                },
                '@' => (1 + word(&rest[1..]), Token::Function),
                c if c.is_alphabetic() || c == '_' => {
                    let length = word(rest);
                    let name: String = rest[..length].iter().collect();
                    let next = rest[length..].iter().find(|&&c| c != ' ');
                    let prefix = matches!(rest.get(length), Some('"' | '\''))
                        && ["r", "b", "f", "u", "rb", "br", "fr", "rf"]
                            .contains(&name.to_lowercase().as_str());
                    let token = if prefix || KEYWORDS.contains(&name.as_str()) {
                        Token::Keyword
                    } else if CONTROL.contains(&name.as_str()) {
                        Token::Control
                    } else if previous == "def" {
                        Token::Function
                    } else if previous == "class"
                        || modules.contains(&name.as_str())
                        || TYPES.contains(&name.as_str())
                        || name.starts_with(char::is_uppercase) && name.contains(char::is_lowercase)
                    {
                        Token::Class
                    } else if next == Some(&'(') {
                        Token::Function
                    } else {
                        Token::Variable
                    };
                    previous = name;
                    (length, token)
                }
                _ => (1, Token::Other),
            }
        };
        tokens.extend(core::iter::repeat_n(token, length));
    }
    tokens
}

/// The length of the string that starts `rest`: to its closing quote or the end of the line,
/// where a triple-quoted one stays open.
fn string(rest: &[char], open: &mut (usize, Option<char>)) -> usize {
    let quote = rest[0];
    if rest.starts_with(&[quote; 3]) {
        return match rest[3..].windows(3).position(|three| three == [quote; 3]) {
            Some(end) => end + 6,
            None => {
                open.1 = Some(quote);
                rest.len()
            }
        };
    }
    let mut end = 1;
    while end < rest.len() && rest[end] != quote {
        end += if rest[end] == '\\' { 2 } else { 1 };
    }
    (end + 1).min(rest.len())
}
