// SPDX-License-Identifier: GPL-3.0-only

use crate::{Command, Font, Shape, Ui, enlarge, text_size};
use alloc::{string::String, vec, vec::Vec};
use core::iter::Peekable;
use core::ops::Range;
use librecalc_shared::shared;
use n0120_hardware::Rect;
use n0120_hardware::keyboard::Key;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Fraction,
    Power,
    Sqrt,
    Root,
    Abs,
    Paren(bool),
}

#[derive(Clone)]
pub enum Item {
    Char(char),
    Node(Kind, Vec<Row>),
}

pub type Row = Vec<Item>;

/// How deeply boxes may nest, so that laying them out fits in an app's stack.
const MAX_DEPTH: usize = 32;

fn depth(row: &[Item]) -> usize {
    row.iter()
        .map(|item| match item {
            Item::Node(_, boxes) => 1 + boxes.iter().map(|row| depth(row)).max().unwrap_or(0),
            Item::Char(_) => 0,
        })
        .max()
        .unwrap_or(0)
}

#[derive(Default)]
pub struct Editor {
    pub root: Row,
    path: Vec<(usize, usize)>,
    pos: usize,
    /// Where the selection started, as a character offset in `text()`.
    anchor: Option<usize>,
}

fn syntax(kind: Kind, wrap: bool) -> (&'static str, &'static str, &'static str) {
    match kind {
        Kind::Fraction if wrap => ("((", ")/(", "))"),
        Kind::Fraction => ("(", ")/(", ")"),
        Kind::Power => ("^(", "", ")"),
        Kind::Sqrt => ("√(", "", ")"),
        Kind::Root => ("root(", ",", ")"),
        Kind::Abs => ("abs(", "", ")"),
        Kind::Paren(_) => ("(", "", ")"),
    }
}

fn next_wraps(row: &[Item], index: usize) -> bool {
    matches!(row.get(index + 1), Some(Item::Node(Kind::Power, _) | Item::Char('!')))
}

fn item_len(row: &[Item], index: usize) -> usize {
    match &row[index] {
        Item::Char(_) => 1,
        Item::Node(kind, boxes) => {
            let (open, between, close) = syntax(*kind, *kind == Kind::Fraction && next_wraps(row, index));
            let mut length = open.chars().count() + close.chars().count();
            for (slot, box_row) in boxes.iter().enumerate() {
                if slot > 0 {
                    length += between.chars().count();
                }
                length += written_len(box_row);
            }
            length
        }
    }
}

fn written_len(row: &[Item]) -> usize {
    (0..row.len()).map(|index| item_len(row, index)).sum()
}

fn overlaps(selection: Option<(usize, usize)>, start: usize, end: usize) -> bool {
    selection.is_some_and(|(from, to)| from < end && start < to)
}

fn offset_at(row: &[Item], path: &[(usize, usize)], pos: usize) -> usize {
    let mut offset = 0;
    for (index, item) in row.iter().enumerate() {
        if path.is_empty() && pos == index {
            return offset;
        }
        if let Some(&(item_index, slot)) = path.first()
            && item_index == index
            && let Item::Node(kind, boxes) = item
        {
            let (open, between, _) = syntax(*kind, *kind == Kind::Fraction && next_wraps(row, index));
            let mut inner = offset + open.chars().count();
            for (box_index, box_row) in boxes.iter().enumerate() {
                if box_index > 0 {
                    inner += between.chars().count();
                }
                if box_index == slot {
                    return inner + offset_at(box_row, &path[1..], pos);
                }
                inner += written_len(box_row);
            }
        }
        offset += item_len(row, index);
    }
    offset
}

/// Puts the cursor at the first position of the row text at character `target`.
fn locate(row: &[Item], target: usize, path: &mut Vec<(usize, usize)>) -> usize {
    let mut offset = 0;
    for index in 0..row.len() {
        if target <= offset {
            return index;
        }
        let item = &row[index];
        match item {
            Item::Char(_) => {
                offset += 1;
                if target <= offset {
                    return index + 1;
                }
            }
            Item::Node(kind, boxes) => {
                let (open, between, _) = syntax(*kind, *kind == Kind::Fraction && next_wraps(row, index));
                let start = offset + open.chars().count();
                if target <= start {
                    path.push((index, 0));
                    return locate(&boxes[0], 0, path);
                }
                let mut inner = start;
                for (slot, box_row) in boxes.iter().enumerate() {
                    if slot > 0 {
                        inner += between.chars().count();
                    }
                    let length = written_len(box_row);
                    if target <= inner + length {
                        path.push((index, slot));
                        return locate(box_row, target.saturating_sub(inner).min(length), path);
                    }
                    inner += length;
                }
                offset += item_len(row, index);
                if target <= offset {
                    return index + 1;
                }
            }
        }
    }
    row.len()
}

fn at<'a>(mut row: &'a mut Row, path: &[(usize, usize)]) -> &'a mut Row {
    for &(item, slot) in path {
        let Item::Node(_, boxes) = &mut row[item] else {
            unreachable!()
        };
        row = &mut boxes[slot];
    }
    row
}

