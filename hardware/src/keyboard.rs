// SPDX-License-Identifier: GPL-3.0-only

use core::{
    ptr::write_volatile,
    sync::atomic::{AtomicBool, Ordering},
};
use cortex_m::{asm, interrupt, peripheral::NVIC};
use stm32h7::stm32h725::{self, Interrupt};

use crate::{
    flash::detect_pcb_revision,
    mcu::{GPIOA, GPIOC, delay_us, set_field, wait_ready},
    timer::{micros, sleep_until},
};

pub const KEYBOARD_ROWS: [u8; 9] = [1, 0, 2, 3, 6, 7, 8, 10, 15];
pub const KEYBOARD_COLUMNS: [[u8; 6]; 2] = [[1, 2, 3, 4, 5, 6], [1, 9, 11, 4, 5, 6]];
static REVISED: AtomicBool = AtomicBool::new(false);

pub(crate) fn keyboard_columns() -> [u8; 6] {
    KEYBOARD_COLUMNS[usize::from(REVISED.load(Ordering::Relaxed))]
}

pub fn initialize_keyboard() {
    for pin in KEYBOARD_ROWS.map(u32::from) {
        // Open-drain outputs, released (high) until a scan pulls one row low.
        unsafe { write_volatile((GPIOA + 0x18) as *mut u32, 1 << pin) };
        set_field(GPIOA, 0x04, pin, 1, 1);
        set_field(GPIOA, 0x0C, pin * 2, 2, 0);
        set_field(GPIOA, 0x00, pin * 2, 2, 1);
    }
    let revised = detect_pcb_revision().is_some_and(|revision| revision >= 420);
    REVISED.store(revised, Ordering::Relaxed);
    for pin in keyboard_columns().map(u32::from) {
        set_field(GPIOC, 0x0C, pin * 2, 2, 1);
        set_field(GPIOC, 0x00, pin * 2, 2, 0);
    }
    if revised {
        return;
    }

    let rcc = unsafe { &*stm32h725::RCC::ptr() };
    let syscfg = unsafe { &*stm32h725::SYSCFG::ptr() };
    let adc = unsafe { &*stm32h725::ADC3::ptr() };
    let common = unsafe { &*stm32h725::ADC3_COMMON::ptr() };
    let reference = unsafe { &*stm32h725::VREFBUF::ptr() };
    rcc.apb4enr()
        .modify(|_, w| w.syscfgen().enabled().vrefen().enabled());
    rcc.ahb4enr().modify(|_, w| w.adc3en().enabled());
    let _ = rcc.ahb4enr().read().bits();
    // PC2_C/PC3_C are the legacy analog columns; disconnect the digital pads.
    syscfg
        .pmcr()
        .modify(|_, w| w.pc2so().set_bit().pc3so().set_bit());
    if adc.cr().read().adstart().bit() {
        adc.cr().modify(|_, w| w.adstp().set_bit());
        wait_ready("keyboard ADC stop", || !adc.cr().read().adstart().bit());
    }
    if adc.cr().read().aden().bit() {
        adc.cr().modify(|_, w| w.addis().set_bit());
        wait_ready("keyboard ADC disable", || !adc.cr().read().aden().bit());
    }
    // Use the same fixed 4 MHz CSI clock as the battery ADC.
    rcc.cr().modify(|_, w| w.csion().set_bit());
    wait_ready("keyboard ADC clock", || rcc.cr().read().csirdy().bit());
    rcc.d1ccipr().modify(|_, w| w.ckpersel().csi());
    rcc.d3ccipr().modify(|_, w| w.adcsel().per());
    common.ccr().write(|w| unsafe { w.bits(0) });
    reference
        .csr()
        .write(|w| unsafe { w.envr().set_bit().hiz().clear_bit().vrs().bits(0) });
    wait_ready("keyboard voltage reference", || {
        reference.csr().read().vrr().bit()
    });
    adc.cr()
        .modify(|_, w| w.deeppwd().clear_bit().advregen().set_bit());
    delay_us(20);
    adc.cr()
        .modify(|_, w| w.adcaldif().clear_bit().adcal().set_bit());
    wait_ready("keyboard ADC calibration", || {
        !adc.cr().read().adcal().bit()
    });
    delay_us(1);
    adc.ier().write(|w| unsafe { w.bits(0) });
    adc.cfgr().write(|w| unsafe { w.bits(0) }); // 12-bit, single sequence, software trigger.
    adc.cfgr2().write(|w| unsafe { w.bits(0) });
    adc.sqr1()
        .write(|w| unsafe { w.l().bits(1).sq1().bits(0).sq2().bits(1) });
    adc.smpr1()
        .write(|w| w.smp0().cycles2_5().smp1().cycles2_5());
    adc.isr().write(|w| w.adrdy().clear());
    adc.cr().modify(|_, w| w.aden().set_bit());
    wait_ready("keyboard ADC enable", || adc.isr().read().adrdy().bit());
}

