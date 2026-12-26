//! The transport-provider interface (spec #2370, Modules): a started plugin
//! as its host holds it. The host's plugin code reaches a plugin only
//! through it, so a test hands it pipes in memory and starts no process.
use std::io;

/// A started plugin's standard streams, and the means to end it.
pub trait Pipes {
    /// Hands the plugin's standard input the whole of `line`.
    fn write(&mut self, line: &[u8]) -> io::Result<()>;

    /// What the plugin's standard output holds now, without waiting for
    /// more. An adapter bounds how much one call returns.
    fn read(&mut self) -> Read;

    /// Ends the plugin and everything it started, at once.
    fn kill(&mut self);

    /// Closes the plugin's standard input, which tells it to stop. Nothing
    /// is written after it.
    fn close(&mut self);

    /// What the plugin's standard error holds now, without waiting for
    /// more: bytes the host trusts no more than any other of a plugin's.
    /// An adapter bounds how much one call returns.
    fn diagnostics(&mut self) -> Read;
}

/// One look at a plugin's standard output.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Read {
    Bytes(Vec<u8>),
    /// Nothing yet.
    Nothing,
    /// The plugin closed it, as one that exited has.
    Closed,
}