/// Where the operand that ends `row[..pos]` starts: it stops at operators and commas.
fn operand_start(row: &[Item], pos: usize) -> usize {
    let char_at = |index: usize| match row.get(index) {
        Some(Item::Char(c)) => *c,
        _ => ' ',
    };
    let mut closed = 0;
    for index in (0..pos).rev() {
        match char_at(index) {
            ']' => closed += 1,
            '[' if closed > 0 => closed -= 1,
            // The sign of an exponent: 1ᴇ-5.
            '+' | '-'
                if char_at(index.wrapping_sub(1)) == 'ᴇ'
                    || char_at(index.wrapping_sub(1)) == 'E'
                        && char_at(index.wrapping_sub(2)).is_ascii_digit() => {}
            c if closed == 0 && "+-*×·=,;:<>[".contains(c) => return index + 1,
            _ => {}
        }
    }
    0
}

fn whole(row: &[Item], offset: usize, range: Range<usize>) -> Range<usize> {
    let mut out = range.clone();
    let mut start = offset;
    for (index, item) in row.iter().enumerate() {
        let end = start + item_len(row, index);
        if let Item::Node(kind, boxes) = item
            && range.start < end
            && start < range.end
        {
            let wrap = *kind == Kind::Fraction && next_wraps(row, index);
            let (open, between, _) = syntax(*kind, wrap);
            let mut inner = start + open.chars().count();
            for slot in boxes {
                let length = written_len(slot);
                if inner <= range.start && range.end <= inner + length {
                    return whole(slot, inner, range);
                }
                inner += length + between.chars().count();
            }
            out = out.start.min(start)..out.end.max(end);
        }
        start = end;
    }
    out
}

impl Editor {
    /// Leaves vertical keys to the surrounding UI when the expression has no destination.
    #[shared("librecalc_editor_keys", Editor)]
    pub fn keys(&mut self, ui: &mut Ui) -> bool {
        let shift = ui.held(Key::ShiftOn);
        if ui.take_copy() {
            crate::shared::copy(&self.copy_text());
        } else if ui.take_cut() {
            if let Some(text) = self.cut() {
                crate::shared::copy(&text);
            }
        } else if let Some(text) = ui.take_paste() {
            self.paste(&text);
        } else if !self.leaves(ui, false, shift) && ui.take(Key::Left) {
            self.step_horizontal(false, shift);
        } else if !self.leaves(ui, true, shift) && ui.take(Key::Right) {
            self.step_horizontal(true, shift);
        } else if ui.pressed(Key::Up) && self.step_vertical(true, shift) {
            ui.take(Key::Up);
        } else if ui.pressed(Key::Down) && self.step_vertical(false, shift) {
            ui.take(Key::Down);
        } else if !ui.held(Key::AlphaOn) && ui.take(Key::Backspace) {
            if !self.delete_selection() {
                if shift {
                    *self = Self::default();
                } else {
                    self.backspace();
                }
            }
        } else {
            return false;
        }
        true
    }

    fn leaves(&self, ui: &Ui, right: bool, shift: bool) -> bool {
        let end = if right { self.root.len() } else { 0 };
        self.path.is_empty()
            && self.pos == end
            && self.anchor.is_none()
            && !shift
            && ui.repeats() == 0
            && ui.has_beside(right)
    }

    fn offset(&self) -> usize {
        offset_at(&self.root, &self.path, self.pos)
    }

    /// The selected part of `text()`, in reading order.
    pub fn selection(&self) -> Option<Range<usize>> {
        let anchor = self.anchor?;
        let cursor = self.offset();
        (anchor != cursor).then(|| whole(&self.root, 0, anchor.min(cursor)..anchor.max(cursor)))
    }

    pub fn selected_text(&self) -> Option<String> {
        let range = self.selection()?;
        Some(
            self.text()
                .chars()
                .skip(range.start)
                .take(range.end - range.start)
                .collect(),
        )
    }

    /// The selected text, or the whole expression when nothing is selected.
    pub fn copy_text(&self) -> String {
        self.selected_text().unwrap_or_else(|| self.text())
    }

    fn set_offset(&mut self, target: usize) {
        let mut path = Vec::new();
        self.pos = locate(&self.root, target, &mut path);
        self.path = path;
    }

    pub fn delete_selection(&mut self) -> bool {
        let Some(range) = self.selection() else {
            return false;
        };
        let chars: Vec<char> = self.text().chars().collect();
        let text: String = chars[..range.start]
            .iter()
            .chain(&chars[range.end..])
            .collect();
        let mut next = Self::from(&text);
        next.set_offset(range.start.min(text.chars().count()));
        *self = next;
        true
    }

    pub fn cut(&mut self) -> Option<String> {
        let text = self.selected_text()?;
        self.delete_selection();
        Some(text)
    }

    fn finish_step(&mut self, before: usize, shift: bool) {
        if shift {
            self.anchor.get_or_insert(before);
            if self.anchor == Some(self.offset()) {
                self.anchor = None;
            }
        } else {
            self.anchor = None;
        }
    }

    fn step_horizontal(&mut self, right: bool, shift: bool) {
        let before = self.offset();
        self.horizontal(right);
        self.finish_step(before, shift);
    }

    fn step_vertical(&mut self, up: bool, shift: bool) -> bool {
        let before = self.offset();
        if !self.vertical(up) {
            return false;
        }
        self.finish_step(before, shift);
        true
    }

