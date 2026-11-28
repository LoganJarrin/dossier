//! A macOS power assertion that stops idle system sleep (the display may
//! still sleep). Declarations checked against the SDK's
//! IOKit.framework/Headers/pwr_mgt/IOPMLib.h.

use std::ffi::{c_char, c_void, CStr};

type CFStringRef = *const c_void;
type IOPMAssertionID = u32;
type IOReturn = i32;

/// `kIOPMAssertionLevelOn`.
const ASSERTION_LEVEL_ON: u32 = 255;
/// `kCFStringEncodingUTF8`.
const UTF8: u32 = 0x0800_0100;
/// `kIOPMAssertionTypePreventUserIdleSystemSleep`.
const PREVENT_IDLE_SLEEP: &CStr = c"PreventUserIdleSystemSleep";
const REASON: &CStr = c"Dossier agents are working";

#[link(name = "IOKit", kind = "framework")]
extern "C" {
    fn IOPMAssertionCreateWithName(assertion_type: CFStringRef, level: u32, name: CFStringRef, id: *mut IOPMAssertionID) -> IOReturn;
    fn IOPMAssertionRelease(id: IOPMAssertionID) -> IOReturn;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFStringCreateWithCString(alloc: *const c_void, c_str: *const c_char, encoding: u32) -> CFStringRef;
    fn CFRelease(cf: *const c_void);
}

/// A CFString released on drop.
struct CfString(CFStringRef);

impl CfString {
    fn new(s: &CStr) -> Option<Self> {
        // SAFETY: `s` is NUL-terminated and outlives the call; a null result is handled.
        let r = unsafe { CFStringCreateWithCString(std::ptr::null(), s.as_ptr(), UTF8) };
        (!r.is_null()).then_some(Self(r))
    }
}

impl Drop for CfString {
    fn drop(&mut self) {
        // SAFETY: created by CFStringCreateWithCString above and released once.
        unsafe { CFRelease(self.0) }
    }
}

/// Create the assertion; its id, or why it failed.
pub fn hold() -> Result<u32, String> {
    let (Some(kind), Some(name)) = (CfString::new(PREVENT_IDLE_SLEEP), CfString::new(REASON)) else {
        return Err("could not build the assertion strings".into());
    };
    let mut id: IOPMAssertionID = 0;
    // SAFETY: both CFStrings are live for the call and `id` is a valid out pointer.
    let rc = unsafe { IOPMAssertionCreateWithName(kind.0, ASSERTION_LEVEL_ON, name.0, &mut id) };
    if rc == 0 { Ok(id) } else { Err(format!("IOPMAssertionCreateWithName returned {rc:#x}")) }
}

/// Release an assertion made by `hold`.
pub fn release(id: u32) -> Result<(), String> {
    // SAFETY: plain integer argument; an unknown id only yields an error code.
    let rc = unsafe { IOPMAssertionRelease(id) };
    if rc == 0 { Ok(()) } else { Err(format!("IOPMAssertionRelease returned {rc:#x}")) }
}
