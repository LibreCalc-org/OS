// SPDX-License-Identifier: GPL-3.0-only

use stm32h7::stm32h725;
use usb_device::bus::UsbBusAllocator;

use crate::mcu::{GPIOA, set_field};

pub type UsbBus = synopsys_usb_otg::UsbBus<Usb>;

pub struct Usb {
    ahb_frequency_hz: u32,
}

unsafe impl synopsys_usb_otg::UsbPeripheral for Usb {
    const REGISTERS: *const () = stm32h725::OTG1_HS_GLOBAL::PTR as *const ();
    const HIGH_SPEED: bool = true;
    const FIFO_DEPTH_WORDS: usize = 1024;
    const ENDPOINT_COUNT: usize = 9;

    fn enable() {
        let rcc = unsafe { &*stm32h725::RCC::ptr() };
        rcc.ahb1enr().modify(|_, w| w.usb1otghsen().enabled());
        rcc.ahb1lpenr()
            .modify(|_, w| w.usb1otgulpilpen().disabled());
        let _ = rcc.ahb1enr().read().bits();
    }

    fn ahb_frequency_hz(&self) -> u32 {
        self.ahb_frequency_hz
    }
}

pub fn usb_powered() -> bool {
    let port = unsafe { &*stm32h725::GPIOA::ptr() };
    port.idr().read().bits() & (1 << 9) != 0
}

/// The number of the last frame, up to 2047: a computer starts one every millisecond, timed by
/// its crystal. None while it has the bus suspended.
pub fn usb_frame() -> Option<u32> {
    let status = unsafe { &*stm32h725::OTG1_HS_DEVICE::ptr() }.dsts().read();
    status
        .suspsts()
        .bit_is_clear()
        .then(|| u32::from(status.fnsof().bits()) & 0x7FF)
}

pub fn initialize_usb_hardware() {
    let rcc = unsafe { &*stm32h725::RCC::ptr() };
    let crs = unsafe { &*stm32h725::CRS::ptr() };
    let pwr = unsafe { &*stm32h725::PWR::ptr() };

    rcc.cr().modify(|_, w| w.hsi48on().set_bit());
    while rcc.cr().read().hsi48rdy().bit_is_clear() {}
    rcc.d2ccip2r().modify(|_, w| w.usbsel().hsi48());
    rcc.apb1henr().modify(|_, w| w.crsen().enabled());
    let _ = rcc.apb1henr().read().bits();
    crs.cr()
        .modify(|_, w| w.autotrimen().set_bit().cen().set_bit());

    pwr.cr3().modify(|_, w| w.usb33den().set_bit());
    while pwr.cr3().read().usb33rdy().bit_is_clear() {}

    rcc.ahb4enr().modify(|_, w| w.gpioaen().enabled());
    let _ = rcc.ahb4enr().read().bits();
    set_field(GPIOA, 0x24, 12, 8, 0xAA);
    set_field(GPIOA, 0x00, 22, 4, 0b1010);
    set_field(GPIOA, 0x00, 18, 2, 0);
    set_field(GPIOA, 0x0C, 18, 2, 0);
    <Usb as synopsys_usb_otg::UsbPeripheral>::enable();
}

pub fn initialize_usb(
    ahb_frequency_hz: u32,
    memory: &'static mut [u32; 1024],
) -> UsbBusAllocator<UsbBus> {
    initialize_usb_hardware();
    UsbBus::new(Usb { ahb_frequency_hz }, memory)
}
