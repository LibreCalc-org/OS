// SPDX-License-Identifier: GPL-3.0-only
#![no_std]

#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AngleMode {
    Rad = 0,
    Deg = 1,
    Grad = 2,
}

#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MathErr {
    Ok = 0,
    Syntax = 1,
    UndefinedSymbol = 2,
    DomainError = 3,
    DimensionMismatch = 4,
    SingularMatrix = 5,
    OutOfMemory = 6,
    Overflow = 7,
    InvalidArgCount = 8,
    Interrupted = 9,
    ExamMode = 10,
}
