//! The addresses a home's relay last listened on (CM3): read before a start
//! picks its addresses, written once a start has bound them all. One relay runs
//! per home, under its lock, so only one ever writes it.
use climon2_core::{
    layout::HomeLayout,
    relay::{remembered_listen, remembered_text},
};
use climon2_platform::{patience::Patience, private};
use std::{
    fs,
    io::{self, Read, Write},
    net::SocketAddr,
    path::Path,
};

/// Room for many listen values, so a stray large file is never read whole.
const MOST: u64 = 64 * 1024;

/// The remembered addresses, if the file is there and holds some. An
/// damaged file, or one that cannot be read (after up to a second on
/// Windows, #1259), is none: the relay then uses the default.
pub(crate) fn read(home: &HomeLayout) -> Option<Vec<SocketAddr>> {
    let path = home.relay_listen();
    let bytes = Patience::default().attempt(&path, || contents(&path));
    remembered_listen(&bytes.ok()?)
}

/// What the plain file at `path` holds, up to [`MOST`] of it.
fn contents(path: &Path) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let file = private::open_plain_file(path)?;
    file.take(MOST).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Remembers `addresses`, all or nothing: written to a new owner-only
/// file, then renamed over the old one, which waits for a program that
/// holds it as a read does.
pub(crate) fn write(home: &HomeLayout, addresses: &[SocketAddr]) -> io::Result<()> {
    let path = home.relay_listen();
    let temporary = path.with_extension("listen.new");
    remove_stale(&temporary)?;
    let mut file = private::create_private_file(&temporary)?;
    file.write_all(remembered_text(addresses).as_bytes())?;
    file.sync_all()?;
    drop(file);
    Patience::default().attempt(&path, || fs::rename(&temporary, &path))
}

/// Removes a file an interrupted write left at `temporary`, if any.
fn remove_stale(temporary: &Path) -> io::Result<()> {
    match fs::remove_file(temporary) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}
