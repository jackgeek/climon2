//! WMEAS-02 and WMEAS-03: the page in a real browser, Chromium without a
//! window, driven by `page.js` on the page tests' pinned Node and
//! Playwright. The driver times what the browser does in the browser itself
//! and says what it measured; everything else is done here.

use super::{Bench, Fleet, Probes, SETUP, Serving, pair};
use crate::{
    matrix::{Case, Scenario},
    web::{Done, Page, Said, said},
    workload::HISTORY_ENDS,
};
use serde_json::{Value, json};
use std::{
    io::{self, BufRead as _, BufReader, Write as _},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc::{Receiver, channel},
    thread,
    time::Duration,
};

/// The driver, which Node runs from its command line.
const DRIVER: &str = include_str!("page.js");

/// The running driver; ended when dropped, and its browser with it.
struct Driver {
    child: Child,
    lines: Receiver<String>,
}

impl Driver {
    /// Starts it with the tools of `tools`, asked for `asked`.
    fn start(tools: &Path, asked: &Value) -> io::Result<Self> {
        let mut child = Command::new(tools.join("node/bin/node"))
            .args(["-e", DRIVER, &asked.to_string()])
            .env("NODE_PATH", tools.join("node_modules"))
            .env("PLAYWRIGHT_BROWSERS_PATH", tools.join("browsers"))
            // The builds that are pinned, whatever Linux this is.
            .env("PLAYWRIGHT_HOST_PLATFORM_OVERRIDE", "ubuntu24.04-x64")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let said = BufReader::new(child.stdout.take().expect("piped stdout"));
        let (sender, lines) = channel();
        thread::spawn(move || {
            let mut said = said.lines().map_while(Result::ok);
            said.try_for_each(|line| sender.send(line))
        });
        Ok(Self { child, lines })
    }

    /// What it says next, within `bound`.
    fn next(&self, bound: Duration) -> io::Result<Said> {
        let line = self.lines.recv_timeout(bound);
        let line = line.map_err(|_| io::Error::other("the browser's driver said nothing more"))?;
        said(&line).map_err(io::Error::other)
    }

    fn tell(&mut self, line: &str) -> io::Result<()> {
        let stdin = self.child.stdin.as_mut().expect("piped stdin");
        writeln!(stdin, "{line}")
    }
}

impl Drop for Driver {
    /// Its input ends, at which it closes its browser and ends.
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let left = self.child.try_wait();
        if !matches!(left, Ok(Some(_))) {
            // SAFETY: the child was not reaped, so the ID is still its own.
            unsafe { libc::kill(self.child.id() as i32, libc::SIGTERM) };
        }
        let _ = self.child.wait();
    }
}

impl Bench {
    /// Measures the case in the browser.
    pub(super) fn page(
        &self,
        case: &Case,
        fleet: &mut Fleet,
        serving: &Serving,
        probes: &mut Probes,
    ) -> io::Result<Page> {
        let tools = self.browser.as_deref();
        let tools = tools.ok_or_else(|| io::Error::other("no browser was given"))?;
        let asked = json!({
            "measure": case.scenario.to_string(),
            "address": format!("http://localhost:{}/", serving.address.port()),
            "columns": case.geometry.cols,
            "rows": case.geometry.rows,
            "seconds": self.window.as_secs(),
            "marker": HISTORY_ENDS,
        });
        let Done { page, latencies } = self.drive(Driver::start(tools, &asked)?, fleet)?;
        probes.latencies.extend(latencies);
        Ok(page)
    }

    /// Lets `driver` measure, and pairs each of its pages as a user pairs
    /// one. Before the second, the session it shows starts, so that the
    /// first page is measured alone until then.
    fn drive(&self, mut driver: Driver, fleet: &mut Fleet) -> io::Result<Done> {
        let mut pages = 0;
        loop {
            if let Said::Done(done) = driver.next(SETUP + self.window * 2)? {
                return Ok(done);
            }
            pages += 1;
            self.pairs(pages, &mut driver, fleet)?;
        }
    }

    fn pairs(&self, page: u32, driver: &mut Driver, fleet: &mut Fleet) -> io::Result<()> {
        if page == 2 {
            self.writes_beside(fleet)?;
        }
        pair(&fleet.user, |code| driver.tell(code))
    }

    fn writes_beside(&self, fleet: &mut Fleet) -> io::Result<()> {
        let rate = Scenario::WebTyping.rates().background;
        let session = fleet
            .user
            .start(&self.measure, "s002", rate, false, false)?;
        fleet.sessions.push(session);
        Ok(())
    }
}