    pub fn from(text: &str) -> Self {
        let root = parse(text);
        Self {
            pos: root.len(),
            root,
            path: Vec::new(),
            anchor: None,
        }
    }

    #[shared("librecalc_editor_text", Editor)]
    pub fn text(&self) -> String {
        let mut out = String::new();
        write(&self.root, &mut out);
        out
    }

    #[shared("librecalc_editor_before", Editor)]
    pub fn before(&mut self) -> Option<char> {
        let pos = self.pos.checked_sub(1)?;
        match at(&mut self.root, &self.path)[pos] {
            Item::Char(c) => Some(c),
            Item::Node(..) => None,
        }
    }

    fn kind(&mut self, depth: usize) -> Kind {
        let (item, _) = self.path[depth];
        match at(&mut self.root, &self.path[..depth])[item] {
            Item::Node(kind, _) => kind,
            Item::Char(_) => unreachable!(),
        }
    }

    fn enter(&mut self, item: usize, slot: usize, end: bool) {
        self.path.push((item, slot));
        self.pos = if end {
            at(&mut self.root, &self.path).len()
        } else {
            0
        };
    }

    /// Inserts an empty `kind` and puts the cursor in its box `slot`.
    #[shared("librecalc_editor_node", Editor)]
    pub fn node(&mut self, kind: Kind, slot: usize) {
        if self.path.len() >= MAX_DEPTH {
            return;
        }
        let boxes = if matches!(kind, Kind::Fraction | Kind::Root) {
            2
        } else {
            1
        };
        let pos = self.pos;
        at(&mut self.root, &self.path).insert(pos, Item::Node(kind, vec![Row::new(); boxes]));
        self.enter(pos, slot, false);
    }

    fn fits(&self, text: &str) -> bool {
        let selected = self.selected_text().map_or(0, |text| text.len());
        self.text().len() - selected + text.len() <= 160
    }

    /// Types `text` at the cursor, unless the expression would get longer than 160 characters.
    #[shared("librecalc_editor_type_str", Editor)]
    pub fn type_str(&mut self, text: &str) {
        if !self.fits(text) {
            return;
        }
        self.delete_selection();
        if text == "root(" {
            self.node(Kind::Root, 0);
            return;
        }
        for c in text.chars() {
            let pos = self.pos;
            let row = at(&mut self.root, &self.path);
            match c {
                '/' if self.path.len() >= MAX_DEPTH => {}
                '/' => {
                    // The operand before the cursor becomes the numerator.
                    let start = operand_start(row, pos);
                    let numerator: Row = row.drain(start..pos).collect();
                    let slot = usize::from(!numerator.is_empty());
                    row.insert(
                        start,
                        Item::Node(Kind::Fraction, vec![numerator, Row::new()]),
                    );
                    self.enter(start, slot, false);
                }
                '^' => self.node(Kind::Power, 0),
                '√' => self.node(Kind::Sqrt, 0),
                '|' => self.node(Kind::Abs, 0),
                '(' => self.node(Kind::Paren(false), 0),
                ')' => {
                    let Some(depth) = (0..self.path.len())
                        .rev()
                        .find(|&depth| matches!(self.kind(depth), Kind::Paren(_)))
                    else {
                        continue;
                    };
                    let (item, _) = self.path[depth];
                    self.path.truncate(depth);
                    if let Item::Node(kind, _) = &mut at(&mut self.root, &self.path)[item] {
                        *kind = Kind::Paren(true);
                    }
                    self.pos = item + 1;
                }
                c => {
                    row.insert(pos, Item::Char(c));
                    self.pos += 1;
                }
            }
        }
        if text == "^2" {
            self.horizontal(true);
        }
    }

    #[shared("librecalc_editor_paste", Editor)]
    pub fn paste(&mut self, text: &str) {
        if !self.fits(text) {
            return;
        }
        let parens = text.chars().scan(0usize, |open, c| {
            match c {
                '(' => *open += 1,
                ')' => *open = open.saturating_sub(1),
                _ => {}
            }
            Some(*open)
        });
        if parens.max().unwrap_or(0) > MAX_DEPTH {
            return;
        }
        let items = parse(text);
        if self.path.len() + depth(&items) > MAX_DEPTH {
            return;
        }
        self.delete_selection();
        let (pos, count) = (self.pos, items.len());
        at(&mut self.root, &self.path).splice(pos..pos, items);
        self.pos += count;
    }

    #[shared("librecalc_editor_horizontal", Editor)]
    pub fn horizontal(&mut self, right: bool) {
        let pos = if right {
            self.pos
        } else {
            self.pos.wrapping_sub(1)
        };
        match at(&mut self.root, &self.path).get(pos) {
            Some(Item::Node(_, boxes)) => {
                let slot = if right { 0 } else { boxes.len() - 1 };
                self.enter(pos, slot, !right);
            }
            Some(Item::Char(_)) => self.pos = pos + usize::from(right),
            None => {
                let Some((item, slot)) = self.path.pop() else {
                    return;
                };
                let Item::Node(_, boxes) = &at(&mut self.root, &self.path)[item] else {
                    unreachable!()
                };
                let next = slot.wrapping_add_signed(if right { 1 } else { -1 });
                if next < boxes.len() {
                    self.enter(item, next, !right);
                } else {
                    self.pos = item + usize::from(right);
                }
            }
        }
    }

