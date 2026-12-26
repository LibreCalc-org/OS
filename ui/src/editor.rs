// SPDX-License-Identifier: GPL-3.0-only

use crate::{Command, Font, Shape, Ui, text_size};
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
    Log,
    Abs,
    Floor,
    Ceil,
    Conjugate,
    Choose,
    Arrange,
    Derivative,
    DerivativeAt,
    NthDerivative,
    Primitive,
    Integral,
    Sum,
    Product,
    Limit,
    Matrix(usize),
    List,
    Paren(bool),
}

const NAMED: [(&str, Kind, usize); 20] = [
    ("sqrt", Kind::Sqrt, 1),
    ("abs", Kind::Abs, 1),
    ("root", Kind::Root, 2),
    ("logb", Kind::Log, 2),
    ("floor", Kind::Floor, 1),
    ("ceil", Kind::Ceil, 1),
    ("conj", Kind::Conjugate, 1),
    ("comb", Kind::Choose, 2),
    ("nCr", Kind::Choose, 2),
    ("perm", Kind::Arrange, 2),
    ("nPr", Kind::Arrange, 2),
    ("derivn", Kind::NthDerivative, 3),
    ("deriv", Kind::Derivative, 2),
    ("deriv", Kind::DerivativeAt, 3),
    ("int", Kind::Primitive, 2),
    ("int", Kind::Integral, 4),
    ("sum", Kind::Sum, 4),
    ("prod", Kind::Product, 4),
    ("lim", Kind::Limit, 3),
    ("[", Kind::Matrix(1), 1),
];

const MAX_SIDE: usize = 10;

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

fn is_grid(kind: Kind) -> bool {
    matches!(kind, Kind::Matrix(_) | Kind::List)
}

fn columns(kind: Kind, boxes: &[Row]) -> usize {
    match kind {
        Kind::Matrix(columns) => columns,
        _ => boxes.len(),
    }
}

fn used(kind: Kind, boxes: &[Row]) -> (usize, usize) {
    let width = columns(kind, boxes);
    let filled = || (0..boxes.len()).filter(|&slot| !boxes[slot].is_empty());
    let rows = filled().map(|slot| slot / width + 1).max().unwrap_or(1);
    let columns = filled().map(|slot| slot % width + 1).max().unwrap_or(1);
    (rows, columns)
}

fn opening(kind: Kind, boxes: &[Row], wrap: bool, slot: usize) -> &'static str {
    if is_grid(kind) {
        let (rows, wide) = used(kind, boxes);
        let width = columns(kind, boxes);
        return match (slot / width, slot % width) {
            (0, 0) if kind == Kind::List => "{",
            (0, 0) if rows == 1 => "[",
            (0, 0) => "[[",
            (row, column) if row >= rows || column >= wide => "",
            (_, 0) => "],[",
            _ => ",",
        };
    }
    match (kind, slot) {
        (Kind::Fraction, 0) if wrap => "((",
        (Kind::Fraction | Kind::Paren(_), 0) => "(",
        (Kind::Fraction, _) => ")/(",
        (Kind::Power, _) => "^(",
        (Kind::Sqrt, _) => "√(",
        (_, 1..) => ",",
        (Kind::Root, _) => "root(",
        (Kind::Log, _) => "logb(",
        (Kind::Abs, _) => "abs(",
        (Kind::Floor, _) => "floor(",
        (Kind::Ceil, _) => "ceil(",
        (Kind::Conjugate, _) => "conj(",
        (Kind::Choose, _) => "comb(",
        (Kind::Arrange, _) => "perm(",
        (Kind::Derivative | Kind::DerivativeAt, _) => "deriv(",
        (Kind::NthDerivative, _) => "derivn(",
        (Kind::Primitive | Kind::Integral, _) => "int(",
        (Kind::Sum, _) => "sum(",
        (Kind::Product, _) => "prod(",
        _ => "lim(",
    }
}

fn closing(kind: Kind, boxes: &[Row], wrap: bool) -> &'static str {
    match kind {
        Kind::List => "}",
        Kind::Matrix(_) if used(kind, boxes).0 == 1 => "]",
        Kind::Matrix(_) => "]]",
        Kind::Fraction if wrap => "))",
        _ => ")",
    }
}

fn before(kind: Kind, boxes: &[Row], wrap: bool, slot: usize) -> usize {
    opening(kind, boxes, wrap, slot).chars().count()
}

fn resize(kind: &mut Kind, boxes: &mut Vec<Row>, rows: usize, wide: usize) {
    let width = columns(*kind, boxes);
    let mut old = core::mem::take(boxes);
    for row in 0..rows {
        for column in 0..wide {
            let slot = row * width + column;
            let kept = column < width && slot < old.len();
            boxes.push(if kept { core::mem::take(&mut old[slot]) } else { Row::new() });
        }
    }
    if let Kind::Matrix(columns) = kind {
        *columns = wide;
    }
}

fn settle(row: &mut Row, path: &mut [(usize, usize)]) {
    let here = path.first().map(|step| step.0);
    for (index, item) in row.iter_mut().enumerate() {
        let Item::Node(kind, boxes) = item else {
            continue;
        };
        let active = here == Some(index);
        if is_grid(*kind) {
            let (mut rows, mut wide) = used(*kind, boxes);
            let width = columns(*kind, boxes);
            if active {
                let tall = boxes.len() / width;
                let slot = &mut path[0].1;
                let (row, column) = (*slot / width, *slot % width);
                wide = width.max(wide + 1).min(MAX_SIDE.max(wide));
                rows = match kind {
                    Kind::List => 1,
                    _ => tall.max(rows + 1).min(MAX_SIDE.max(rows)),
                };
                *slot = row * wide + column;
            }
            resize(kind, boxes, rows, wide);
        }
        for (slot, inner) in boxes.iter_mut().enumerate() {
            let inside = active && path[0].1 == slot;
            settle(inner, if inside { &mut path[1..] } else { &mut [] });
        }
    }
}

