// SPDX-License-Identifier: GPL-3.0-only
//! [Eigenmath](https://github.com/georgeweigt/eigenmath) (BSD-2-Clause, vendor/eigenmath),
//! the computer algebra system used by LibreCalc.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

use alloc::string::String;
use librecalc_math::{AngleMode, MathErr};

#[cfg(any(not(target_os = "none"), feature = "shared-library"))]
mod cas;
#[cfg(any(not(target_os = "none"), feature = "shared-library"))]
mod factor;
#[cfg(all(target_os = "none", feature = "shared-library"))]
mod libc;
#[cfg(any(not(target_os = "none"), feature = "shared-library"))]
mod limit;
#[cfg(any(not(target_os = "none"), feature = "shared-library"))]
mod solve;
#[cfg(any(not(target_os = "none"), feature = "shared-library"))]
mod syntax;

macro_rules! library {
    ($($(#[$doc:meta])* fn $name:ident($($arg:ident: $ty:ty),*) $(-> $ret:ty)? $body:block)*) => {
        $(
            $(#[$doc])*
            #[cfg(any(not(target_os = "none"), feature = "shared-library"))]
            #[cfg_attr(target_os = "none", unsafe(export_name = concat!("librecalc_cas_", stringify!($name))))]
            pub extern "Rust" fn $name($($arg: $ty),*) $(-> $ret)? $body

            $(#[$doc])*
            #[cfg(all(target_os = "none", not(feature = "shared-library")))]
            pub fn $name($($arg: $ty),*) $(-> $ret)? {
                unsafe extern "Rust" {
                    #[link_name = concat!("librecalc_cas_", stringify!($name))]
                    fn shared($($arg: $ty),*) $(-> $ret)?;
                }
                unsafe { shared($($arg),*) }
            }
        )*
    };
}

library! {
    /// Sets how `eval` reads trigonometric functions. Eigenmath itself only knows radians.
    fn set_angle_mode(angle: AngleMode) {
        cas::set_angle_mode(angle)
    }

    /// Evaluates `input`, written in Calcul's syntax, and writes the exact result in Calcul's
    /// notation to `out`.
    fn eval(input: &str, out: &mut [u8]) -> Result<usize, MathErr> {
        cas::eval(input, out)
    }

    /// Stores `value` (Calcul's syntax, a result of `eval` for example) in the variable
    /// `name`, for later evaluations.
    fn assign(name: &str, value: &str) -> Result<(), MathErr> {
        cas::assign(name, value)
    }

    /// Converts Eigenmath's printed notation to Calcul's.
    fn from_eigenmath(text: &str) -> String {
        syntax::from_eigenmath(text)
    }

    /// Whether a result (Calcul's notation) still contains variables.
    fn has_variables(result: &str) -> bool {
        syntax::has_variables(result)
    }
}