    #[shared("librecalc_editor_home", Editor)]
    pub fn home(&mut self, end: bool) {
        self.path.clear();
        self.pos = if end { self.root.len() } else { 0 };
    }

    /// Up or down inside the expression; false when there is nowhere to go.
    #[shared("librecalc_editor_vertical", Editor)]
    pub fn vertical(&mut self, up: bool) -> bool {
        for depth in (0..self.path.len()).rev() {
            let (item, slot) = self.path[depth];
            let to = match (self.kind(depth), slot, up) {
                (Kind::Fraction | Kind::Root, 1, true) => 0,
                (Kind::Fraction | Kind::Root, 0, false) => 1,
                (Kind::Power, 0, false) => {
                    self.path.truncate(depth);
                    self.pos = item + 1;
                    return true;
                }
                _ => continue,
            };
            let end = self.pos > 0;
            self.path.truncate(depth);
            self.enter(item, to, end);
            return true;
        }
        // Up from beside an exponent goes into it.
        let pos = self.pos;
        let row = at(&mut self.root, &self.path);
        let power = [pos, pos.wrapping_sub(1)]
            .into_iter()
            .find(|&index| matches!(row.get(index), Some(Item::Node(Kind::Power, _))));
        match power {
            Some(index) if up => {
                self.enter(index, 0, index < pos);
                true
            }
            _ => false,
        }
    }

    #[shared("librecalc_editor_backspace", Editor)]
    pub fn backspace(&mut self) {
        if self.delete_selection() {
            return;
        }
        let pos = self.pos;
        let row = at(&mut self.root, &self.path);
        if pos > 0 {
            // Goes into a structure that holds something, removes anything else.
            if matches!(&row[pos - 1], Item::Node(_, boxes) if boxes.iter().any(|b| !b.is_empty()))
            {
                self.horizontal(false);
            } else {
                row.remove(pos - 1);
                self.pos -= 1;
            }
            return;
        }
        // At the start of a box: the structure goes, its content stays.
        let Some((item, slot)) = self.path.pop() else {
            return;
        };
        let row = at(&mut self.root, &self.path);
        let Item::Node(_, boxes) = row.remove(item) else {
            unreachable!()
        };
        self.pos = item + boxes[..slot].iter().map(Vec::len).sum::<usize>();
        row.splice(item..item, boxes.into_iter().flatten());
    }

    pub fn draw(&self, style: &Style) -> Drawing {
        draw_selected(
            &self.root,
            Some((&self.path, self.pos)),
            style,
            self.selection().map(|range| (range.start, range.end)),
        )
    }
}

fn write(row: &[Item], out: &mut String) {
    for (index, item) in row.iter().enumerate() {
        let (kind, boxes) = match item {
            Item::Char(c) => {
                out.push(*c);
                continue;
            }
            Item::Node(kind, boxes) => (*kind, boxes),
        };
        let wrap = kind == Kind::Fraction
            && matches!(
                row.get(index + 1),
                Some(Item::Node(Kind::Power, _) | Item::Char('!'))
            );
        let (open, between) = match kind {
            Kind::Fraction => ("(", ")/("),
            Kind::Power => ("^(", ""),
            Kind::Sqrt => ("√(", ""),
            Kind::Root => ("root(", ","),
            Kind::Abs => ("abs(", ""),
            Kind::Paren(_) => ("(", ""),
        };
        out.push_str(if wrap { "((" } else { open });
        for (slot, row) in boxes.iter().enumerate() {
            if slot > 0 {
                out.push_str(between);
            }
            write(row, out);
        }
        out.push_str(if wrap { "))" } else { ")" });
    }
}

