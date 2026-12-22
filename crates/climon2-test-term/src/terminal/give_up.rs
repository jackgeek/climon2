//! A hosted program's exit code: the wait gives up only as `crate::give_up`
//! does, after minutes, so a program that is merely slow on a loaded
//! machine is waited for (#1729).

impl super::Terminal {
    /// The hosted program's exit code, once it has exited and closed its
    /// terminal.
    ///
    /// # Panics
    ///
    /// When the program has not exited when the wait gives up, or its
    /// terminal fails.
    pub fn exit_code(&mut self) -> i32 {
        self.wait_exit().expect("the terminal's program exited")
    }
}
