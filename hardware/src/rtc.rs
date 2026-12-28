// SPDX-License-Identifier: GPL-3.0-only

// Registres PWR, RCC et RTC du STM32H725
const PWR_CR1: *mut u32 = 0x5802_4800 as *mut u32;
const RCC_CSR: *mut u32 = 0x5802_4474 as *mut u32;
const RCC_BDCR: *mut u32 = 0x5802_4470 as *mut u32;
const RCC_APB4ENR: *mut u32 = 0x5802_44F4 as *mut u32;

const RTC_TR: *mut u32 = 0x5800_4000 as *mut u32;
const RTC_DR: *mut u32 = 0x5800_4004 as *mut u32;
const RTC_CR: *mut u32 = 0x5800_4008 as *mut u32;
const RTC_ISR: *mut u32 = 0x5800_400C as *mut u32;
const RTC_PRER: *mut u32 = 0x5800_4010 as *mut u32;
const RTC_WPR: *mut u32 = 0x5800_4024 as *mut u32;
const RTC_SSR: *mut u32 = 0x5800_4028 as *mut u32;
const RTC_CALR: *mut u32 = 0x5800_403C as *mut u32;

/// Nominal LSI frequency in mHz. The real one is up to 2 % off, and drifts with temperature.
pub const RTC_RATE: u32 = 32_000_000;
/// The first prescaler divides by 4: the least that lets RTC_CALR speed the clock up.
const PREDIV_A: u32 = 3;

fn to_bcd(val: u32) -> u32 {
    ((val / 10) << 4) | (val % 10)
}

fn from_bcd(bcd: u32) -> u32 {
    ((bcd >> 4) & 0x0F) * 10 + (bcd & 0x0F)
}

/// The ticks per second the calendar counts at a `rate` in mHz, and RTC_CALR for what's left.
/// `ticks` stay as they are if RTC_CALR can make up for them: changing them stops the clock.
fn dividers(rate: u32, ticks: u32) -> (u32, u32) {
    let pulses = |ticks: u32| {
        let wanted = i64::from(ticks) * 4_000;
        (wanted - i64::from(rate)) * (1 << 20) / wanted.max(1)
    };
    let ticks = if pulses(ticks).abs() < 500 {
        ticks
    } else {
        (rate + 2_000) / 4_000
    };
    let calibration = match pulses(ticks) as i32 {
        more @ 1.. => 1 << 15 | (512 - more) as u32,
        fewer => -fewer as u32,
    };
    (ticks, calibration)
}

/// Makes a second last one second, for an LSI that runs at `rate` mHz.
pub fn set_rtc_rate(rate: u32) {
    cortex_m::interrupt::free(|_| unsafe {
        let prescalers = RTC_PRER.read_volatile();
        let current = if prescalers >> 16 == PREDIV_A {
            (prescalers & 0x7FFF) + 1
        } else {
            0
        };
        let (ticks, calibration) = dividers(rate, current);

        RTC_WPR.write_volatile(0xCA);
        RTC_WPR.write_volatile(0x53);
        if ticks != current {
            RTC_ISR.write_volatile(RTC_ISR.read_volatile() | (1 << 7)); // INIT = 1
            while (RTC_ISR.read_volatile() & (1 << 6)) == 0 {} // INITF
            // The manual asks for two separate writes, the synchronous prescaler first.
            RTC_PRER.write_volatile(ticks - 1);
            RTC_PRER.write_volatile(PREDIV_A << 16 | (ticks - 1));
            RTC_ISR.write_volatile(RTC_ISR.read_volatile() & !(1 << 7)); // INIT = 0
        }
        // The previous value may still be pending, for a few LSI cycles.
        for _ in 0..1_000_000 {
            if RTC_ISR.read_volatile() & (1 << 16) == 0 {
                break;
            }
        }
        RTC_CALR.write_volatile(calibration);
        RTC_WPR.write_volatile(0xFF);
    });
}

