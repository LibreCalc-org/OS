// SPDX-License-Identifier: GPL-3.0-only
//! Tests run on the host: `cargo test -p librecalc-numeric --target x86_64-unknown-linux-gnu`.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod expr;
mod float;
mod format;
pub mod roots;
pub mod solve;
pub mod special;

pub use expr::{Angle, Error, Expr, Names, expand, parse, value_of};
pub use float::{Float, parse_float};
pub use format::{Notation, format, round_decimals};

#[librecalc_shared::shared("librecalc_sort_f64")]
pub fn sort_f64(values: &mut [f64]) {
    values.sort_by(f64::total_cmp);
}
