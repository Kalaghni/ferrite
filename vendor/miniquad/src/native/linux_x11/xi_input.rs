#![allow(non_upper_case_globals, non_snake_case)]

use super::{
    libx11::{self, Display, Window, _XPrivDisplay},
    xi_input,
};

pub const XIAllDevices: libc::c_int = 0 as libc::c_int;
pub const XI_RawMotion: libc::c_int = 17 as libc::c_int;
pub const XI_RawMotionMask: libc::c_int = (1 as libc::c_int) << XI_RawMotion;

#[derive(Copy, Clone)]
#[repr(C)]
pub struct XIEventMask {
    pub deviceid: libc::c_int,
    pub mask_len: libc::c_int,
    pub mask: *mut libc::c_uchar,
}

#[derive(Copy, Clone)]
#[repr(C)]
pub struct XIValuatorState {
    pub mask_len: libc::c_int,
    pub mask: *mut libc::c_uchar,
    pub values: *mut libc::c_double,
}

pub type Time = libc::c_ulong;

pub const XIValuatorClass: libc::c_int = 2;
pub const XIModeRelative: libc::c_int = 0;

#[repr(C)]
pub struct XIAnyClassInfo {
    pub type_0: libc::c_int,
    pub sourceid: libc::c_int,
}

#[repr(C)]
pub struct XIValuatorClassInfo {
    pub type_0: libc::c_int,
    pub sourceid: libc::c_int,
    pub number: libc::c_int,
    pub label: libc::c_ulong,
    pub min: libc::c_double,
    pub max: libc::c_double,
    pub value: libc::c_double,
    pub resolution: libc::c_int,
    pub mode: libc::c_int,
}

#[repr(C)]
pub struct XIDeviceInfo {
    pub deviceid: libc::c_int,
    pub name: *mut libc::c_char,
    pub use_0: libc::c_int,
    pub attachment: libc::c_int,
    pub enabled: libc::c_int,
    pub num_classes: libc::c_int,
    pub classes: *mut *mut XIAnyClassInfo,
}

#[derive(Copy, Clone)]
#[repr(C)]
pub struct XIRawEvent {
    pub type_0: libc::c_int,
    pub serial: libc::c_ulong,
    pub send_event: libc::c_int,
    pub display: *mut Display,
    pub extension: libc::c_int,
    pub evtype: libc::c_int,
    pub time: Time,
    pub deviceid: libc::c_int,
    pub sourceid: libc::c_int,
    pub detail: libc::c_int,
    pub flags: libc::c_int,
    pub valuators: XIValuatorState,
    pub raw_values: *mut libc::c_double,
}

use core::ffi::{c_char, c_int};
crate::declare_module!(
    LibXi,
    "libXi.so",
    "libXi.so.6",
    ...
    ...
    pub fn XQueryExtension(*mut Display, *const c_char, *mut c_int, *mut c_int, *mut c_int) -> c_int,
    pub fn XIQueryVersion(*mut Display, *mut c_int, *mut c_int) -> c_int,
    pub fn XISelectEvents(*mut Display, Window, *mut XIEventMask, c_int),
    pub fn XGetEventData(*mut Display, *mut libx11::XGenericEventCookie) -> c_int,
    pub fn XFreeEventData(*mut Display, *mut libx11::XGenericEventCookie),
    pub fn XIQueryDevice(*mut Display, c_int, *mut c_int) -> *mut XIDeviceInfo,
    pub fn XIFreeDeviceInfo(*mut XIDeviceInfo),
    ...
    ...
    pub xi_extension_opcode: Option<i32>,
    pub raw_motion: super::raw_motion::RawMotion,
);