pub fn read_keyboard() -> u64 {
    let rows = unsafe { &*stm32h725::GPIOA::ptr() };
    let columns = unsafe { &*stm32h725::GPIOC::ptr() };
    let pins = keyboard_columns();
    let legacy = !REVISED.load(Ordering::Relaxed);
    let mut keys = 0;

    for (row, pin) in KEYBOARD_ROWS.into_iter().enumerate() {
        rows.bsrr().write(|w| unsafe { w.bits(1 << (pin + 16)) });
        delay_us(100);
        let input = columns.idr().read().bits();
        let mut pressed = 0;
        for (column, pin) in pins.into_iter().enumerate() {
            if input & (1 << pin) == 0 {
                pressed |= 1 << column;
            }
        }
        if legacy {
            let low = read_analog_columns();
            set_field(GPIOA, 0x04, u32::from(pin), 1, 0);
            rows.bsrr().write(|w| unsafe { w.bits(1 << pin) });
            delay_us(5);
            let high = read_analog_columns();
            set_field(GPIOA, 0x04, u32::from(pin), 1, 1);
            pressed &= !0b110;
            for (column, (low, high)) in low.into_iter().zip(high).enumerate() {
                if low < 0x400 && high >= 0xc00 {
                    pressed |= 1 << (column + 1);
                }
            }
        }
        keys |= pressed << (row * pins.len());
        rows.bsrr().write(|w| unsafe { w.bits(1 << pin) });
    }

    keys
}

pub fn wait_for_key_or_deadline(deadline: u64, held: bool) {
    // Legacy analog columns and changes to an already-low column need a matrix scan.
    if held || !REVISED.load(Ordering::Relaxed) {
        sleep_until(deadline.min(micros() + 20_000));
        return;
    }

    const IRQS: [Interrupt; 4] = [
        Interrupt::EXTI1,
        Interrupt::EXTI4,
        Interrupt::EXTI9_5,
        Interrupt::EXTI15_10,
    ];
    let pins = keyboard_columns();
    let column_mask = pins.into_iter().fold(0, |mask, pin| mask | (1 << pin));
    let row_mask = KEYBOARD_ROWS
        .into_iter()
        .fold(0, |mask, pin| mask | (1 << pin));
    let exti = unsafe { &*stm32h725::EXTI::ptr() };
    let rows = unsafe { &*stm32h725::GPIOA::ptr() };
    let columns = unsafe { &*stm32h725::GPIOC::ptr() };
    let syscfg = stm32h725::SYSCFG::ptr() as usize;

    // An enabled pending IRQ wakes WFI under PRIMASK, before any handler can run.
    interrupt::free(|_| {
        for pin in pins.map(u32::from) {
            set_field(syscfg, 0x08 + (pin / 4) as usize * 4, (pin % 4) * 4, 4, 2);
        }
        exti.cpupr1().write(|w| unsafe { w.bits(column_mask) });
        for irq in IRQS {
            NVIC::unpend(irq);
            unsafe { NVIC::unmask(irq) };
        }
        exti.ftsr1()
            .modify(|r, w| unsafe { w.bits(r.bits() | column_mask) });
        exti.cpuimr1()
            .modify(|r, w| unsafe { w.bits(r.bits() | column_mask) });

        // Drive every row low so a press in any row pulls down its column.
        rows.bsrr().write(|w| unsafe { w.bits(row_mask << 16) });
        if columns.idr().read().bits() & column_mask == column_mask
            && exti.cpupr1().read().bits() & column_mask == 0
        {
            sleep_until(deadline);
        }

        exti.cpuimr1()
            .modify(|r, w| unsafe { w.bits(r.bits() & !column_mask) });
        exti.ftsr1()
            .modify(|r, w| unsafe { w.bits(r.bits() & !column_mask) });
        rows.bsrr().write(|w| unsafe { w.bits(row_mask) });
        exti.cpupr1().write(|w| unsafe { w.bits(column_mask) });
        asm::dsb();
        for irq in IRQS {
            NVIC::mask(irq);
            NVIC::unpend(irq);
        }
        asm::dsb();
        asm::isb();
    });
}

fn read_analog_columns() -> [u16; 2] {
    let adc = unsafe { &*stm32h725::ADC3::ptr() };
    adc.isr()
        .write(|w| w.eoc().clear().eos().clear().ovr().clear());
    adc.cr().modify(|_, w| w.adstart().set_bit());
    // Not EOC: an interrupt can outlast both conversions, and reading the first clears it.
    wait_ready("keyboard ADC sequence", || adc.isr().read().eos().bit());
    [(); 2].map(|_| adc.dr().read().rdata().bits())
}

