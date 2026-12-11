//! Test-only parity harness of plan 03 step 3.4: the firmware's own arm solution code (compiled from the pinned
//! `third_party/SmoothieV2` with the `firmware` feature) next to the bench solvers. Without the feature the crate
//! is empty.
#![cfg_attr(feature = "firmware", allow(unsafe_code))]

/// Which firmware arm solution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Solution {
    /// `CartesianSolution`.
    Cartesian,
    /// `HBotSolution` (the firmware's `corexy`).
    HBot,
    /// `CoreXZSolution`.
    CoreXz,
    /// `LinearDeltaSolution`.
    LinearDelta,
    /// `RotaryDeltaSolution`.
    RotaryDelta,
    /// `MorganSCARASolution`.
    Morgan,
}

#[cfg(feature = "firmware")]
mod ffi {
    use std::ffi::{c_char, c_void};
    extern "C" {
        pub fn parity_new(
            which: i32,
            keys: *const *const c_char,
            values: *const f64,
            count: usize,
        ) -> *mut c_void;
        pub fn parity_free(solution: *mut c_void);
        pub fn parity_inverse(solution: *const c_void, axes: *const f32, actuators: *mut f32);
        pub fn parity_forward(solution: *const c_void, actuators: *const f32, axes: *mut f32);
    }
}

/// One instance of a firmware arm solution.
#[cfg(feature = "firmware")]
pub struct Firmware(std::ptr::NonNull<std::ffi::c_void>);

#[cfg(feature = "firmware")]
impl Firmware {
    /// The solution configured with `config.ini` keys of its section (booleans as 0 or 1).
    ///
    /// # Panics
    /// When a key holds a NUL byte or the shim returns nothing.
    #[must_use]
    pub fn new(solution: Solution, keys: &[(&str, f64)]) -> Self {
        let names: Vec<std::ffi::CString> =
            keys.iter().map(|(k, _)| std::ffi::CString::new(*k).expect("key without NUL")).collect();
        let pointers: Vec<_> = names.iter().map(|n| n.as_ptr()).collect();
        let values: Vec<f64> = keys.iter().map(|(_, v)| *v).collect();
        let which = match solution {
            Solution::Cartesian => 0,
            Solution::HBot => 1,
            Solution::CoreXz => 2,
            Solution::LinearDelta => 3,
            Solution::RotaryDelta => 4,
            Solution::Morgan => 5,
        };
        // SAFETY: `keys.len()` NUL-terminated names and values, alive for the call.
        let raw = unsafe { ffi::parity_new(which, pointers.as_ptr(), values.as_ptr(), keys.len()) };
        Self(std::ptr::NonNull::new(raw).expect("the shim allocates"))
    }

    /// The firmware's `cartesian_to_actuator`.
    #[must_use]
    pub fn inverse(&self, axes: [f32; 3]) -> [f32; 3] {
        let mut out = [0.0f32; 3];
        // SAFETY: a live solution, three readable and three writable floats.
        unsafe { ffi::parity_inverse(self.0.as_ptr(), axes.as_ptr(), out.as_mut_ptr()) };
        out
    }

    /// The firmware's `actuator_to_cartesian`.
    #[must_use]
    pub fn forward(&self, actuators: [f32; 3]) -> [f32; 3] {
        let mut out = [0.0f32; 3];
        // SAFETY: as in `inverse`.
        unsafe { ffi::parity_forward(self.0.as_ptr(), actuators.as_ptr(), out.as_mut_ptr()) };
        out
    }
}

#[cfg(feature = "firmware")]
impl Drop for Firmware {
    fn drop(&mut self) {
        // SAFETY: created by `parity_new`, freed once.
        unsafe { ffi::parity_free(self.0.as_ptr()) };
    }
}
