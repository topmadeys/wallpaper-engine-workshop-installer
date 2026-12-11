//! Windows taskbar progress for the active queue job.
//!
//! Best-effort by design: the COM object is optional and every call is
//! ignored on failure. A taskbar that refuses to cooperate must never affect a
//! download.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgressState {
    None,
    Normal,
    Paused,
    Error,
}

#[cfg(windows)]
mod imp {
    #![allow(unsafe_code)]

    use eframe::Frame;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{
        ITaskbarList3, TaskbarList, TBPF_ERROR, TBPF_NOPROGRESS, TBPF_NORMAL, TBPF_PAUSED,
    };

    pub struct TaskbarProgress {
        hwnd: HWND,
        taskbar: Option<ITaskbarList3>,
    }

    impl TaskbarProgress {
        pub fn new(frame: &Frame) -> Self {
            let hwnd = window_handle(frame);
            let taskbar = hwnd.and_then(|_hwnd| {
                let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
                let taskbar: Option<ITaskbarList3> =
                    unsafe { CoCreateInstance(&TaskbarList, None, CLSCTX_ALL).ok() };
                if let Some(taskbar) = &taskbar {
                    let _ = unsafe { taskbar.HrInit() };
                }
                taskbar
            });

            Self {
                hwnd: hwnd.unwrap_or(HWND(std::ptr::null_mut())),
                taskbar,
            }
        }

        pub fn set(&mut self, state: super::ProgressState, fraction: Option<f32>) {
            let Some(taskbar) = &self.taskbar else {
                return;
            };
            if self.hwnd.0.is_null() {
                return;
            }

            let flag = match state {
                super::ProgressState::None => TBPF_NOPROGRESS,
                super::ProgressState::Normal => TBPF_NORMAL,
                super::ProgressState::Paused => TBPF_PAUSED,
                super::ProgressState::Error => TBPF_ERROR,
            };

            unsafe {
                let _ = taskbar.SetProgressState(self.hwnd, flag);
                if let Some(fraction) = fraction {
                    let value = (fraction.clamp(0.0, 1.0) * 10_000.0) as u64;
                    let _ = taskbar.SetProgressValue(self.hwnd, value, 10_000);
                }
            }
        }
    }

    fn window_handle(frame: &Frame) -> Option<HWND> {
        let handle = frame.window_handle().ok()?;
        match handle.as_raw() {
            RawWindowHandle::Win32(handle) => {
                Some(HWND(handle.hwnd.get() as *mut std::ffi::c_void))
            }
            _ => None,
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use eframe::Frame;

    pub struct TaskbarProgress;

    impl TaskbarProgress {
        pub fn new(_frame: &Frame) -> Self {
            Self
        }

        pub fn set(&mut self, _state: super::ProgressState, _fraction: Option<f32>) {}
    }
}

pub use imp::TaskbarProgress;
