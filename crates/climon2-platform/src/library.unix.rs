//! The dynamic loader of Linux and macOS (library embedding): `dlopen` by
//! the exact path, with eager and local symbol resolution, never closed.
//! What the two differ in is each one's own part, reached as `os::…`: which
//! file a refused library must be to run here, and whether another file can
//! have been loaded for the path asked for.
use super::{Failure, Refusal, os};
use climon2_core::native::{self, Bootstrap};
use std::{
    ffi::{CStr, CString, c_void},
    fs::File,
    os::unix::ffi::OsStrExt,
    path::Path,
};

/// The bootstrap of the library at `path`, opened with eager and local
/// symbol resolution and never closed.
pub(super) fn bootstrap(path: &Path) -> Result<Bootstrap, Refusal> {
    let name = CString::new(path.as_os_str().as_bytes()).expect("a path without NUL");
    // SAFETY: a NUL-terminated path; the handle is deliberately never closed.
    let handle = unsafe { libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
    if handle.is_null() {
        return Err(unloadable(path, dlerror()));
    }
    // SAFETY: a live handle and a NUL-terminated symbol name.
    let symbol = unsafe { libc::dlsym(handle, native::BOOTSTRAP.as_ptr()) };
    if let Some(loaded) = os::loaded_instead(symbol, &name) {
        return Err((
            Failure::SubstitutedImage,
            format!("the dynamic loader loaded {loaded} instead, found through a search path"),
        ));
    }
    if symbol.is_null() {
        return Err((
            Failure::MissingSymbol,
            format!("it does not export {}", native::BOOTSTRAP.to_string_lossy()),
        ));
    }
    // SAFETY: the frozen bootstrap symbol has the `Bootstrap` signature.
    Ok(unsafe { std::mem::transmute::<*mut c_void, Bootstrap>(symbol) })
}

/// The dynamic loader's message about its last failure, for diagnosis only.
fn dlerror() -> String {
    // SAFETY: dlerror returns null or a NUL-terminated message it owns.
    let message = unsafe { libc::dlerror() };
    if message.is_null() {
        return String::new();
    }
    // SAFETY: the message is nonnull and NUL-terminated.
    unsafe { CStr::from_ptr(message) }
        .to_string_lossy()
        .into_owned()
}

/// Why the dynamic loader could not load `path`, decided by the loader's own
/// checks of the file it was given; the dynamic loader's `message` is only
/// quoted.
fn unloadable(path: &Path, message: String) -> Refusal {
    match File::open(path) {
        Err(error) => (
            Failure::MissingLibrary,
            format!("it cannot be opened: {error}"),
        ),
        Ok(file) if os::runs_here(&file) => (
            Failure::MissingDependency,
            format!("the dynamic loader cannot load it or a library it needs: {message}"),
        ),
        Ok(_) => (
            Failure::IncompatibleArchitecture,
            format!(
                "it is not {}; the dynamic loader said: {message}",
                os::ARCHITECTURE
            ),
        ),
    }
}