pub fn flat(row: Row) -> Row {
    let mut out = Row::new();
    for item in row {
        match item {
            Item::Node(kind, boxes) if is_grid(kind) => {
                let close = closing(kind, &boxes, false);
                let openings: Vec<&str> = (0..boxes.len())
                    .map(|slot| opening(kind, &boxes, false, slot))
                    .collect();
                for (open, inner) in openings.into_iter().zip(boxes) {
                    out.extend(open.chars().map(Item::Char));
                    out.extend(flat(inner));
                }
                out.extend(close.chars().map(Item::Char));
            }
            item => out.push(item),
        }
    }
    out
}

fn next_wraps(row: &[Item], index: usize) -> bool {
    matches!(row.get(index + 1), Some(Item::Node(Kind::Power, _) | Item::Char('!')))
}

fn item_len(row: &[Item], index: usize) -> usize {
    match &row[index] {
        Item::Char(_) => 1,
        Item::Node(kind, boxes) => {
            let wrap = *kind == Kind::Fraction && next_wraps(row, index);
            let mut length = closing(*kind, boxes, wrap).chars().count();
            for (slot, box_row) in boxes.iter().enumerate() {
                length += before(*kind, boxes, wrap, slot) + written_len(box_row);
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
            let wrap = *kind == Kind::Fraction && next_wraps(row, index);
            let mut inner = offset;
            for (box_index, box_row) in boxes.iter().enumerate() {
                inner += before(*kind, boxes, wrap, box_index);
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
                let wrap = *kind == Kind::Fraction && next_wraps(row, index);
                let start = offset + before(*kind, boxes, wrap, 0);
                if target <= start {
                    path.push((index, 0));
                    return locate(&boxes[0], 0, path);
                }
                let mut inner = start;
                for (slot, box_row) in boxes.iter().enumerate() {
                    if slot > 0 {
                        inner += before(*kind, boxes, wrap, slot);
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

fn indexes(row: &[Item]) -> bool {
    match row.last() {
        Some(Item::Char(c)) => c.is_ascii_uppercase() || *c == 's' || *c == ']',
        _ => false,
    }
}

/// Where the operand that ends `row[..pos]` starts: it stops at operators and commas.
fn unmatched(row: &[Item]) -> (usize, usize) {
    row.iter().fold((0, 0), |(closing, opening), item| match item {
        Item::Char('(') => (closing, opening + 1),
        Item::Char(')') if opening > 0 => (closing, opening - 1),
        Item::Char(')') => (closing + 1, opening),
        _ => (closing, opening),
    })
}

fn bare(mut row: Row) -> Row {
    let whole = matches!(row.first(), Some(Item::Char('('))) && row.len() > 1;
    let closes = |end: usize| unmatched(&row[..end]) == (0, 0);
    if whole && closes(row.len()) && !(1..row.len()).any(closes) {
        row.pop();
        row.remove(0);
    }
    row
}

fn ungrouped(row: Row) -> Row {
    let mut out = Row::new();
    for item in row {
        match item {
            Item::Node(Kind::Paren(_), mut boxes) => {
                out.push(Item::Char('('));
                out.extend(ungrouped(boxes.remove(0)));
                out.push(Item::Char(')'));
            }
            Item::Node(kind, boxes) => {
                out.push(Item::Node(kind, boxes.into_iter().map(ungrouped).collect()));
            }
            item => out.push(item),
        }
    }
    out
}

fn operand_start(row: &[Item], pos: usize) -> usize {
    let char_at = |index: usize| match row.get(index) {
        Some(Item::Char(c)) => *c,
        _ => ' ',
    };
    let mut closed = 0;
    for index in (0..pos).rev() {
        match char_at(index) {
            ']' | ')' => closed += 1,
            '[' | '(' if closed > 0 => closed -= 1,
            // The sign of an exponent: 1ᴇ-5.
            '+' | '-'
                if char_at(index.wrapping_sub(1)) == 'ᴇ'
                    || char_at(index.wrapping_sub(1)) == 'E'
                        && char_at(index.wrapping_sub(2)).is_ascii_digit() => {}
            c if closed == 0 && "+-*×·=,;:<>[(→".contains(c) => return index + 1,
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
            let mut inner = start;
            for (index, slot) in boxes.iter().enumerate() {
                inner += before(*kind, boxes, wrap, index);
                let length = written_len(slot);
                if inner <= range.start && range.end <= inner + length {
                    return whole(slot, inner, range);
                }
                inner += length;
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

    pub fn select_all(&mut self) {
        self.path.clear();
        (self.anchor, self.pos) = (Some(0), self.root.len());
        self.settle();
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
            self.raw_text()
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
        self.set_offset(range.end);
        let end = self.pos;
        self.set_offset(range.start);
        let pos = self.pos;
        at(&mut self.root, &self.path).drain(pos..end);
        self.anchor = None;
        self.settle();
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
        write(&self.root, true, &mut out);
        out
    }

    fn raw_text(&self) -> String {
        let mut out = String::new();
        write(&self.root, false, &mut out);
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
        let named = NAMED.iter().find(|named| named.1 == kind);
        let boxes = match kind {
            Kind::Fraction => 2,
            _ => named.map_or(1, |named| named.2),
        };
        let pos = self.pos;
        at(&mut self.root, &self.path).insert(pos, Item::Node(kind, vec![Row::new(); boxes]));
        self.enter(pos, slot, false);
        self.settle();
    }

    fn settle(&mut self) {
        settle(&mut self.root, &mut self.path);
    }

    fn fits(&self, text: &str) -> bool {
        let selected = self.selected_text().map_or(0, |text| text.len());
        self.raw_text().len() - selected + text.len() <= 160
    }

    /// Types `text` at the cursor, unless the expression would get longer than 160 characters.
    #[shared("librecalc_editor_type_str", Editor)]
    pub fn type_str(&mut self, text: &str) {
        if !self.fits(text) {
            return;
        }
        self.delete_selection();
        let kind = match text {
            "root(" => Some(Kind::Root),
            "logb(" => Some(Kind::Log),
            _ => None,
        };
        if let Some(kind) = kind {
            self.node(kind, 0);
            return;
        }
        for c in text.replace("->", "→").chars() {
            if matches!(c, ']' | '}' | ',') && self.leave_cell(c) {
                continue;
            }
            if matches!(c, ',' | ')') && self.step_over(c) {
                continue;
            }
            if c == ')' {
                self.leave_for_bracket();
            }
            let pos = self.pos;
            let row = at(&mut self.root, &self.path);
            match c {
                '/' if self.path.len() >= MAX_DEPTH => {}
                '/' => {
                    // The operand before the cursor becomes the numerator.
                    let start = operand_start(row, pos);
                    let numerator: Row = bare(row.drain(start..pos).collect());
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
                '[' if !indexes(&row[..pos]) => self.node(Kind::Matrix(1), 0),
                '{' => self.node(Kind::List, 0),
                c => {
                    row.insert(pos, Item::Char(c));
                    self.pos += 1;
                }
            }
        }
        if text == "^2" {
            self.horizontal(true);
        }
        self.settle();
    }

    fn step_over(&mut self, c: char) -> bool {
        let pos = self.pos;
        let row = at(&mut self.root, &self.path);
        let next = matches!(row.get(pos), Some(Item::Char(next)) if *next == c);
        let over = next && unmatched(row) == (0, 0) && unmatched(&row[..pos]).1 > 0;
        self.pos += usize::from(over);
        over
    }

    fn leave_for_bracket(&mut self) {
        let mut pos = self.pos;
        for depth in (0..=self.path.len()).rev() {
            let row = at(&mut self.root, &self.path[..depth]);
            if unmatched(&row[..pos]).1 > 0 {
                self.path.truncate(depth);
                self.pos = pos;
                return;
            }
            if depth > 0 {
                pos = self.path[depth - 1].0 + 1;
            }
        }
    }

    fn leave_cell(&mut self, c: char) -> bool {
        let pos = self.pos;
        if c == ',' && unmatched(&at(&mut self.root, &self.path)[..pos]).1 > 0 {
            return false;
        }
        let kinds: Vec<Kind> = (0..self.path.len()).map(|depth| self.kind(depth)).collect();
        if c != ',' {
            let Some(depth) = kinds.iter().rposition(|&kind| is_grid(kind)) else {
                return false;
            };
            self.pos = self.path[depth].0 + 1;
            self.path.truncate(depth);
            self.settle();
            return true;
        }
        let Some((&kind, &(item, slot))) = kinds.last().zip(self.path.last()) else {
            return false;
        };
        let depth = self.path.len() - 1;
        let Item::Node(_, boxes) = &at(&mut self.root, &self.path[..depth])[item] else {
            return false;
        };
        let next = slot + 1;
        if matches!(kind, Kind::Fraction) || next >= boxes.len() {
            return false;
        }
        if matches!(kind, Kind::Matrix(columns) if next.is_multiple_of(columns)) {
            return true;
        }
        self.path.truncate(depth);
        self.enter(item, next, true);
        true
    }

    #[shared("librecalc_editor_insert", Editor)]
    pub fn insert(&mut self, snippet: &str) {
        let bare = snippet.ends_with('(').then(|| snippet.trim_end_matches('('));
        let named = NAMED.iter().find(|named| Some(named.0) == bare);
        if let Some(&(_, kind, _)) = named {
            self.delete_selection();
            self.node(kind, 0);
            return;
        }
        if bare.is_some() || !snippet.contains(['(', '[']) {
            self.type_str(snippet);
            return;
        }
        let items = parse(snippet);
        if !self.fits(snippet) || self.path.len() + depth(&items) > MAX_DEPTH {
            return;
        }
        self.delete_selection();
        let (pos, last) = (self.pos, self.pos + items.len() - 1);
        at(&mut self.root, &self.path).splice(pos..pos, items);
        let row = at(&mut self.root, &self.path);
        let bracket = |item: &Item| matches!(item, Item::Char('('));
        let first = row[pos..=last].iter().position(bracket);
        let empty = ["(,", "()", "[,"].iter().any(|empty| snippet.contains(empty));
        match first {
            Some(first) if empty => self.pos = pos + first + 1,
            None if empty => self.enter(last, 0, false),
            _ => self.pos = last + 1,
        }
        self.settle();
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
        self.settle();
    }

    #[shared("librecalc_editor_horizontal", Editor)]
    pub fn horizontal(&mut self, right: bool) {
        self.move_across(right);
        self.settle();
    }

    fn move_across(&mut self, right: bool) {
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
                let boxes_len = boxes.len();
                let next = slot.wrapping_add_signed(if right { 1 } else { -1 });
                let Item::Node(kind, _) = &at(&mut self.root, &self.path)[item] else {
                    unreachable!()
                };
                let edge = match *kind {
                    Kind::Matrix(columns) if right => next.is_multiple_of(columns) && slot < columns,
                    _ => false,
                };
                if next < boxes_len && !edge {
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
        self.settle();
    }

    /// Up or down inside the expression; false when there is nowhere to go.
    #[shared("librecalc_editor_vertical", Editor)]
    pub fn vertical(&mut self, up: bool) -> bool {
        for depth in (0..self.path.len()).rev() {
            let (item, slot) = self.path[depth];
            let kind = self.kind(depth);
            let boxes = match &at(&mut self.root, &self.path[..depth])[item] {
                Item::Node(_, boxes) => boxes.len(),
                Item::Char(_) => 1,
            };
            let to = match (kind, slot, up) {
                (Kind::Power, 0, false) => {
                    self.path.truncate(depth);
                    self.pos = item + 1;
                    return true;
                }
                (Kind::Matrix(columns), _, true) if slot >= columns => slot - columns,
                (Kind::Matrix(columns), _, false) if slot + columns < boxes => slot + columns,
                (Kind::Fraction | Kind::Root | Kind::Choose, 1, true) => 0,
                (Kind::Fraction | Kind::Root | Kind::Choose, 0, false) => 1,
                (Kind::Log, 1, false) => 0,
                (Kind::Log, 0, true) => 1,
                (Kind::Arrange, 0, false) => 1,
                (Kind::Arrange, 1, true) => 0,
                (Kind::Integral | Kind::Sum | Kind::Product, 0 | 1, false) => 2,
                (Kind::Integral | Kind::Sum | Kind::Product, 0, true) => 3,
                (Kind::Integral, 2, true) => 3,
                (Kind::Integral, 3, false) => 2,
                (Kind::Sum | Kind::Product, 1 | 2, true) => 0,
                (Kind::Sum | Kind::Product, 3, false) => 0,
                (Kind::Limit | Kind::DerivativeAt, 0, false) => 2,
                (Kind::Limit | Kind::DerivativeAt, 1 | 2, true) => 0,
                (Kind::NthDerivative, 0, true) => 2,
                (Kind::NthDerivative, 2, false) => 0,
                (Kind::Derivative, 0, false) => 1,
                (Kind::Derivative, 1, true) => 0,
                _ => continue,
            };
            let end = self.pos > 0;
            self.path.truncate(depth);
            self.enter(item, to, end);
            self.settle();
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
                self.settle();
                true
            }
            _ => false,
        }
    }

    #[shared("librecalc_editor_backspace", Editor)]
    pub fn backspace(&mut self) {
        self.remove();
        self.settle();
    }

    fn remove(&mut self) {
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
        let filled = |boxes: &[Row]| boxes.iter().any(|row| !row.is_empty());
        if let Item::Node(kind, boxes) = &row[item] {
            if is_grid(*kind) && slot > 0 && filled(boxes) {
                self.enter(item, slot - 1, true);
                return;
            }
            let names = matches!(kind, Kind::Fraction | Kind::Paren(_) | Kind::Power);
            if !names && slot == 0 && boxes[slot].is_empty() {
                row.remove(item);
                self.pos = item;
                return;
            }
        }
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

fn write(row: &[Item], complete: bool, out: &mut String) {
    let (closing_count, opening_count) = unmatched(row);
    if complete {
        out.extend(core::iter::repeat_n('(', closing_count));
    }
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
        for (slot, row) in boxes.iter().enumerate() {
            out.push_str(opening(kind, boxes, wrap, slot));
            write(row, complete, out);
        }
        out.push_str(closing(kind, boxes, wrap));
    }
    if complete {
        out.extend(core::iter::repeat_n(')', opening_count));
    }
}

/// Reads the math library's and Eigenmath's text (`1/2·√3`, `x^(2)`, `root(3,x)`...) into a row.
#[shared("librecalc_editor_parse")]
pub fn parse(text: &str) -> Row {
    fn cells(row: Row) -> Vec<Row> {
        let mut cells = vec![Row::new()];
        for item in row {
            match item {
                Item::Char(',') => cells.push(Row::new()),
                item => cells.last_mut().unwrap().push(item),
            }
        }
        cells
    }
    fn matrix(row: Row) -> Item {
        let rows = cells(row);
        let width = match rows[0].as_slice() {
            [Item::Node(Kind::Matrix(width), boxes)] if boxes.len() == *width => *width,
            _ => 0,
        };
        let same = |row: &Row| match row.as_slice() {
            [Item::Node(Kind::Matrix(_), boxes)] => boxes.len() == width,
            _ => false,
        };
        if width == 0 || !rows.iter().all(same) {
            return Item::Node(Kind::Matrix(rows.len()), rows);
        }
        let rows = rows.into_iter().flatten().filter_map(|item| match item {
            Item::Node(_, boxes) => Some(boxes),
            Item::Char(_) => None,
        });
        Item::Node(Kind::Matrix(width), rows.flatten().collect())
    }
    fn group(chars: &mut impl Iterator<Item = char>) -> Row {
        let mut items = core::iter::from_fn(|| match chars.find(|&c| c != ' ')? {
            '(' => Some(Item::Node(Kind::Paren(true), vec![group(chars)])),
            '[' => Some(matrix(group(chars))),
            '{' => Some(Item::Node(Kind::List, cells(group(chars)))),
            ')' | ']' | '}' => None,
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
                    let commas = boxes[0].iter().filter(|item| matches!(item, Item::Char(',')));
                    let count = commas.count() + 1;
                    let named = NAMED.iter().find(|(name, _, arguments)| {
                        let start = out.len().wrapping_sub(name.len());
                        *arguments == count
                            && out.get(start..).is_some_and(|end| {
                                let mut pairs = end.iter().zip(name.chars());
                                pairs.all(|(item, c)| matches!(item, Item::Char(d) if *d == c))
                            })
                    });
                    let Some(&(name, kind, _)) = named else {
                        out.push(Item::Node(Kind::Paren(true), boxes));
                        continue;
                    };
                    out.truncate(out.len() - name.len());
                    out.push(Item::Node(kind, cells(boxes.remove(0))));
                }
                Item::Node(kind @ Kind::Matrix(_), boxes) if indexes(&out) => {
                    out.extend(flat(vec![Item::Node(kind, boxes)]));
                }
                item => out.push(item),
            }
        }
        out
    }
    let text = text.replace("->", "→");
    let mut chars = text.chars();
    let mut row = group(&mut chars);
    // A `)` without its `(` ends the group: skip it, as typing it does, and read on.
    while !chars.as_str().is_empty() {
        row.extend(group(&mut chars));
    }
    ungrouped(row)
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
    let laid = lay(row, Font::Body, cursor, style, false, selection, 0);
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
    let stops = lay(row, Font::Body, None, style, false, None, 0).stops;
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

    fn word(text: &str, font: Font, color: u16) -> Self {
        let line = text_size("", font).height;
        let mut laid = Laid {
            above: line / 2,
            below: line - line / 2,
            ..Laid::default()
        };
        for c in text.chars() {
            laid.width += laid.text(c, laid.width, font, color);
        }
        laid
    }

    fn join(&mut self, part: Laid, y: i16) {
        let (x, width) = (self.width, part.width);
        self.put(part, x, y);
        self.width = x + width;
    }

    fn grid(&mut self, cells: Vec<Laid>, columns: usize, kind: Kind, color: u16) {
        const GAP: i16 = 8;
        let count = cells.len().div_ceil(columns);
        let row = |index: usize| &cells[index * columns..((index + 1) * columns).min(cells.len())];
        let heights: Vec<(i16, i16)> = (0..count)
            .map(|index| {
                let above = row(index).iter().map(|cell| cell.above).max();
                let below = row(index).iter().map(|cell| cell.below).max();
                (above.unwrap_or(0), below.unwrap_or(0))
            })
            .collect();
        let widths: Vec<i16> = (0..columns)
            .map(|column| {
                let cells = cells.iter().skip(column).step_by(columns);
                cells.map(|cell| cell.width).max().unwrap_or(0)
            })
            .collect();
        let height: i16 = heights.iter().map(|(above, below)| above + below + 2).sum();
        let (top, bottom) = (-height / 2, height - height / 2);
        let curly = kind == Kind::List;
        let short = curly && height <= text_size("", Font::Body).height + 2;
        let left = if curly { 7 } else { 6 };
        let gaps = GAP * (columns as i16 - 1);
        let inner = widths.iter().sum::<i16>() + gaps;
        let width = inner + 2 * left;
        if short {
            self.text('{', 0, Font::Body, color);
            self.text('}', width - 6, Font::Body, color);
        } else if curly {
            for (x, out, into) in [(3, 5, 1), (width - 4, width - 6, width - 2)] {
                self.fill(x, top + 1, 1, height / 2 - 2, color);
                self.fill(x, 1, 1, bottom - 2, color);
                self.fill(x.min(out), top, 3, 1, color);
                self.fill(x.min(out), bottom - 1, 3, 1, color);
                self.fill(x.min(into), 0, 3, 1, color);
            }
        } else {
            for (x, foot) in [(1, 1), (width - 2, width - 4)] {
                self.fill(x, top, 1, height, color);
                self.fill(foot, top, 3, 1, color);
                self.fill(foot, bottom - 1, 3, 1, color);
            }
        }
        (self.above, self.below, self.width) = (-top, bottom, width);
        let mut y = top + 1;
        for (index, cell) in cells.into_iter().enumerate() {
            let (row, column) = (index / columns, index % columns);
            if column == 0 {
                y += if row > 0 { heights[row - 1].1 + 2 } else { 0 } + heights[row].0;
            }
            let start: i16 = widths[..column].iter().map(|width| width + GAP).sum();
            let x = left + start + (widths[column] - cell.width) / 2;
            if curly && column > 0 {
                self.text(',', left + start - 6, Font::Body, color);
            }
            self.put(cell, x, y);
        }
    }

    fn bracket(&mut self, x: i16, size: (i16, i16), left: bool, font: Font, color: u16) {
        let line = text_size("", font).height;
        let (top, bottom) = (-size.0, size.1);
        if bottom - top <= line + 2 {
            self.text(if left { '(' } else { ')' }, x, font, color);
            return;
        }
        let (out, into) = if left { (x + 1, x + 3) } else { (x + 3, x + 1) };
        self.line((into, top), (out, top + 3), color);
        self.fill(out, top + 3, 1, bottom - top - 6, color);
        self.line((out, bottom - 3), (into, bottom), color);
        (self.above, self.below) = (self.above.max(size.0), self.below.max(size.1 + 1));
    }

    fn brackets(&mut self, content: Laid, line: i16, font: Font, open: u16, close: u16) {
        let (top, bottom) = (-content.above, content.below);
        let x = if bottom - top <= line + 2 {
            let x = self.text('(', 0, font, open);
            self.text(')', x + content.width, font, close);
            x
        } else {
            let right = content.width + 7;
            self.line((3, top), (1, top + 3), open);
            self.fill(1, top + 3, 1, bottom - top - 6, open);
            self.line((1, bottom - 3), (3, bottom), open);
            self.line((right - 3, top), (right - 1, top + 3), close);
            self.fill(right - 1, top + 3, 1, bottom - top - 6, close);
            self.line((right - 1, bottom - 3), (right - 3, bottom), close);
            4
        };
        self.width = content.width + 2 * x;
        self.put(content, x, 0);
    }

    fn stroke(&mut self, from: (i16, i16), to: (i16, i16), half: f32, color: u16) {
        let (left, top) = (from.0.min(to.0) - 1, from.1.min(to.1));
        let (width, height) = ((to.0 - from.0).abs() + 3, (to.1 - from.1).abs() + 1);
        let slope = f32::from(to.0 - from.0) / f32::from((to.1 - from.1).abs().max(1));
        for (reach, alpha) in [(half + 0.35, 70), (half, 130), (half - 0.3, 255)] {
            let mut runs = vec![(i16::MAX, i16::MIN); width as usize];
            for step in 0..height {
                let y = if to.1 > from.1 { step } else { height - 1 - step };
                let x = f32::from(from.0 - left) + slope * f32::from(step);
                for (column, run) in runs.iter_mut().enumerate() {
                    let away = column as f32 - x;
                    if away < reach && -away < reach {
                        *run = (run.0.min(y), run.1.max(y));
                    }
                }
            }
            let rect = Rect {
                x: left,
                y: top,
                width,
                height,
            };
            let width = 1;
            self.push(rect, color, Shape::Columns { runs, width, alpha });
        }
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
    let bracket = text_size("(", font).width;
    let ghosts = boxed || cursor.is_some();
    let mut missing = if ghosts { unmatched(row).0 as i16 } else { 0 };
    laid.width = missing * bracket;
    let least = (line / 2, line - line / 2);
    let mut open: Vec<(i16, (i16, i16))> = Vec::new();
    let mut extent = least;
    let larger = |a: (i16, i16), b: (i16, i16)| (a.0.max(b.0), a.1.max(b.1));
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
            Item::Char('(') => {
                part.width = bracket;
                (part.above, part.below) = least;
                open.push((laid.width, least));
            }
            Item::Char(')') => {
                part.width = bracket;
                let (start, size, color) = match open.pop() {
                    Some((start, size)) => (Some(start), size, style.text),
                    None => {
                        missing -= 1;
                        let start = (missing >= 0).then_some(missing * bracket);
                        (start, extent, style.faint)
                    }
                };
                if let Some(start) = start {
                    laid.bracket(start, size, true, font, color);
                }
                part.bracket(0, size, false, font, style.text);
                (part.above, part.below) = size;
            }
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
                let pad = i16::from(index > 0 && "+−×·=<>≈≤≥≠→".contains(shown)) * 3;
                (part.above, part.below) = (line / 2, line - line / 2);
                // 2^3! is 2^(3!).
                let font = if *c == '!' && matches!(previous, Some(Item::Node(Kind::Power, _))) {
                    y = raised;
                    Font::Small
                } else {
                    font
                };
                if shown != '\0' {
                    part.width = part.text(shown, pad, font, style.text) + 2 * pad;
                }
                if shown == ',' {
                    part.width += 3;
                }
                let letter = matches!(next, Some(Item::Char(c)) if c.is_ascii_lowercase());
                part.width += i16::from(shown.is_ascii_digit() && letter);
            }
            Item::Node(kind, boxes) => {
                // Exponents and root indices are small.
                let small = |slot| match kind {
                    Kind::Power | Kind::Root | Kind::Log if slot == 0 => Font::Small,
                    Kind::Arrange => Font::Small,
                    Kind::NthDerivative | Kind::DerivativeAt if slot == 2 => Font::Small,
                    Kind::Integral if slot >= 2 => Font::Small,
                    Kind::Sum | Kind::Product | Kind::Limit if slot >= 1 => Font::Small,
                    _ => font,
                };
                let wrap = *kind == Kind::Fraction && next_wraps(row, index);
                let close_length = closing(*kind, boxes, wrap).chars().count();
                let mut box_offsets = Vec::with_capacity(boxes.len());
                let mut at = item_start;
                for (slot, box_row) in boxes.iter().enumerate() {
                    at += before(*kind, boxes, wrap, slot);
                    box_offsets.push(at);
                    at += written_len(box_row);
                }
                let whole = selection.is_some_and(|(from, to)| from <= item_start && item_end <= to);
                let mut marked = whole
                    || overlaps(selection, item_start, box_offsets[0])
                    || overlaps(selection, item_end.saturating_sub(close_length), item_end);
                for slot in 1..boxes.len() {
                    let length = before(*kind, boxes, wrap, slot);
                    marked |= overlaps(selection, box_offsets[slot] - length, box_offsets[slot]);
                }
                let source = boxes;
                let mut boxes: Vec<Laid> = (0..boxes.len())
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
                    .collect();
                let plain = |slot: usize, font: Font| {
                    lay(&source[slot], font, None, style, true, None, 0)
                };
                if is_grid(*kind) {
                    part.grid(boxes, columns(*kind, source), *kind, style.text);
                    boxes = vec![Laid::default()];
                }
                let last = matches!(
                    kind,
                    Kind::Fraction | Kind::Root | Kind::Log | Kind::Choose | Kind::Arrange
                );
                let content = if last { boxes.pop() } else { None };
                let content = content.unwrap_or_else(|| boxes.remove(0));
                let mut boxes = boxes.into_iter();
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
                        let (top, bottom) = (top - 3, bottom);
                        let tick = bottom - 6;
                        part.fill(x, tick + 1, 1, 1, style.text);
                        part.stroke((x + 1, tick), (x + 4, bottom), 0.8, style.text);
                        part.stroke((x + 4, bottom), (x + 8, top), 0.5, style.text);
                        part.fill(x + 8, top, content.width + 3, 1, style.text);
                        if let Some(degree) = degree {
                            let y = tick - 1 - degree.below;
                            part.put(degree, 0, y);
                        }
                        part.width = x + 12 + content.width;
                        part.put(content, x + 9, 0);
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
                        part.brackets(content, line, font, style.text, close);
                    }
                    Kind::Matrix(_) | Kind::List => {}
                    Kind::Floor | Kind::Ceil => {
                        let foot = if *kind == Kind::Floor { bottom - 1 } else { top };
                        part.fill(1, top, 1, bottom - top, style.text);
                        part.fill(1, foot, 4, 1, style.text);
                        part.fill(content.width + 8, top, 1, bottom - top, style.text);
                        part.fill(content.width + 5, foot, 4, 1, style.text);
                        part.width = content.width + 10;
                        part.put(content, 5, 0);
                    }
                    Kind::Conjugate => {
                        part.fill(0, top - 1, content.width, 1, style.text);
                        part.width = content.width + 1;
                        part.above = -top + 2;
                        part.put(content, 0, 0);
                    }
                    Kind::Choose => {
                        let above = boxes.next().unwrap();
                        let width = above.width.max(content.width);
                        let mut column = Laid {
                            width,
                            ..Laid::default()
                        };
                        let (x, y) = ((width - above.width) / 2, -1 - above.below);
                        column.put(above, x, y);
                        let (x, y) = ((width - content.width) / 2, content.above);
                        column.put(content, x, y);
                        part.brackets(column, line, font, style.text, style.text);
                    }
                    Kind::Arrange => {
                        let above = boxes.next().unwrap();
                        (part.above, part.below) = (line / 2, line - line / 2);
                        let (x, y) = (above.width + 1, 1 - above.below);
                        part.put(above, 0, y);
                        let x = x + part.text('P', x, font, style.text) + 1;
                        let y = content.above - 1;
                        part.width = x + content.width;
                        part.put(content, x, y);
                    }
                    Kind::Derivative | Kind::DerivativeAt | Kind::NthDerivative => {
                        let variable = boxes.next().unwrap();
                        let mut over = Laid::word("d", font, style.text);
                        let mut under = Laid::word("d", font, style.text);
                        under.join(variable, 0);
                        if *kind == Kind::NthDerivative {
                            let order = boxes.next().unwrap();
                            over.join(order, -4);
                            under.join(plain(2, Font::Small), -4);
                        }
                        let width = over.width.max(under.width) + 2;
                        part.fill(1, 0, width - 1, 1, style.text);
                        let (x, y) = ((width - over.width) / 2 + 1, 1 - over.below);
                        part.put(over, x, y);
                        let (x, y) = ((width - under.width) / 2 + 1, 1 + under.above);
                        part.put(under, x, y);
                        part.width = width + 2;
                        let mut argument = Laid::default();
                        argument.brackets(content, line, font, style.text, style.text);
                        part.join(argument, 0);
                        if *kind == Kind::DerivativeAt {
                            let mut place = plain(1, Font::Small);
                            place.join(Laid::word("=", Font::Small, style.text), 0);
                            place.join(boxes.next().unwrap(), 0);
                            let (top, bottom) = (-part.above, part.below);
                            part.fill(part.width + 1, top, 1, bottom - top, style.text);
                            part.width += 3;
                            let y = bottom - place.below;
                            part.join(place, y);
                        }
                    }
                    Kind::Primitive | Kind::Integral => {
                        let variable = boxes.next().unwrap();
                        let (low, high) = (boxes.next(), boxes.next());
                        let (top, bottom) = (top.min(-8) - 2, bottom.max(8) + 2);
                        part.fill(5, top, 2, 1, style.text);
                        part.fill(7, top + 1, 1, 1, style.text);
                        part.fill(4, top + 1, 1, bottom - top - 2, style.text);
                        part.fill(2, bottom - 1, 2, 1, style.text);
                        part.fill(1, bottom - 2, 1, 1, style.text);
                        (part.above, part.below, part.width) = (-top, bottom, 9);
                        let mut limits = 0;
                        if let (Some(low), Some(high)) = (low, high) {
                            limits = low.width.max(high.width) + 1;
                            let (over, under) = (top - 2 + high.above, bottom + 2 - low.below);
                            part.put(high, 9, over);
                            part.put(low, 7, under);
                        }
                        part.width += limits;
                        part.join(content, 0);
                        part.width += 3;
                        part.join(Laid::word("d", font, style.text), 0);
                        part.join(variable, 0);
                    }
                    Kind::Sum | Kind::Product | Kind::Limit => {
                        let variable = boxes.next().unwrap();
                        let mut under = variable;
                        let sign = if *kind == Kind::Limit { "→" } else { "=" };
                        under.join(Laid::word(sign, Font::Small, style.text), 0);
                        under.join(boxes.next().unwrap(), 0);
                        let over = boxes.next();
                        let mut sign = Laid::default();
                        match kind {
                            Kind::Limit => sign = Laid::word("lim", font, style.text),
                            Kind::Sum => {
                                sign.fill(0, -8, 12, 1, style.text);
                                sign.stroke((1, -8), (6, 0), 0.8, style.text);
                                sign.stroke((6, 0), (1, 8), 0.5, style.text);
                                sign.fill(0, 8, 12, 1, style.text);
                                sign.fill(11, -8, 1, 3, style.text);
                                sign.fill(11, 6, 1, 3, style.text);
                                (sign.width, sign.above, sign.below) = (12, 8, 9);
                            }
                            _ => {
                                sign.fill(0, -8, 13, 1, style.text);
                                sign.fill(2, -8, 2, 17, style.text);
                                sign.fill(9, -8, 2, 17, style.text);
                                (sign.width, sign.above, sign.below) = (13, 8, 9);
                            }
                        }
                        let over_width = over.as_ref().map_or(0, |over| over.width);
                        let width = sign.width.max(under.width).max(over_width);
                        let (above, below) = (sign.above, sign.below);
                        let x = (width - sign.width) / 2;
                        part.put(sign, x, 0);
                        let (x, y) = ((width - under.width) / 2, below + under.above - 1);
                        part.put(under, x, y);
                        if let Some(over) = over {
                            let (x, y) = ((width - over.width) / 2, -above - over.below);
                            part.put(over, x, y);
                        }
                        part.width = width + 1;
                        let mut argument = Laid::default();
                        argument.brackets(content, line, font, style.text, style.text);
                        part.join(argument, 0);
                    }
                    Kind::Log => {
                        let base = boxes.next().unwrap();
                        let mut x = 0;
                        for c in "log".chars() {
                            x += part.text(c, x, font, style.text);
                        }
                        let (width, y) = (base.width, base.above - 2);
                        part.put(base, x, y);
                        let mut argument = Laid::default();
                        argument.brackets(content, line, font, style.text, style.text);
                        part.width = x + width + 1 + argument.width;
                        part.put(argument, x + width + 1, 0);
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
        let size = (part.above - y, part.below + y);
        extent = larger(extent, size);
        if let Some(last) = open.last_mut() {
            last.1 = larger(last.1, size);
        }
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
    let mut size = least;
    while let Some((start, inside)) = open.pop() {
        size = larger(size, inside);
        laid.bracket(start, size, true, font, style.text);
        if ghosts {
            let end = laid.width;
            laid.bracket(end, size, false, font, style.faint);
            laid.width += bracket;
        }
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
        write(&parse(text), true, &mut out);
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
            "[[1,2],[3,4]]",
            "[[1],[2],[3]]",
            "{1,2,3}",
            "comb(5,2)+perm(5,2)",
            "deriv(x^(2),x)+deriv(x,x,3)+derivn(x,x,2)",
            "int(x,x)+int(x,x,0,1)",
            "sum(n,n,1,5)*prod(n,n,1,5)",
            "lim((1)/(x),x,inf)",
            "floor(x)+ceil(x)+conj(i)+abs(x)",
            "xint(x,x,0,1)",
            "gcd(4,6)",
            "det([[1,2],[3,4]])",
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

    fn typed(keys: &[&str]) -> Editor {
        let mut editor = Editor::default();
        for key in keys {
            editor.type_str(key);
        }
        editor
    }

    #[test]
    fn brackets_match_and_fill_in() {
        for (keys, raw, text) in [
            (&["(", "1", "+", "2"][..], "(1+2", "(1+2)"),
            (&["1", "+", "2", ")"], "1+2)", "(1+2)"),
            (&["(", "1", ")", "*", "3"], "(1)*3", "(1)*3"),
            (&["ln(", "2", ")", "+", "(", "(", "3"], "ln(2)+((3", "ln(2)+((3))"),
            (&["(", "x", "^", "2", ")", "+", "1"], "(x^(2))+1", "(x^(2))+1"),
            (&["2", "^", "3", ")"], "2^(3))", "2^((3))"),
            (&["(", "1", "+", "2", ")", "/", "3"], "(1+2)/(3)", "(1+2)/(3)"),
            (&["2", "(", "1", "/", "3", ")"], "2((1)/(3))", "2((1)/(3))"),
            (&["[", "gcd(", "4", ",", "6", ")", ",", "1"], "[gcd(4,6),1]", "[gcd(4,6),1]"),
        ] {
            let editor = typed(keys);
            if text != "2^((3))" {
                assert_eq!(editor.raw_text(), raw);
            }
            assert_eq!(editor.text(), text);
        }
    }

    #[test]
    fn a_whole_expression_is_replaced_or_kept() {
        let mut editor = Editor::from("1/2+3");
        editor.select_all();
        assert_eq!(editor.selected_text().as_deref(), Some("(1)/(2)+3"));
        let mut kept = Editor::from("12");
        kept.select_all();
        kept.step_horizontal(false, false);
        kept.type_str("5");
        assert_eq!(kept.text(), "152");
        editor.type_str("7");
        assert_eq!(editor.text(), "7");
    }

    #[test]
    fn typing_steps_over_what_is_there() {
        let mut editor = Editor::default();
        editor.insert("gcd(,)");
        for key in ["4", ",", "6", ")", "+", "1"] {
            editor.type_str(key);
        }
        assert_eq!(editor.raw_text(), "gcd(4,6)+1");
    }

    #[test]
    fn brackets_are_deleted_one_at_a_time() {
        let mut editor = typed(&["(", "1", ")"]);
        editor.backspace();
        assert_eq!(editor.raw_text(), "(1");
        editor.backspace();
        editor.backspace();
        assert_eq!(editor.text(), "");
        let mut editor = typed(&["(", "1", "+", "2", ")", "3"]);
        editor.step_horizontal(false, true);
        editor.step_horizontal(false, true);
        assert_eq!(editor.selected_text().as_deref(), Some(")3"));
        assert!(editor.delete_selection());
        assert_eq!((editor.raw_text(), editor.text()), ("(1+2".into(), "(1+2)".into()));
        let mut editor = typed(&["2", "+", "3"]);
        editor.home(false);
        editor.type_str("(");
        assert_eq!(editor.text(), "(2+3)");
    }

    #[test]
    fn a_matrix_grows_and_trims() {
        let mut editor = Editor::default();
        for key in ["[", "1", ",", "2", ",", "3"] {
            editor.type_str(key);
        }
        assert_eq!(editor.text(), "[1,2,3]");
        assert!(editor.vertical(false));
        editor.type_str("4");
        assert_eq!(editor.text(), "[[1,2,3],[,,4]]");
        editor.type_str("]");
        editor.type_str("+1");
        assert_eq!(editor.text(), "[[1,2,3],[,,4]]+1");
        assert!(matches!(&editor.root[0], Item::Node(Kind::Matrix(3), boxes) if boxes.len() == 6));
        let mut editor = Editor::default();
        for key in ["{", "1", ",", "2", "}", "A", "[", "1", "]"] {
            editor.type_str(key);
        }
        assert_eq!(editor.text(), "{1,2}A[1]");
    }

    #[test]
    fn snippets_open_in_their_first_box() {
        for (snippet, typed, text) in [
            ("comb(,)", "5", "comb(5,)"),
            ("int(,x,,)", "x", "int(x,x,,)"),
            ("logb(", "2", "logb(2,)"),
            ("sinh()", "x", "sinh(x)"),
            ("gcd(,)", "4", "gcd(4,)"),
            ("rev(,x,,)", "x", "rev(x,x,,)"),
            ("det()", "x", "det(x)"),
            ("[[,],[,]]", "7", "[7]"),
            ("!", "", "!"),
            ("u(n+1)", "+1", "u(n+1)+1"),
        ] {
            let mut editor = Editor::default();
            editor.insert(snippet);
            editor.type_str(typed);
            assert_eq!(editor.text(), text, "{snippet}");
        }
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
