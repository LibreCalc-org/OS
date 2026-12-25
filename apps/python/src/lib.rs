// SPDX-License-Identifier: GPL-3.0-only
#![no_std]

extern crate alloc;

mod canvas;
mod console;
mod editor;
mod keys;
mod plot;
mod port;
mod scripts;
mod transfer;
mod turtle;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use console::{Kind, Style};
use editor::Editor;
use graphite_ui::color::{NEUTRAL_600, RED_500};
use graphite_ui::{Font, Icon, Ui};
use librecalc_abi::setting;
use librecalc_i18n::Lang;
use n0120_hardware::keyboard::Key;
use port::Outcome;

librecalc_abi::app!(
    "apps.python",
    main,
    graphite_ui::app_icon(Icon::SquareTerminal, NEUTRAL_600)
);

const PROMPT: &str = ">>> ";
const MORE: &str = "... ";

enum Screen {
    Scripts,
    Name {
        name: String,
        renaming: Option<String>,
        error: Option<&'static str>,
    },
    Editor {
        file: String,
        editor: Editor,
    },
    Shell,
}

#[derive(Clone)]
enum Popup {
    None,
    Options(String),
    Delete(String),
    Toolbox,
    Category(usize),
    Unsaved { message: &'static str, home: bool },
}

#[derive(Default)]
struct Shell {
    input: Editor,
    block: String,
    scroll: usize,
    history: Vec<String>,
    /// How far back in `history` ↑ went: 0 for `draft`, the line being typed.
    recalled: usize,
    draft: String,
}

impl Shell {
    fn prompt(&self) -> &'static str {
        if self.block.is_empty() { PROMPT } else { MORE }
    }

    fn submit(&mut self) {
        let mut line = self.input.text();
        if line.trim().is_empty() {
            line.clear();
        } else if self.history.last() != Some(&line) {
            self.history.push(line.clone());
        }
        self.recalled = 0;
        console::print(&format!("{}{line}\n", self.prompt()), Kind::Input);
        if !self.block.is_empty() {
            self.block.push('\n');
        }
        self.block.push_str(&line);
        if port::needs_more(&self.block) {
            self.input = Editor::new(&next_indent(&line)).end();
            return;
        }
        self.input = Editor::default();
        let source = core::mem::take(&mut self.block);
        if !source.trim().is_empty() {
            run(&source, true, "");
        }
    }

    /// Steps `step` commands back in the history (forward when negative).
    fn recall(&mut self, step: isize) {
        let Some(recalled) = self
            .recalled
            .checked_add_signed(step)
            .filter(|&recalled| recalled <= self.history.len())
        else {
            return;
        };
        if self.recalled == 0 {
            self.draft = self.input.text();
        }
        self.recalled = recalled;
        let text = match recalled {
            0 => core::mem::take(&mut self.draft),
            _ => self.history[self.history.len() - recalled].clone(),
        };
        self.input = Editor::new(&text).end();
    }
}

fn run(source: &str, repl: bool, name: &str) -> Outcome {
    if !name.is_empty() {
        console::print(&format!("▶ {name}\n"), Kind::Note);
    }
    console::draw_live(None);
    let outcome = port::exec(source, repl, name);
    canvas::finish();
    outcome
}

/// What the editor saves. The store holds no empty scripts.
fn source(editor: &Editor) -> String {
    let mut source = editor.text();
    if source.is_empty() {
        source.push('\n');
    }
    source
}

fn next_indent(line: &str) -> String {
    let mut indent: String = line
        .chars()
        .take_while(|c| editor::BLANK.contains(c))
        .collect();
    if line.trim_end().ends_with(':') {
        indent.push_str("    ");
    }
    indent
}