impl LibXi {
    pub unsafe fn query_xi_extension(
        &mut self,
        libx11: &mut libx11::LibX11,
        display: *mut Display,
    ) {
        let mut ev = 0;
        let mut err = 0;
        let mut xi_opcode = 0;

        if (libx11.XQueryExtension)(
            display,
            b"XInputExtension\x00" as *const u8 as *const libc::c_char,
            &mut xi_opcode,
            &mut ev,
            &mut err,
        ) == 0
        {
            return;
        }

        // check the version of XInput
        let mut major = 2;
        let mut minor = 3;
        if (self.XIQueryVersion)(display, &mut major, &mut minor) != 0 {
            return;
        }

        // select events to listen
        let mut mask = XI_RawMotionMask;
        let mut masks = XIEventMask {
            deviceid: XIAllDevices,
            mask_len: ::std::mem::size_of::<libc::c_int>() as _,
            mask: &mut mask as *mut _ as *mut _,
        };

        (self.XISelectEvents)(
            display,
            // this weird pointers is macro expansion of DefaultRootWindow(display)
            (*(*(display as _XPrivDisplay))
                .screens
                .offset((*(display as _XPrivDisplay)).default_screen as isize))
            .root,
            &mut masks,
            1 as libc::c_int,
        );
        self.xi_extension_opcode = Some(xi_opcode);
    }

    /// FERRITE: how a device reports x and y (relative movement or absolute
    /// position), so raw_motion can turn either into a delta.
    unsafe fn describe(&mut self, display: *mut Display, deviceid: libc::c_int) {
        let mut axes = [None, None];
        let mut count = 0;
        let info = (self.XIQueryDevice)(display, deviceid, &mut count);
        if !info.is_null() {
            if count > 0 {
                let info = &*info;
                for i in 0..info.num_classes.max(0) as isize {
                    let class = *info.classes.offset(i);
                    if class.is_null() || (*class).type_0 != XIValuatorClass {
                        continue;
                    }
                    let valuator = &*(class as *const XIValuatorClassInfo);
                    if (0..2).contains(&valuator.number) {
                        axes[valuator.number as usize] = Some(super::raw_motion::Axis {
                            relative: valuator.mode == XIModeRelative,
                            min: valuator.min,
                            max: valuator.max,
                        });
                    }
                }
            }
            (self.XIFreeDeviceInfo)(info);
        }
        self.raw_motion.describe(deviceid, axes);
    }

    /// Get mouse delta from XI_RawMotion's event XGenericEventCookie data.
    /// FERRITE: `None` when the event carries no pointer motion to use.
    pub unsafe fn read_cookie(
        &mut self,
        xcookie: &mut libx11::XGenericEventCookie,
        display: *mut Display,
    ) -> Option<(f64, f64)> {
        assert!(xcookie.evtype == xi_input::XI_RawMotion);

        if (self.XGetEventData)(display, xcookie) == 0 || xcookie.data.is_null() {
            return None;
        }

        let raw_event = &*(xcookie.data as *const xi_input::XIRawEvent);
        let source = raw_event.sourceid;
        let mask_len = raw_event.valuators.mask_len.max(0) as usize;
        let mask = if raw_event.valuators.mask.is_null() || mask_len == 0 {
            &[][..]
        } else {
            std::slice::from_raw_parts(raw_event.valuators.mask as *const u8, mask_len)
        };
        // raw_values holds one value per set mask bit, in bit order. Only the
        // first two can be x and y; data returned from Xlib is not guaranteed
        // to be aligned.
        let present = mask
            .iter()
            .map(|b| b.count_ones() as usize)
            .sum::<usize>()
            .min(2);
        let ptr = raw_event.raw_values as *const f64;
        let values: Vec<f64> = if ptr.is_null() {
            vec![]
        } else {
            (0..present).map(|i| std::ptr::read_unaligned(ptr.add(i))).collect()
        };
        let mask = mask.to_vec();

        (self.XFreeEventData)(display, &mut (*xcookie) as *mut _);

        if !self.raw_motion.knows(source) {
            self.describe(display, source);
        }
        let screen = &*(*(display as _XPrivDisplay))
            .screens
            .offset((*(display as _XPrivDisplay)).default_screen as isize);
        self.raw_motion.motion(
            source,
            &mask,
            &values,
            (screen.width as f64, screen.height as f64),
        )
    }
}
