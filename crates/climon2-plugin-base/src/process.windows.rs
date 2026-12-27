//! Windows: a handle of its own sees a program end. Ctrl+Break, and the job
//! that holds what a program starts, come with #2443.
use crate::Stopping;
use std::{
    io,
    os::windows::io::{AsHandle, AsRawHandle, OwnedHandle},
    process::Child,
};
use windows_sys::Win32::System::Threading::{INFINITE, WaitForSingleObject};

pub(super) struct Watch(OwnedHandle);

impl Watch {
    pub(super) fn over(child: &Child) -> io::Result<Self> {
        child.as_handle().try_clone_to_owned().map(Self)
    }

    pub(super) fn wait(self) {
        // The handle is this watch's own, and open.
        unsafe { WaitForSingleObject(self.0.as_raw_handle(), INFINITE) };
    }
}

pub(super) fn ask(_child: &Child, _stopping: Stopping) -> bool {
    false
}
