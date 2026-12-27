//! The second account that a test reaches climon2 from, which is no
//! administrator (docs/for-humans/windows/quality.md, "Facts only CI can
//! show").
use std::{
    ffi::OsStr,
    io,
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    ptr,
};
use windows_sys::Win32::{
    Foundation::FALSE,
    Security::{
        ImpersonateLoggedOnUser, LOGON32_LOGON_NETWORK, LOGON32_PROVIDER_DEFAULT, LogonUserW,
        RevertToSelf,
    },
};

const ACCOUNT: &str = "CLIMON2_SECOND_ACCOUNT";
const PASSWORD: &str = "CLIMON2_SECOND_ACCOUNT_PASSWORD";

/// The second account's name and password, or `None`, after saying why,
/// where it was not created: CI's Windows jobs create it.
///
/// # Panics
///
/// On CI, when it was not created.
pub fn second_account() -> Option<(String, String)> {
    match (std::env::var(ACCOUNT), std::env::var(PASSWORD)) {
        (Ok(account), Ok(password)) => Some((account, password)),
        _ if std::env::var_os("GITHUB_ACTIONS").is_some() => {
            panic!("CI must create the second account and set {ACCOUNT} and {PASSWORD}")
        }
        _ => {
            eprintln!(
                "skipped: no second account; {ACCOUNT} and {PASSWORD} name the \
                 non-administrator account CI's Windows jobs create"
            );
            None
        }
    }
}

/// Runs `work` on this thread as `account`, logged on as from the network,
/// which every account may be.
///
/// # Panics
///
/// When the account cannot be logged on.
pub fn as_account<T>(account: &str, password: &str, work: impl FnOnce() -> T) -> T {
    let wide = |text: &str| -> Vec<u16> { OsStr::new(text).encode_wide().chain([0]).collect() };
    let (account, domain, password) = (wide(account), wide("."), wide(password));
    let mut token = ptr::null_mut();
    // The names are NUL-terminated; the token is written on success.
    let logged_on = unsafe {
        LogonUserW(
            account.as_ptr(),
            domain.as_ptr(),
            password.as_ptr(),
            LOGON32_LOGON_NETWORK,
            LOGON32_PROVIDER_DEFAULT,
            &mut token,
        )
    };
    assert_ne!(logged_on, FALSE, "logon: {}", io::Error::last_os_error());
    // LogonUserW returned a new handle this call owns.
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    // The token is a logged-on user's.
    assert_ne!(
        unsafe { ImpersonateLoggedOnUser(token.as_raw_handle()) },
        FALSE
    );
    let result = work();
    // This thread impersonates; reverting has no other precondition.
    assert_ne!(unsafe { RevertToSelf() }, FALSE);
    result
}