/// Reads the math library's and Eigenmath's text (`1/2·√3`, `x^(2)`, `root(3,x)`...) into a row.
#[shared("librecalc_editor_parse")]
pub fn parse(text: &str) -> Row {
    fn group(chars: &mut impl Iterator<Item = char>) -> Row {
        let mut items = core::iter::from_fn(|| match chars.find(|&c| c != ' ')? {
            '(' => Some(Item::Node(Kind::Paren(true), vec![group(chars)])),
            ')' => None,
            c => Some(Item::Char(c)),
        })
        // An incomplete operand must not resume reading past this group's closing parenthesis.
        .fuse()
        .peekable();
        let mut out = Row::new();
        while let Some(item) = items.next() {
            match item {
                Item::Char('/') => {
                    let start = operand_start(&out, out.len());
                    let mut numerator = out.split_off(start);
                    if let [Item::Node(Kind::Paren(_), boxes)] = numerator.as_mut_slice() {
                        numerator = core::mem::take(&mut boxes[0]);
                    }
                    out.push(Item::Node(
                        Kind::Fraction,
                        vec![numerator, atom(&mut items)],
                    ));
                }
                Item::Char('^') => out.push(Item::Node(Kind::Power, vec![atom(&mut items)])),
                Item::Char('√') => out.push(Item::Node(Kind::Sqrt, vec![radicand(&mut items)])),
                Item::Node(Kind::Paren(_), mut boxes) => {
                    let name = ["sqrt", "abs", "root"].into_iter().find(|name| {
                        let start = out.len().wrapping_sub(name.len());
                        out.get(start..).is_some_and(|end| {
                            end.iter().zip(name.chars()).all(|(item, c)| matches!(item, Item::Char(d) if *d == c))
                        }) && !matches!(out.get(start.wrapping_sub(1)), Some(Item::Char(c)) if c.is_alphabetic())
                    });
                    let Some(name) = name else {
                        out.push(Item::Node(Kind::Paren(true), boxes));
                        continue;
                    };
                    out.truncate(out.len() - name.len());
                    out.push(match name {
                        "sqrt" => Item::Node(Kind::Sqrt, boxes),
                        "abs" => Item::Node(Kind::Abs, boxes),
                        _ => {
                            let mut index = boxes.remove(0);
                            let comma = index
                                .iter()
                                .position(|item| matches!(item, Item::Char(',')));
                            let radicand = comma.map_or(Row::new(), |comma| {
                                let radicand = index.split_off(comma + 1);
                                index.pop();
                                radicand
                            });
                            Item::Node(Kind::Root, vec![index, radicand])
                        }
                    });
                }
                item => out.push(item),
            }
        }
        out
    }
    let mut chars = text.chars();
    let mut row = group(&mut chars);
    // A `)` without its `(` ends the group: skip it, as typing it does, and read on.
    while !chars.as_str().is_empty() {
        row.extend(group(&mut chars));
    }
    row
}

fn radicand(items: &mut Peekable<impl Iterator<Item = Item>>) -> Row {
    match items.next_if(|item| matches!(item, Item::Node(Kind::Paren(_), _))) {
        Some(Item::Node(_, mut boxes)) => boxes.remove(0),
        _ => atom(items),
    }
}

/// The operand after `/`, `^` or `√`: `-`, then a number, a name with its arguments, a box or
/// `(...)`, with its exponents and `!`.
fn atom(items: &mut Peekable<impl Iterator<Item = Item>>) -> Row {
    let mut out = Row::new();
    if matches!(items.peek(), Some(Item::Char('-'))) {
        out.extend(items.next());
    }
    match items.next() {
        Some(Item::Node(Kind::Paren(_), mut boxes)) if out.is_empty() => {
            let raised = matches!(items.peek(), Some(Item::Char('^' | '!')));
            let simple = |row: &Row| {
                row.iter()
                    .all(|item| matches!(item, Item::Char(c) if c.is_alphanumeric() || *c == '.'))
            };
            if raised && !simple(&boxes[0]) {
                out.push(Item::Node(Kind::Paren(true), boxes));
            } else {
                out = boxes.remove(0);
            }
        }
        Some(Item::Char('√')) => out.push(Item::Node(Kind::Sqrt, vec![radicand(items)])),
        Some(Item::Char(c)) if c.is_alphanumeric() || c == '.' => {
            let digits = c.is_ascii_digit() || c == '.';
            out.push(Item::Char(c));
            while let Some(Item::Char(c)) = items.peek() {
                let more = if digits {
                    c.is_ascii_digit() || *c == '.'
                } else {
                    c.is_alphanumeric()
                };
                if !more {
                    break;
                }
                out.extend(items.next());
            }
            if !digits && matches!(items.peek(), Some(Item::Node(Kind::Paren(_), _))) {
                out.extend(items.next());
            }
        }
        item => out.extend(item),
    }
    loop {
        match items.peek() {
            Some(Item::Char('^')) => {
                items.next();
                out.push(Item::Node(Kind::Power, vec![atom(items)]));
            }
            Some(Item::Char('!')) => out.extend(items.next()),
            _ => return out,
        }
    }
}

pub struct Style {
    pub text: u16,
    pub faint: u16,
    pub accent: u16,
    /// `*` is × in the input and `·`, or nothing as in `2x`, in results.
    pub input: bool,
}

/// Shapes from the top left corner, the space they take, and the cursor's x.
pub struct Drawing {
    pub width: i16,
    pub height: i16,
    pub shapes: Vec<Command>,
    pub caret: i16,
}

#[shared("librecalc_editor_draw")]
pub fn draw(row: &[Item], cursor: Option<(&[(usize, usize)], usize)>, style: &Style) -> Drawing {
    draw_selected(row, cursor, style, None)
}

fn draw_selected(
    row: &[Item],
    cursor: Option<(&[(usize, usize)], usize)>,
    style: &Style,
    selection: Option<(usize, usize)>,
) -> Drawing {
    let laid = lay(row, enlarge(Font::Body), cursor, style, false, selection, 0);
    let (width, height, caret) = (
        laid.width + 1,
        laid.above + laid.below,
        laid.caret.unwrap_or(0),
    );
    Drawing {
        width,
        height,
        shapes: moved(laid.shapes, 0, laid.above).collect(),
        caret,
    }
}

