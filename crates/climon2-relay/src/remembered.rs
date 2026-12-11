//! The address a home's relay last listened on (CM3): read before a start
//! picks its address, written once a start has bound it. One relay runs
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

/// Longer than any listen value, so a stray large file is never read whole.
const MOST: u64 = 128;

/// The remembered address, if the file is there and holds one. An unreadable
/// or damaged file is none: the relay then uses the default.
pub(crate) fn read(home: &HomeLayout) -> Option<SocketAddr> {
    let mut bytes = Vec::new();
    let file = private::open_plain_file(&home.relay_listen()).ok()?;
    file.take(MOST).read_to_end(&mut bytes).ok()?;
    remembered_listen(&bytes)
}

/// Remembers `address`, all or nothing: written to a new owner-only file,
/// then renamed over the old one.
pub(crate) fn write(home: &HomeLayout, address: SocketAddr) -> io::Result<()> {
    let path = home.relay_listen();
    let temporary = path.with_extension("listen.new");
    match fs::remove_file(&temporary) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let mut file = private::create_private_file(&temporary)?;
    file.write_all(remembered_text(address).as_bytes())?;
    file.sync_all()?;
    drop(file);
    fs::rename(&temporary, &path)
}