fn main() -> u32 {
    let s = Lang::current();
    let ready = port::init().is_ok();
    if !ready {
        console::print(&format!("{}\n", s.t("python.no_memory")), Kind::Error);
    }
    let font = match librecalc_abi::setting(setting::PYTHON_FONT) {
        Ok(1) => Font::CodeSmall,
        _ => Font::Code,
    };
    let mut screen = Screen::Scripts;
    let mut popup = Popup::None;
    let mut shell = Shell::default();
    let mut files = scripts::list();
    let mut toolbox_focus = 0;

    graphite_ui::run(|ui| {
        let style = Style {
            theme: ui.theme,
            font,
        };
        console::STYLE.with(|current| *current = style);
        let idle = matches!(popup, Popup::None);
        let mut next = None;
        let mut target = None;
        if let (true, Screen::Editor { file, editor }) = (ui.leaving(), &screen)
            && let Err(error) = scripts::save(file, &source(editor))
        {
            ui.stay();
            popup = Popup::Unsaved {
                message: scripts::error_message(error),
                home: true,
            };
        }
        {
            let listening = idle && matches!(screen, Screen::Scripts | Screen::Shell);
            let (action, wait) = transfer::poll(!listening);
            ui.repaint_after(wait);
            match action {
                transfer::Action::None => {}
                transfer::Action::Changed => files = scripts::list(),
                transfer::Action::Run(file) if ready => {
                    files = scripts::list();
                    run(&scripts::load(&file).unwrap_or_default(), false, &file);
                    next = Some(Screen::Shell);
                    ui.repaint_all();
                }
                transfer::Action::Run(_) => {}
            }
        }

        match &mut screen {
            Screen::Scripts => {
                if idle && ui.take(Key::Back) {
                    let _ = librecalc_abi::exit(0);
                }
                ui.status_bar(s.t("apps.python"));
                ui.column()
                    .scroll()
                    .grow(1)
                    .padding(10, 4)
                    .gap(6)
                    .show(|ui| {
                        for file in &files {
                            ui.list_row(Icon::FileCode, file, "")
                                .on_click(|| popup = Popup::Options(file.clone()));
                        }
                        ui.list_row(Icon::Plus, s.t("python.new_script"), "")
                            .on_click(|| {
                                next = Some(Screen::Name {
                                    name: String::new(),
                                    renaming: None,
                                    error: None,
                                })
                            });
                        ui.list_row(Icon::SquareTerminal, s.t("python.shell"), "")
                            .on_click(|| next = Some(Screen::Shell));
                    });
            }
            Screen::Name {
                name,
                renaming,
                error,
            } => {
                ui.status_bar(s.t("python.name_title"));
                if idle && ui.take(Key::Back) {
                    next = Some(Screen::Scripts);
                } else if idle && (ui.take(Key::EXE) || ui.take(Key::OK)) {
                    match name_script(name, renaming.as_deref(), &files) {
                        Ok((file, editor)) => {
                            files = scripts::list();
                            next = Some(match editor {
                                Some(editor) => Screen::Editor { file, editor },
                                None => Screen::Scripts,
                            });
                        }
                        Err(problem) => *error = Some(problem),
                    }
                }
                let secondary = ui.theme.secondary;
                ui.column().padding(12, 8).gap(8).show(|ui| {
                    ui.text(s.t("python.name_hint"))
                        .font(Font::Small)
                        .color(secondary);
                    ui.text_field("snake", name).on_change(|changed| {
                        if changed.strip_suffix(".py").unwrap_or(&changed).len()
                            <= scripts::MAX_NAME
                        {
                            *name = changed;
                        }
                        *error = None;
                    });
                    if let Some(problem) = error {
                        ui.text(s.t(problem)).font(Font::Small).color(RED_500);
                    }
                });
            }
            Screen::Editor { file, editor } => {
                ui.status_bar(file);
                if idle {
                    if let Some(text) = keys::typed(ui) {
                        editor.insert(text);
                    } else if let Some(pasted) = ui.take_paste() {
                        editor.insert(&pasted);
                    } else if ui.take(Key::EXE) || ui.take(Key::OK) {
                        editor.newline();
                    } else if ui.take(Key::Backspace) {
                        match ui.held(Key::ShiftOn) {
                            true => editor.clear_line(),
                            false => editor.backspace(),
                        }
                    } else if ui.take(Key::Left) {
                        editor.left();
                    } else if ui.take(Key::Right) {
                        editor.right();
                    } else if ui.take(Key::Up) {
                        editor.vertical(false, ui.held(Key::ShiftOn));
                    } else if ui.take(Key::Down) {
                        editor.vertical(true, ui.held(Key::ShiftOn));
                    } else if ui.take(Key::Toolbox) {
                        popup = Popup::Toolbox;
                    } else if ui.pressed(Key::Var) || ui.pressed(Key::Back) {
                        // Both save; Var then runs the script in the shell.
                        let run_it = ui.take(Key::Var);
                        ui.take(Key::Back);
                        let source = source(editor);
                        match scripts::save(file, &source) {
                            Ok(()) if run_it && ready => {
                                run(&source, false, file);
                                next = Some(Screen::Shell);
                                ui.repaint_all();
                            }
                            Ok(()) => next = Some(Screen::Scripts),
                            Err(error) => {
                                popup = Popup::Unsaved {
                                    message: scripts::error_message(error),
                                    home: false,
                                }
                            }
                        }
                    }
                }
                let hints = graphite_ui::text_size("Var", Font::SmallStrong).height + 12;
                let height = console::HEIGHT - hints;
                ui.shapes(console::WIDTH, height, editor.commands(style, height));
                ui.hints(&[
                    ("Toolbox", s.t("python.insert")),
                    ("Var", s.t("python.run")),
                    ("Back", s.t("python.save")),
                ]);
                target = Some(editor);
            }
            Screen::Shell => {
                ui.status_bar(s.t("python.shell"));
                if idle {
                    shell_keys(
                        ui,
                        &mut shell,
                        ready,
                        &mut popup,
                        &mut next,
                        console::rows(style),
                    );
                }
                let line = format!("{}{}", shell.prompt(), shell.input.text());
                let live = (
                    Kind::Input,
                    line.as_str(),
                    PROMPT.len() + shell.input.cursor(),
                );
                let commands = console::commands(Some(live), &mut shell.scroll, style);
                ui.shapes(console::WIDTH, console::HEIGHT, commands);
                target = Some(&mut shell.input);
            }
        }

        match popup.clone() {
            Popup::None => {}
            Popup::Options(file) => {
                let items = [
                    s.t("python.run"),
                    s.t("python.edit"),
                    s.t("python.rename"),
                    s.t("python.delete"),
                ];
                ui.menu(&file, &items).on_change(|picked| {
                    popup = Popup::None;
                    match picked {
                        Some(0) if ready => {
                            let source = scripts::load(&file).unwrap_or_default();
                            run(&source, false, &file);
                            next = Some(Screen::Shell);
                            ui.repaint_all();
                        }
                        Some(1) => {
                            let source = scripts::load(&file).unwrap_or_default();
                            next = Some(Screen::Editor {
                                file,
                                editor: Editor::new(&source),
                            });
                        }
                        Some(2) => {
                            let name = String::from(file.strip_suffix(".py").unwrap_or(&file));
                            next = Some(Screen::Name {
                                name,
                                renaming: Some(file),
                                error: None,
                            });
                        }
                        Some(3) => popup = Popup::Delete(file),
                        _ => {}
                    }
                });
            }
            Popup::Delete(file) => {
                let title = s.t("python.delete_title").replace("{file}", &file);
                let buttons = [s.t("python.cancel"), s.t("python.delete")];
                ui.dialog(&title, s.t("python.delete_message"), &buttons)
                    .on_change(|picked| {
                        popup = Popup::None;
                        if picked == 1 {
                            scripts::delete(&file);
                            files = scripts::list();
                        }
                    });
            }
            Popup::Unsaved { message, home } => {
                let buttons = [s.t("python.cancel"), s.t("python.discard")];
                ui.dialog(s.t("python.not_saved"), s.t(message), &buttons)
                    .on_change(|picked| {
                        popup = Popup::None;
                        match picked {
                            1 if home => ui.exit(0),
                            1 => next = Some(Screen::Scripts),
                            _ => {}
                        }
                    });
            }
            Popup::Toolbox => {
                let mut picked_category = false;
                ui.menu(s.t("python.toolbox"), s.list("python.toolbox_categories"))
                    .on_change(|picked| {
                        picked_category = picked.is_some();
                        popup = picked.map_or(Popup::None, Popup::Category);
                    });
                if picked_category {
                    toolbox_focus = ui.focus;
                    ui.set_focus(0);
                }
            }
            Popup::Category(index) => {
                let labels: Vec<&str> = keys::TOOLBOX[index]
                    .iter()
                    .map(|snippet| keys::label(snippet))
                    .collect();
                ui.menu(s.list("python.toolbox_categories")[index], &labels)
                    .on_change(|picked| {
                        popup = Popup::None;
                        match (picked, target.as_mut()) {
                            (None, _) => popup = Popup::Toolbox,
                            (Some(item), Some(target)) => target.insert(keys::TOOLBOX[index][item]),
                            _ => {}
                        }
                    });
                if matches!(popup, Popup::Toolbox) {
                    ui.set_focus(toolbox_focus);
                }
            }
        }

        if let Some(screen_next) = next {
            screen = screen_next;
            ui.set_focus(0);
        }
    })
}

