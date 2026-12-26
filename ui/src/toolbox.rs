// SPDX-License-Identifier: GPL-3.0-only

use alloc::{format, string::String, vec::Vec};
use librecalc_i18n::Lang;
use librecalc_shared::shared;
use n0120_hardware::keyboard::Key;

use crate::{MenuItem, Ui, shared as store};

const TOP: [&str; 2] = ["logb(", "root("];

const TOOLBOX: [&[&str]; 6] = [
    &[
        "deriv(,x,)",
        "int(,x,,)",
        "sum(,n,,)",
        "prod(,n,,)",
        "derivn(,x,)",
        "tangent(,x,)",
        "lim(,x,)",
        "lim(,x,inf)",
    ],
    &[
        "abs()", "arg()", "Re()", "Im()", "conj()", "polar()", "rect()",
    ],
    &[
        "gcd(,)", "lcm(,)", "comb(,)", "perm(,)", "!", "floor()", "ceil()",
    ],
    &["logb(", "root(", "sinh()", "cosh()", "tanh()", "abs()"],
    &[
        "simplify()",
        "expand()",
        "factor()",
        "solve(,x)",
        "deriv(,x)",
        "int(,x)",
        "taylor(,x,)",
        "solve(,,x,y)",
        "rationalize()",
        "numerator()",
        "denominator()",
        "nroots(,x)",
        "subst(,x,)",
        "float()",
    ],
    &[
        "[[,],[,]]",
        "[[,,],[,,],[,,]]",
        "[,,]",
        "det()",
        "inv()",
        "transpose()",
        "dot(,)",
        "cross(,)",
        "trace()",
        "adj()",
        "unit()",
        "eigenval()",
    ],
];

const EXAMPLES: [&[&str]; 6] = [
    &[
        "deriv(f(x),x,a)",
        "int(f(x),x,a,b)",
        "sum(f(n),n,a,b)",
        "prod(f(n),n,a,b)",
        "derivn(f(x),x,n)",
        "tangent(f(x),x,a)",
        "lim(f(x),x,a)",
        "lim(f(x),x,∞)",
    ],
    &[
        "abs(z)", "arg(z)", "Re(z)", "Im(z)", "conj(z)", "polar(z)", "rect(z)",
    ],
    &[
        "gcd(a,b)",
        "lcm(a,b)",
        "comb(n,k)",
        "perm(n,k)",
        "n!",
        "floor(x)",
        "ceil(x)",
    ],
    &[
        "logb(b,x)",
        "root(n,x)",
        "sinh(x)",
        "cosh(x)",
        "tanh(x)",
        "abs(x)",
    ],
    &[
        "simplify(f)",
        "expand(f)",
        "factor(f)",
        "solve(f=0,x)",
        "deriv(f(x),x)",
        "int(f(x),x)",
        "taylor(f,x,n)",
        "solve(f=0,g=0,x,y)",
        "rationalize(f)",
        "numerator(f)",
        "denominator(f)",
        "nroots(p,x)",
        "subst(f,x,a)",
        "float(f)",
    ],
    &[
        "[[a,b],[c,d]]",
        "[[a,b,c],[d,e,f],[g,h,i]]",
        "[a,b,c]",
        "det(M)",
        "inv(M)",
        "transpose(M)",
        "dot(A,B)",
        "cross(u,v)",
        "trace(M)",
        "adj(M)",
        "unit(n)",
        "eigenval(M)",
    ],
];

const NUMERIC: [&str; 13] = [
    "abs", "gcd", "lcm", "comb", "perm", "!", "floor", "ceil", "logb", "root", "sinh", "cosh",
    "tanh",
];

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Top,
    Category(usize),
    Variables,
}

#[derive(Clone, Copy, Default)]
pub struct Toolbox(Option<Page>);

fn works(snippet: &str, algebra: bool) -> bool {
    algebra || NUMERIC.contains(&snippet.split('(').next().unwrap_or(""))
}

impl Toolbox {
    pub fn is_open(self) -> bool {
        self.0.is_some()
    }