#[derive(Clone, Copy)]
pub enum InputMode {
    Text,
    Math,
}

#[derive(Clone, Copy)]
pub struct KeyMapping {
    /// Plain, Shift, Alpha, Shift+Alpha. Empty strings do not type anything.
    pub text: [&'static str; 4],
    /// Plain and Shift in a math editor; Alpha uses the same letters as text fields.
    pub math: [&'static str; 2],
}

macro_rules! keys {
    ($($name:ident = $bit:literal $(=> $typed:expr $(=> $math:expr)?)?,)*) => {
        #[repr(u8)]
        #[derive(Copy, Clone)]
        pub enum Key {
            $($name = $bit,)*
        }
        pub const KEYMAP: [KeyMapping; 64] = {
            let mut table = [KeyMapping { text: [""; 4], math: [""; 2] }; 64];
            $($(
                let text = $typed;
                table[$bit] = KeyMapping { text, math: [text[0], text[1]] };
                $(table[$bit].math = $math;)?
            )?)*
            table
        };
    };
}

keys! {
    Left = 0,
    Up = 1,
    Down = 2,
    Right = 3,
    OK = 4,
    Back = 5,
    Home = 6,
    OnOff = 8,
    Shift = 12,
    Alpha = 13,
    XNT = 14 => ["x", "", ":", ""],
    Var = 15 => ["", "", ";", ""],
    Toolbox = 16 => ["", "", "\"", ""],
    Backspace = 17 => ["", "", "%", ""],
    Exp = 18 => ["e", "[", "a", "A"] => ["e^", "["],
    Ln = 19 => ["", "]", "b", "B"] => ["ln(", "]"],
    Log = 20 => ["", "{", "c", "C"] => ["log(", "{"],
    Imaginary = 21 => ["i", "}", "d", "D"],
    Comma = 22 => [",", "_", "e", "E"],
    Power = 23 => ["^", "", "f", "F"] => ["^", "->"],
    Sin = 24 => ["", "", "g", "G"] => ["sin(", "arcsin("],
    Cos = 25 => ["", "", "h", "H"] => ["cos(", "arccos("],
    Tan = 26 => ["", "", "i", "I"] => ["tan(", "arctan("],
    Pi = 27 => ["", "=", "j", "J"] => ["π", "="],
    Sqrt = 28 => ["", "<", "k", "K"] => ["√", "<"],
    Square = 29 => ["", ">", "l", "L"] => ["^2", ">"],
    Seven = 30 => ["7", "", "m", "M"],
    Eight = 31 => ["8", "", "n", "N"],
    Nine = 32 => ["9", "", "o", "O"],
    LeftParenthesis = 33 => ["(", "", "p", "P"],
    RightParenthesis = 34 => [")", "", "q", "Q"],
    Four = 36 => ["4", "", "r", "R"],
    Five = 37 => ["5", "", "s", "S"],
    Six = 38 => ["6", "", "t", "T"],
    Multiplication = 39 => ["*", "", "u", "U"],
    Division = 40 => ["/", "", "v", "V"],
    One = 42 => ["1", "", "w", "W"],
    Two = 43 => ["2", "", "x", "X"],
    Three = 44 => ["3", "", "y", "Y"],
    Plus = 45 => ["+", "", "z", "Z"],
    Minus = 46 => ["-", "", " ", ""],
    Zero = 48 => ["0", "", "?", ""],
    Dot = 49 => [".", "", "!", ""],
    EE = 50 => ["ᴇ", "ᴇ", "", ""],
    Ans = 51 => ["", "", "", ""] => ["Ans", "Ans"],
    EXE = 52,
    // the kernel reports SHIFT and ALPHA (once or locked) for the presses in each scan.
    // Computer is held while a computer is connected.
    Computer = 60,
    ShiftOn = 61,
    AlphaOn = 62,
    AlphaLock = 63,
}

impl Key {
    pub const fn is_pressed(self, state: u64) -> bool {
        state & (1u64 << self as u8) != 0
    }
}

pub fn text(key: u8, shift: bool, alpha: bool, mode: InputMode) -> Option<&'static str> {
    let mapping = KEYMAP.get(usize::from(key))?;
    let column = usize::from(shift);
    let typed = match (alpha, mode) {
        (true, _) => mapping.text[2 + column],
        (false, InputMode::Text) => mapping.text[column],
        (false, InputMode::Math) => mapping.math[column],
    };
    (!typed.is_empty()).then_some(typed)
}