/// The lines `row` breaks into to fit `width`: between its items, after an operator or comma, or
/// before ≈, when one fits.
#[shared("librecalc_editor_wrap")]
pub fn wrap(row: &[Item], width: i16, style: &Style) -> Vec<Range<usize>> {
    let stops = lay(row, enlarge(Font::Body), None, style, false, None, 0).stops;
    let mut lines = Vec::new();
    let mut start = 0;
    while start < row.len() || lines.is_empty() {
        let left = start.checked_sub(1).map_or(0, |before| stops[before]);
        let fit = (start + 1..=row.len())
            .take_while(|&end| stops[end - 1] - left <= width)
            .last()
            .unwrap_or(start + 1)
            .min(row.len());
        let end = match fit == row.len() {
            true => fit,
            false => (start + 1..=fit)
                .rev()
                .find(|&end| match (&row[end - 1], &row[end]) {
                    (Item::Char('+' | '-' | '*' | '=' | ','), _) | (_, Item::Char('≈')) => true,
                    _ => false,
                })
                .unwrap_or(fit),
        };
        lines.push(start..end);
        start = end;
    }
    lines
}

/// `shapes` moved by `x`, `y`.
pub fn moved(shapes: Vec<Command>, x: i16, y: i16) -> impl Iterator<Item = Command> {
    shapes.into_iter().map(move |mut shape| {
        (shape.rect.x, shape.rect.y) = (shape.rect.x + x, shape.rect.y + y);
        shape
    })
}

/// Shapes from the left end of the math axis (fraction bars sit on it).
#[derive(Default)]
struct Laid {
    width: i16,
    above: i16,
    below: i16,
    shapes: Vec<Command>,
    caret: Option<i16>,
    /// Where each item of the row ends.
    stops: Vec<i16>,
}

impl Laid {
    fn put(&mut self, part: Laid, x: i16, y: i16) {
        self.caret = self.caret.or(part.caret.map(|caret| caret + x));
        self.above = self.above.max(part.above - y);
        self.below = self.below.max(part.below + y);
        self.shapes.extend(moved(part.shapes, x, y));
    }

    fn push(&mut self, rect: Rect, color: u16, shape: Shape) {
        self.shapes.push(Command {
            rect,
            clip: rect,
            color,
            shape,
        });
    }

    fn fill(&mut self, x: i16, y: i16, width: i16, height: i16, color: u16) {
        self.push(
            Rect {
                x,
                y,
                width,
                height,
            },
            color,
            Shape::Fill {
                radius: 0,
                alpha: 255,
            },
        );
    }

    /// A one pixel line, as a staircase.
    fn line(&mut self, (x0, y0): (i16, i16), (x1, y1): (i16, i16), color: u16) {
        let (left, top) = (x0.min(x1), y0.min(y1));
        let (width, height) = ((x1 - x0).abs() + 1, (y1 - y0).abs() + 1);
        let steps = width.max(height) - 1;
        let mut runs = vec![(i16::MAX, i16::MIN); width as usize];
        for step in 0..=steps {
            let at = |from: i16, to: i16| {
                from + (i32::from(to - from) * i32::from(step) / i32::from(steps.max(1))) as i16
            };
            let run = &mut runs[(at(x0, x1) - left) as usize];
            let y = at(y0, y1) - top;
            *run = (run.0.min(y), run.1.max(y));
        }
        self.push(
            Rect {
                x: left,
                y: top,
                width,
                height,
            },
            color,
            Shape::Columns {
                runs,
                width: 1,
                alpha: 255,
            },
        );
    }

    fn text(&mut self, c: char, x: i16, font: Font, color: u16) -> i16 {
        let size = text_size(c.encode_utf8(&mut [0; 4]), font);
        self.push(
            Rect {
                x,
                y: -size.height / 2,
                ..size
            },
            color,
            Shape::Text(c.into(), font),
        );
        size.width
    }
}

