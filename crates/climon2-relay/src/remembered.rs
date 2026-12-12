//! The addresses a home's relay last listened on (CM3): read before a start
//! picks its addresses, written once a start has bound them all. One relay runs
//! per home, under its lock, so only one ever writes it.
use climon2_core::{
    layout::HomeLayout,
    relay::{remembered_listen, remembered_text},
};
use climon2_platform::private;
use std::{
    fs,
    io::{self, Read, Write},
    net::SocketAddr,
};

/// Room for many listen values, so a stray large file is never read whole.
const MOST: u64 = 64 * 1024;

/// The remembered addresses, if the file is there and holds some. An
/// unreadable or damaged file is none: the relay then uses the default.
pub(crate) fn read(home: &HomeLayout) -> Option<Vec<SocketAddr>> {
    let mut bytes = Vec::new();
    let file = private::open_plain_file(&home.relay_listen()).ok()?;
    file.take(MOST).read_to_end(&mut bytes).ok()?;
    remembered_listen(&bytes)
}

/// Remembers `addresses`, all or nothing: written to a new owner-only
/// file, then renamed over the old one.
pub(crate) fn write(home: &HomeLayout, addresses: &[SocketAddr]) -> io::Result<()> {
    let path = home.relay_listen();
    let temporary = path.with_extension("listen.new");
    remove_stale(&temporary)?;
    let mut file = private::create_private_file(&temporary)?;
    file.write_all(remembered_text(addresses).as_bytes())?;
    file.sync_all()?;
    drop(file);
    fs::rename(&temporary, &path)
}

/// Removes a file an interrupted write left at `temporary`, if any.
fn remove_stale(temporary: &std::path::Path) -> io::Result<()> {
    match fs::remove_file(temporary) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}
