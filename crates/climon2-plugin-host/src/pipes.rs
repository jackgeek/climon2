//! The transport-provider interface (spec #2370, Modules): a started plugin
//! as its host holds it. The host's plugin code reaches a plugin only
//! through it, so a test hands it pipes in memory and starts no process.
use std::io;

/// The most bytes the host has written and the plugin has not yet taken
/// from its standard input. A plugin that reads its input never comes
/// near it: the host's own lines are short.
pub const MOST_UNWRITTEN: usize = 1_048_576;

/// A started plugin's standard streams, and the means to end it.
pub trait Pipes {
    /// Hands the plugin's standard input the whole of `line`, and never
    /// waits for the plugin to take it. An adapter holds what the plugin
    /// has not yet taken. When `line` would make that more than
    /// [`MOST_UNWRITTEN`] bytes, the adapter holds none of it and gives an
    /// error, as it does when the plugin no longer takes input at all.
    /// The host kills a plugin whose write gave an error, as one that has
    /// gone, so a plugin that stops reading costs its host a bounded
    /// amount of memory and no time.
    fn write(&mut self, line: &[u8]) -> io::Result<()>;

    /// What the plugin's standard output holds now, without waiting for
    /// more. An adapter bounds how much one call returns. Once the plugin's
    /// own process has exited and what it wrote is given, this is
    /// [`Read::Closed`], whatever else holds the output open.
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
    /// The plugin exited, or closed it.
    Closed,
}