fn lay(
    row: &[Item],
    font: Font,
    cursor: Option<(&[(usize, usize)], usize)>,
    style: &Style,
    boxed: bool,
    selection: Option<(usize, usize)>,
    base_offset: usize,
) -> Laid {
    let line = text_size("", font).height;
    let script = if font == Font::Large {
        Font::TitleStrong
    } else {
        Font::Small
    };
    let mut laid = Laid {
        above: line / 2,
        below: line - line / 2,
        ..Laid::default()
    };
    let here = cursor.and_then(|(path, pos)| path.is_empty().then_some(pos));
    let mut beside = line / 2;
    let mut raised = 0;
    let mut text_offset = base_offset;
    let mut runs: Vec<(i16, i16)> = Vec::new();
    let mut run: Option<(i16, i16)> = None;
    for (index, item) in row.iter().enumerate() {
        let item_start = text_offset;
        let item_end = item_start + item_len(row, index);
        if here == Some(index) {
            laid.caret = Some(laid.width);
        }
        let inner = cursor.and_then(|(path, pos)| match path {
            [(item, slot), rest @ ..] if *item == index => Some((*slot, (rest, pos))),
            _ => None,
        });
        let inside = |slot: usize| inner.filter(|inner| inner.0 == slot).map(|inner| inner.1);
        let mut part = Laid::default();
        let mut y = 0;
        match item {
            Item::Char(c) => {
                let (previous, next) = (
                    index.checked_sub(1).and_then(|i| row.get(i)),
                    row.get(index + 1),
                );
                let shown = match c {
                    '-' => '−',
                    '*' if style.input => '×',
                    '*' => match (previous, next) {
                        (Some(Item::Char(a)), Some(Item::Char(b)))
                            if a.is_ascii_digit() && b.is_ascii_digit() =>
                        {
                            '×'
                        }
                        (Some(Item::Char(a)), Some(Item::Char(b)))
                            if a.is_ascii_digit() && b.is_alphabetic() =>
                        {
                            '\0'
                        }
                        (Some(Item::Char(a)), Some(Item::Node(kind, _)))
                            if a.is_ascii_digit() && *kind != Kind::Fraction =>
                        {
                            '\0'
                        }
                        _ => '·',
                    },
                    c => *c,
                };
                // Room around operators, but not after a sign at the start.
                let pad = i16::from(index > 0 && "+−×·=<>≈≤≥≠".contains(shown)) * 3;
                (part.above, part.below) = (line / 2, line - line / 2);
                // 2^3! is 2^(3!).
                let font = if *c == '!' && matches!(previous, Some(Item::Node(Kind::Power, _))) {
                    y = raised;
                    script
                } else {
                    font
                };
                if shown != '\0' {
                    part.width = part.text(shown, pad, font, style.text) + 2 * pad;
                }
                if shown == ',' {
                    part.width += 3;
                }
            }
            Item::Node(kind, boxes) => {
                // Exponents and root indices are small.
                let small = |slot| match kind {
                    Kind::Power | Kind::Root if slot == 0 => script,
                    _ => font,
                };
                let wrap = *kind == Kind::Fraction && next_wraps(row, index);
                let (open, between, _) = syntax(*kind, wrap);
                let open_length = open.chars().count();
                let between_length = between.chars().count();
                let close_length = syntax(*kind, wrap).2.chars().count();
                let mut box_offsets = Vec::with_capacity(boxes.len());
                let mut at = item_start + open_length;
                for (slot, box_row) in boxes.iter().enumerate() {
                    if slot > 0 {
                        at += between_length;
                    }
                    box_offsets.push(at);
                    at += written_len(box_row);
                }
                let whole = selection.is_some_and(|(from, to)| from <= item_start && item_end <= to);
                let mut marked = whole
                    || overlaps(selection, item_start, item_start + open_length)
                    || overlaps(selection, item_end.saturating_sub(close_length), item_end);
                for slot in 1..boxes.len() {
                    marked |= overlaps(selection, box_offsets[slot] - between_length, box_offsets[slot]);
                }
                let mut boxes = (0..boxes.len())
                    .map(|slot| {
                        lay(
                            &boxes[slot],
                            small(slot),
                            inside(slot),
                            style,
                            true,
                            selection,
                            box_offsets[slot],
                        )
                    })
                    .rev();
                let content = boxes.next().unwrap();
                let (top, bottom) = (-content.above, content.below);
                match kind {
                    Kind::Fraction => {
                        let numerator = boxes.next().unwrap();
                        let width = numerator.width.max(content.width) + 4;
                        part.fill(1, 0, width - 2, 1, style.text);
                        let (x, y) = ((width - numerator.width) / 2, -2 - numerator.below);
                        part.put(numerator, x, y);
                        let (x, y) = ((width - content.width) / 2, 3 + content.above);
                        part.put(content, x, y);
                        part.width = width;
                    }
                    Kind::Power => {
                        // Its bottom is halfway up what it is beside.
                        y = line / 2 - beside - content.below;
                        part.width = content.width + 1;
                        part.put(content, 1, 0);
                    }
                    Kind::Sqrt | Kind::Root => {
                        let degree = boxes.next();
                        let x = degree
                            .as_ref()
                            .map_or(0, |degree| (degree.width - 3).max(0));
                        let (top, bottom) = (top - 3, bottom + 1);
                        part.line((x + 1, bottom - 4), (x + 3, bottom), style.text);
                        part.line((x + 3, bottom), (x + 7, top), style.text);
                        part.fill(x + 7, top, content.width + 2, 1, style.text);
                        if let Some(degree) = degree {
                            let y = bottom - 6 - degree.below;
                            part.put(degree, 0, y);
                        }
                        part.width = x + 9 + content.width;
                        part.put(content, x + 8, 0);
                        (part.above, part.below) =
                            (part.above.max(-top), part.below.max(bottom + 1));
                    }
                    Kind::Abs => {
                        part.fill(1, top, 1, bottom - top, style.text);
                        part.fill(content.width + 4, top, 1, bottom - top, style.text);
                        part.width = content.width + 6;
                        part.put(content, 3, 0);
                    }
                    Kind::Paren(closed) => {
                        let close = if *closed { style.text } else { style.faint };
                        let x = if bottom - top <= line + 2 {
                            let x = part.text('(', 0, font, style.text);
                            part.text(')', x + content.width, font, close);
                            x
                        } else {
                            let right = content.width + 7;
                            part.line((3, top), (1, top + 3), style.text);
                            part.fill(1, top + 3, 1, bottom - top - 6, style.text);
                            part.line((1, bottom - 3), (3, bottom), style.text);
                            part.line((right - 3, top), (right - 1, top + 3), close);
                            part.fill(right - 1, top + 3, 1, bottom - top - 6, close);
                            part.line((right - 1, bottom - 3), (right - 3, bottom), close);
                            4
                        };
                        part.width = content.width + 2 * x;
                        part.put(content, x, 0);
                    }
                }
                if marked && part.width > 0 {
                    let rect = Rect {
                        x: 0,
                        y: -part.above,
                        width: part.width,
                        height: part.above + part.below,
                    };
                    part.shapes.insert(
                        0,
                        Command {
                            rect,
                            clip: rect,
                            color: style.accent,
                            shape: Shape::Fill { radius: 3, alpha: 64 },
                        },
                    );
                }
            }
        }
        text_offset = item_end;
        raised = y;
        beside = part.above - y;
        let x = laid.width;
        laid.width += part.width;
        laid.stops.push(laid.width);
        let selected_char = matches!(item, Item::Char(_))
            && overlaps(selection, item_start, item_end)
            && part.width > 0;
        if selected_char {
            match &mut run {
                Some((_, end)) => *end = x + part.width,
                None => run = Some((x, x + part.width)),
            }
        } else {
            if let Some((start, end)) = run.take() {
                runs.push((start, end));
            }
        }
        laid.put(part, x, y);
    }
    if let Some(range) = run {
        runs.push(range);
    }
    laid.shapes.splice(
        0..0,
        runs.into_iter().map(|(start, end)| {
            let rect = Rect {
                x: start,
                y: -line / 2,
                width: end - start,
                height: line,
            };
            Command {
                rect,
                clip: rect,
                color: style.accent,
                shape: Shape::Fill { radius: 2, alpha: 64 },
            }
        }),
    );
    if here == Some(row.len()) {
        laid.caret = Some(laid.width);
    }
    if row.is_empty() && boxed {
        let rect = Rect {
            x: 1,
            y: -(line - 6) / 2,
            width: 7,
            height: line - 6,
        };
        laid.push(
            rect,
            style.faint,
            Shape::Outline {
                radius: 1,
                alpha: 255,
            },
        );
        laid.width = 9;
    }
    if let (Some(_), Some(x)) = (here, laid.caret) {
        laid.fill(x, -line / 2, 1, line, style.accent);
    }
    laid
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(text: &str) -> String {
        let mut out = String::new();
        write(&parse(text), &mut out);
        out
    }

    #[test]
    fn parse_skips_a_stray_closing_parenthesis() {
        assert_eq!(round_trip("2)+3"), "2+3");
        assert_eq!(round_trip("(1+2))*4"), "(1+2)*4");
        assert_eq!(round_trip("(1+2)*4"), "(1+2)*4");
    }

    #[test]
    fn parse_keeps_what_the_text_means() {
        for text in [
            "(1)/((x+1)^(2))",
            "(1)/((x+1)!)",
            "√(x+1)^(2)",
            "√(4)!",
            "(1)/(√(x+1)^(2))",
            "(1.6ᴇ-19)/(2)",
            "([1,2])/(3)",
            "3+(A[1])/(2)",
        ] {
            assert_eq!(round_trip(text), text);
        }
        assert_eq!(round_trip("1.6ᴇ-19/2"), "(1.6ᴇ-19)/(2)");
        assert_eq!(round_trip("[1,2]/3"), "([1,2])/(3)");
        assert_eq!(round_trip("3+A[1]/2"), "3+(A[1])/(2)");
    }

    #[test]
    fn a_selection_takes_whole_structures() {
        let mut editor = Editor::from("1/2");
        editor.home(false);
        editor.step_horizontal(true, true);
        assert!(editor.delete_selection());
        assert_eq!(editor.text(), "");
    }

    #[test]
    fn a_refused_paste_changes_nothing() {
        let mut editor = Editor::from(&"1".repeat(81));
        editor.step_horizontal(false, true);
        editor.paste(&"2".repeat(100));
        assert_eq!(editor.text().len(), 81);
        assert!(editor.selection().is_some());
    }

    #[test]
    fn selects_and_replaces_plain_text() {
        let mut editor = Editor::from("1+2");
        editor.step_horizontal(false, true);
        editor.step_horizontal(false, true);
        assert_eq!(editor.selected_text().as_deref(), Some("+2"));
        editor.type_str("3");
        assert_eq!(editor.text(), "13");
        assert_eq!(editor.selection(), None);
    }

    #[test]
    fn selection_offsets_match_written_text() {
        for text in ["1+2", "(1)/(2)+3", "sqrt(2)*pi", "[[1,2],[3,4]]"] {
            let editor = Editor::from(text);
            let length = editor.text().chars().count();
            assert_eq!(written_len(&editor.root), length);
            for offset in [0, length, length / 2] {
                let mut cursor = Editor::from(text);
                cursor.set_offset(offset);
                assert!(cursor.offset() <= length, "{text} at {offset}");
            }
        }
    }

    #[test]
    fn replaces_and_deletes_a_selection_inside_a_fraction() {
        let mut editor = Editor::from("1/2+3");
        editor.step_horizontal(false, true);
        editor.step_horizontal(false, true);
        assert_eq!(editor.selected_text().as_deref(), Some("+3"));
        let cut = editor.cut();
        assert_eq!(cut.as_deref(), Some("+3"));
        assert_eq!(editor.text(), "(1)/(2)");
    }
}