fn shell_keys(
    ui: &mut Ui,
    shell: &mut Shell,
    ready: bool,
    popup: &mut Popup,
    next: &mut Option<Screen>,
    page: usize,
) {
    let shift = ui.held(Key::ShiftOn);
    // SHIFT + ↑↓ scroll a page; any other key returns to the bottom.
    if shift && ui.take(Key::Up) {
        shell.scroll += page;
        return;
    } else if shift && ui.take(Key::Down) {
        shell.scroll = shell.scroll.saturating_sub(page);
        return;
    }
    if let Some(text) = keys::typed(ui) {
        shell.input.insert(text);
    } else if let Some(pasted) = ui.take_paste() {
        shell.input.insert(pasted.lines().next().unwrap_or(""));
    } else if ui.take(Key::EXE) || ui.take(Key::OK) {
        if ready {
            shell.submit();
            ui.repaint_all();
        }
    } else if ui.take(Key::Backspace) {
        match shift {
            true => shell.input.clear_line(),
            false => shell.input.backspace(),
        }
    } else if ui.take(Key::Left) {
        shell.input.left();
    } else if ui.take(Key::Right) {
        shell.input.right();
    } else if ui.take(Key::Up) {
        shell.recall(1);
    } else if ui.take(Key::Down) {
        shell.recall(-1);
    } else if ui.take(Key::Toolbox) {
        *popup = Popup::Toolbox;
    } else if ui.take(Key::Back) {
        *next = Some(Screen::Scripts);
    } else {
        return;
    }
    shell.scroll = 0;
}

fn name_script(
    name: &str,
    renaming: Option<&str>,
    files: &[String],
) -> Result<(String, Option<Editor>), &'static str> {
    let file = scripts::file_name(name.trim()).ok_or("python.invalid_name")?;
    if Some(file.as_str()) == renaming {
        return Ok((file, None));
    }
    if files.contains(&file) {
        return Err("python.name_taken");
    }
    match renaming {
        Some(old) => {
            scripts::rename(old, &file).map_err(scripts::error_message)?;
            Ok((file, None))
        }
        None => {
            scripts::save(&file, scripts::TEMPLATE).map_err(scripts::error_message)?;
            Ok((file, Some(Editor::new(scripts::TEMPLATE).end())))
        }
    }
}