    #[shared("librecalc_ui_toolbox_keys", Toolbox)]
    pub fn keys(&mut self, ui: &mut Ui) {
        if ui.held(Key::ShiftOn) || ui.held(Key::AlphaOn) || ui.held(Key::AlphaLock) {
            return;
        }
        if ui.take(Key::Toolbox) {
            self.0 = Some(Page::Top);
        } else if ui.take(Key::Var) {
            self.0 = Some(Page::Variables);
        }
    }

    #[shared("librecalc_ui_toolbox", Toolbox)]
    pub fn show(&mut self, ui: &mut Ui, algebra: bool, extras: &[(&str, &str)]) -> Option<String> {
        let s = Lang::current();
        let page = self.0?;
        if page == Page::Variables {
            return self.variables(ui, s);
        }
        let categories = s.list("calculation.toolbox_categories");
        let labels = s.lists("calculation.toolbox_items");
        let category = |index: usize| -> Vec<(MenuItem, &str)> {
            (0..TOOLBOX[index].len())
                .filter(|&item| works(TOOLBOX[index][item], algebra))
                .map(|item| {
                    let example = EXAMPLES[index][item];
                    let label = labels[index][item];
                    (MenuItem::math(example, label), TOOLBOX[index][item])
                })
                .collect()
        };
        let shown: Vec<usize> = (0..TOOLBOX.len())
            .filter(|&index| !category(index).is_empty())
            .collect();
        let first = ui.focusables;
        match page {
            Page::Category(index) => {
                let (items, snippets): (Vec<_>, Vec<_>) = category(index).into_iter().unzip();
                let picked = ui.menu_of(categories[index], &items).0?;
                let Some(item) = picked else {
                    self.0 = Some(Page::Top);
                    let row = shown.iter().position(|&at| at == index).unwrap_or(0);
                    ui.focus_menu(first + extras.len() + TOP.len() + row);
                    return None;
                };
                self.0 = None;
                Some(snippets[item].into())
            }
            _ => {
                let extra = |&(label, snippet): &(&str, &str)| match label == snippet {
                    true => MenuItem::math(snippet, ""),
                    false => MenuItem::text(label),
                };
                let mut items: Vec<MenuItem> = extras.iter().map(extra).collect();
                for (index, example) in EXAMPLES[3][..TOP.len()].iter().enumerate() {
                    items.push(MenuItem::math(example, labels[3][index]));
                }
                items.extend(
                    shown
                        .iter()
                        .map(|&index| MenuItem::submenu(categories[index])),
                );
                let functions = extras.iter().map(|extra| extra.1).chain(TOP);
                let functions: Vec<&str> = functions.collect();
                let picked = ui.menu_of(s.t("calculation.toolbox"), &items).0?;
                self.0 = None;
                let item = picked?;
                if let Some(function) = functions.get(item) {
                    return Some((*function).into());
                }
                self.0 = Some(Page::Category(shown[item - functions.len()]));
                ui.focus_menu(first);
                None
            }
        }
    }

    fn variables(&mut self, ui: &mut Ui, s: Lang) -> Option<String> {
        let mut items: Vec<(String, String)> = store::functions()
            .into_iter()
            .map(|(name, text)| (format!("{name}(x) = {text}"), format!("{name}(")))
            .collect();
        let variables = store::variables().into_iter();
        items.extend(variables.map(|(name, value)| (format!("{name} = {value}"), name)));
        let title = s.t("calculation.variables");
        if items.is_empty() {
            if ui
                .dialog(title, s.t("calculation.nothing_stored"), &["OK"])
                .0
                .is_some()
            {
                self.0 = None;
            }
            return None;
        }
        let shown: Vec<MenuItem> = items
            .iter()
            .map(|item| MenuItem::math(&item.0, ""))
            .collect();
        let picked = ui.menu_of(title, &shown).0?;
        self.0 = None;
        Some(items.swap_remove(picked?).1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_function_has_a_label() {
        let labels = Lang::En.lists("calculation.toolbox_items");
        assert_eq!(labels.len(), TOOLBOX.len());
        for (labels, snippets) in labels.iter().zip(TOOLBOX) {
            assert_eq!(labels.len(), snippets.len());
        }
        for (examples, snippets) in EXAMPLES.iter().zip(TOOLBOX) {
            assert_eq!(examples.len(), snippets.len());
        }
        assert!(TOOLBOX[3].starts_with(&TOP));
        assert!(works("root(", false) && !works("deriv(,x)", false));
    }
}