/// Starts the RTC, using `initial_time` only if the calendar was lost, with the LSI at `rate` mHz.
pub fn initialize_rtc(initial_time: u32, rate: u32) {
    unsafe {
        // 1. Déverrouiller l'accès au domaine Backup (PWR_CR1.DBP = bit 8)
        let cr1 = PWR_CR1.read_volatile();
        PWR_CR1.write_volatile(cr1 | (1 << 8));
        while (PWR_CR1.read_volatile() & (1 << 8)) == 0 {}

        RCC_APB4ENR.write_volatile(RCC_APB4ENR.read_volatile() | (1 << 16));
        let _ = RCC_APB4ENR.read_volatile();

        // 2. Activer l'oscillateur interne LSI (32 kHz) : RCC_CSR.LSION = bit 0
        let csr = RCC_CSR.read_volatile();
        RCC_CSR.write_volatile(csr | 1);
        while (RCC_CSR.read_volatile() & (1 << 1)) == 0 {} // Attendre LSIRDY (bit 1)

        // 3. Sélectionner LSI comme source RTC (RTCSEL = 0b10 aux bits 8..9) et activer RTC (bit 15)
        let bdcr = RCC_BDCR.read_volatile();
        if (bdcr & (1 << 15)) == 0 {
            let clean = bdcr & !(0b11 << 8);
            RCC_BDCR.write_volatile(clean | (0b10 << 8) | (1 << 15));
        }

        RTC_WPR.write_volatile(0xCA);
        RTC_WPR.write_volatile(0x53);

        // INITS reste actif après un redémarrage : préserver l'horloge en cours.
        let lost = (RTC_ISR.read_volatile() & (1 << 4)) == 0;
        if lost {
            let h = to_bcd(((initial_time >> 16) & 0xFF).min(23));
            let m = to_bcd(((initial_time >> 8) & 0xFF).min(59));
            let s = to_bcd((initial_time & 0xFF).min(59));

            RTC_ISR.write_volatile(RTC_ISR.read_volatile() | (1 << 7)); // INIT = 1
            while (RTC_ISR.read_volatile() & (1 << 6)) == 0 {} // Attendre INITF

            RTC_TR.write_volatile((h << 16) | (m << 8) | s);
            RTC_DR.write_volatile(0x0026_2101);

            RTC_ISR.write_volatile(RTC_ISR.read_volatile() & !(1 << 7)); // INIT = 0
        }

        RTC_ISR.write_volatile(RTC_ISR.read_volatile() & !(1 << 5)); // RSF = 0
        if (RTC_CR.read_volatile() & (1 << 5)) == 0 {
            // BYPSHAD = 0
            while (RTC_ISR.read_volatile() & (1 << 5)) == 0 {}
        }
        RTC_WPR.write_volatile(0xFF);
    }
    set_rtc_rate(rate);
}

/// Renvoie l'heure encodée : (heures << 16) | (minutes << 8) | secondes
pub fn get_time() -> u32 {
    unsafe {
        let tr = RTC_TR.read_volatile();
        let _ = RTC_DR.read_volatile(); // Déverrouille les registres shadow
        let hours = from_bcd((tr >> 16) & 0x3F);
        let minutes = from_bcd((tr >> 8) & 0x7F);
        let seconds = from_bcd(tr & 0x7F);
        (hours << 16) | (minutes << 8) | seconds
    }
}

/// Microseconds on the calendar, which goes on in standby.
pub fn calendar_us() -> u64 {
    let (ticks, left, time, date) = unsafe {
        // What was read before standby is still in the shadow registers.
        RTC_WPR.write_volatile(0xCA);
        RTC_WPR.write_volatile(0x53);
        RTC_ISR.write_volatile(RTC_ISR.read_volatile() & !((1 << 7) | (1 << 5)));
        RTC_WPR.write_volatile(0xFF);
        for _ in 0..1_000_000 {
            if RTC_ISR.read_volatile() & (1 << 5) != 0 {
                break;
            }
        }
        // In this order: SSR holds TR and DR until DR is read.
        let left = RTC_SSR.read_volatile() & 0xFFFF;
        let time = RTC_TR.read_volatile();
        let ticks = (RTC_PRER.read_volatile() & 0x7FFF) + 1;
        (ticks, left, time, RTC_DR.read_volatile())
    };
    let seconds = from_bcd(time >> 16 & 0x3F) * 3600
        + from_bcd(time >> 8 & 0x7F) * 60
        + from_bcd(time & 0x7F);
    let (year, month, day) = (
        from_bcd(date >> 16 & 0xFF),
        from_bcd(date >> 8 & 0x1F),
        from_bcd(date & 0x3F),
    );
    let days = days(year, month, day);
    (u64::from(days) * 86_400 + u64::from(seconds)) * 1_000_000
        + u64::from((ticks - 1).saturating_sub(left)) * 1_000_000 / u64::from(ticks)
}

fn days(year: u32, month: u32, day: u32) -> u32 {
    const BEFORE: [u32; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let month = month.clamp(1, 12);
    let leap = u32::from(month > 2 && year.is_multiple_of(4));
    year * 365 + year.div_ceil(4) + BEFORE[month as usize - 1] + leap + day.max(1) - 1
}

pub fn set_time(hours: u32, minutes: u32, seconds: u32) {
    let h = hours.min(23);
    let m = minutes.min(59);
    let s = seconds.min(59);
    let tr = (to_bcd(h) << 16) | (to_bcd(m) << 8) | to_bcd(s);

    unsafe {
        RTC_WPR.write_volatile(0xCA);
        RTC_WPR.write_volatile(0x53);

        RTC_ISR.write_volatile(RTC_ISR.read_volatile() | (1 << 7));
        while (RTC_ISR.read_volatile() & (1 << 6)) == 0 {}

        RTC_TR.write_volatile(tr);

        RTC_ISR.write_volatile(RTC_ISR.read_volatile() & !((1 << 7) | (1 << 5)));
        if (RTC_CR.read_volatile() & (1 << 5)) == 0 {
            // BYPSHAD = 0
            while (RTC_ISR.read_volatile() & (1 << 5)) == 0 {}
        }
        RTC_WPR.write_volatile(0xFF);
    }
}
