//! The PERF-01 workload matrix (docs/for-humans/behaviour/monitor/acceptance.md, PERF-01): the
//! evidence points, the scenarios each runs and the fixed output rates each
//! scenario's sessions write at; and LIM-13's relay flood
//! (docs/for-humans/behaviour/monitor-link/acceptance.md), the same job with
//! remote sessions in place of half the local ones; and #860's drawer fades
//! (CHR-12's Measure case, #946) at the boundary geometry; and the web
//! monitor's measurements (WMEAS-01 to WMEAS-03,
//! docs/for-humans/behaviour/web-monitor/acceptance-commands.md).

use std::{fmt, str::FromStr};

/// A host terminal size, columns by rows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Geometry {
    pub cols: u16,
    pub rows: u16,
}

/// The three host sizes PERF-01 names, smallest first.
pub const GEOMETRIES: [Geometry; 3] = [
    Geometry { cols: 80, rows: 24 },
    Geometry {
        cols: 200,
        rows: 60,
    },
    Geometry {
        cols: 500,
        rows: 200,
    },
];

/// The boundary geometry, where PERF-01 records the measured capacity
/// instead of 100 sessions (owner, 2026-11-15, #166).
const BOUNDARY: Geometry = GEOMETRIES[2];

impl fmt::Display for Geometry {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}x{}", self.cols, self.rows)
    }
}

impl FromStr for Geometry {
    type Err = String;

    /// One of the matrix's own geometries, written `<cols>x<rows>`.
    fn from_str(text: &str) -> Result<Self, String> {
        GEOMETRIES
            .into_iter()
            .find(|geometry| geometry.to_string() == text)
            .ok_or_else(|| format!("unknown geometry {text:?}: use 80x24, 200x60 or 500x200"))
    }
}

/// How many live sessions a case offers the monitor.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Population {
    /// Exactly this many, each of which the monitor must admit.
    Sessions(u32),
    /// [`CAPACITY_OFFERED`] sessions, of which the monitor's admission
    /// count is the measured capacity.
    Capacity,
}

/// The sessions a [`Population::Capacity`] case offers.
pub const CAPACITY_OFFERED: u32 = 100;

impl Population {
    /// The sessions the case starts.
    pub fn offered(self) -> u32 {
        match self {
            Self::Sessions(count) => count,
            Self::Capacity => CAPACITY_OFFERED,
        }
    }
}

impl fmt::Display for Population {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sessions(count) => write!(formatter, "{count}"),
            Self::Capacity => formatter.write_str("capacity"),
        }
    }
}

/// The releases a case's sessions belong to.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Releases {
    /// Every session is the candidate release's.
    One,
    /// Sessions spread over ten releases (the mixed-version fixture).
    Mixed,
}

impl fmt::Display for Releases {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::One => "one-release",
            Self::Mixed => "ten-releases",
        })
    }
}

/// What a case's sessions and its user do for the measured window.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Scenario {
    /// No output and no input.
    PassiveIdle,
    /// Every unselected session writes; the selected one is controlled.
    BackgroundOutput,
    /// The client starts cold, then again warm, until it is ready.
    Loading,
    /// The user switches the selected session through the selector.
    Switching,
    /// The selected session writes at a high fixed rate.
    SustainedOutput,
    /// Every session daemon stalls, then resumes, at once.
    ReconnectStorm,
    /// New sessions arrive at a fixed rate.
    ContinuousArrivals,
    /// The newest sessions' daemons never answer while older ones start.
    StalledNewerStarts,
    /// LIM-13: half the sessions are remote, behind a relay, and flood it
    /// while the hub monitor reads the link slowly.
    RelayFlood,
    /// #860: the sessions drawer moves between small and large, fading its
    /// text and the session's cells, at the frame cap.
    DrawerFades,
    /// WMEAS-01: 16 web views, each on a busy session with full history.
    WebViews,
    /// WMEAS-01: the sessions a web monitor with three web views admits,
    /// beside those the terminal monitor does.
    WebRoom,
    /// WMEAS-02: typing in one web view, alone and beside another whose
    /// session writes without end.
    WebTyping,
    /// WMEAS-03: loading the page until a session with full history shows.
    WebLoad,
}

/// Every PERF-01 scenario, in the order PERF-01 lists them.
pub const SCENARIOS: [Scenario; 8] = [
    Scenario::PassiveIdle,
    Scenario::BackgroundOutput,
    Scenario::Loading,
    Scenario::Switching,
    Scenario::SustainedOutput,
    Scenario::ReconnectStorm,
    Scenario::ContinuousArrivals,
    Scenario::StalledNewerStarts,
];

impl fmt::Display for Scenario {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::PassiveIdle => "passive-idle",
            Self::BackgroundOutput => "background-output",
            Self::Loading => "cold-warm-loading",
            Self::Switching => "restoration-switching",
            Self::SustainedOutput => "selected-sustained-output",
            Self::ReconnectStorm => "reconnect-storm",
            Self::ContinuousArrivals => "continuous-arrivals",
            Self::StalledNewerStarts => "stalled-newer-starts",
            Self::RelayFlood => "relay-flood",
            Self::DrawerFades => "drawer-fades",
            Self::WebViews => "web-views",
            Self::WebRoom => "web-room",
            Self::WebTyping => "web-typing",
            Self::WebLoad => "web-load",
        })
    }
}

/// The fixed output rates of a scenario's sessions, in bytes per second.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Rates {
    /// Each session other than the selected one.
    pub background: u32,
    /// The selected session.
    pub selected: u32,
    /// Each remote session.
    pub remote: u32,
}

/// Ten 72-byte lines a second.
const BACKGROUND_RATE: u32 = 720;
/// 256 KiB a second.
const SUSTAINED_RATE: u32 = 256 * 1024;
/// More lines than a session daemon and a monitor keep by default, 10,000
/// rows, so that a session that wrote them has full history.
const FULL_HISTORY: u32 = 12_000;

/// The geometry of the web monitor's cases: the one at which resolution
/// #1134 counts the sessions beside web views (item 7).
const WEB: Geometry = GEOMETRIES[1];
/// The web monitor's cases and the sessions each offers.
const WEB_CASES: [(Scenario, u32); 4] = [
    (Scenario::WebViews, 16),
    (Scenario::WebRoom, 100),
    (Scenario::WebTyping, 2),
    (Scenario::WebLoad, 1),
];

impl Scenario {
    /// The fixed output rates the scenario's sessions write at.
    pub fn rates(self) -> Rates {
        let (background, selected, remote) = match self {
            Self::BackgroundOutput => (BACKGROUND_RATE, 0, 0),
            Self::SustainedOutput => (0, SUSTAINED_RATE, 0),
            Self::RelayFlood => (BACKGROUND_RATE, 0, SUSTAINED_RATE),
            Self::DrawerFades => (BACKGROUND_RATE, BACKGROUND_RATE, 0),
            Self::WebViews => (SUSTAINED_RATE, SUSTAINED_RATE, 0),
            Self::WebTyping => (SUSTAINED_RATE, 0, 0),
            Self::PassiveIdle
            | Self::Loading
            | Self::Switching
            | Self::ReconnectStorm
            | Self::ContinuousArrivals
            | Self::StalledNewerStarts
            | Self::WebRoom
            | Self::WebLoad => (0, 0, 0),
        };
        Rates {
            background,
            selected,
            remote,
        }
    }

    /// The lines each session writes at once when it starts.
    pub fn history(self) -> u32 {
        match self {
            Self::WebViews | Self::WebLoad => FULL_HISTORY,
            _ => 0,
        }
    }

    /// The web monitor's acceptance scenario it is the measurement of.
    pub fn web(self) -> Option<&'static str> {
        match self {
            Self::WebViews | Self::WebRoom => Some("WMEAS-01"),
            Self::WebTyping => Some("WMEAS-02"),
            Self::WebLoad => Some("WMEAS-03"),
            _ => None,
        }
    }

    /// Why a web monitor's scenario is left out, if it is.
    fn left_out(self, windows: bool, browser: bool) -> Option<&'static str> {
        self.web()?;
        if windows {
            return Some("the web monitor's measurements are not run on Windows");
        }
        (self.in_browser() && !browser).then_some(
            "no browser was given (cargo xtask measure --with-browser, on x86_64 GNU/Linux)",
        )
    }

    /// Whether it is measured in a real browser.
    pub fn in_browser(self) -> bool {
        matches!(self, Self::WebTyping | Self::WebLoad)
    }
}

/// One evidence point: run once by the monitor and once by standalone
/// clients doing equivalent work.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Case {
    pub geometry: Geometry,
    pub population: Population,
    pub releases: Releases,
    pub scenario: Scenario,
}

impl Case {
    /// How many of the case's sessions are remote: the newer half of a
    /// relay flood's, none of PERF-01's.
    pub fn remote(&self) -> u32 {
        match self.scenario {
            Scenario::RelayFlood => self.population.offered() / 2,
            _ => 0,
        }
    }

    /// Why the case is not measured, if it is not: on `windows`, or without
    /// a `browser` it needs.
    pub fn left_out(&self, windows: bool, browser: bool) -> Option<&'static str> {
        if self.releases == Releases::Mixed {
            return Some(
                "no ten-release mixed-version fixture exists yet (owner question on #121)",
            );
        }
        self.scenario.left_out(windows, browser)
    }
}

impl fmt::Display for Case {
    /// The case's stable ID: a relay flood is LIM-13's, the drawer fades
    /// CHR-12's and the web monitor's cases WMEAS's, each of one release.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (geometry, population) = (self.geometry, self.population);
        if let Some(id) = self.scenario.web() {
            return write!(formatter, "{id}/{geometry}/{population}/{}", self.scenario);
        }
        match self.scenario {
            Scenario::RelayFlood => {
                write!(formatter, "LIM-13/{geometry}/{population}/relay-flood")
            }
            Scenario::DrawerFades => {
                write!(formatter, "CHR-12/{geometry}/{population}/drawer-fades")
            }
            scenario => write!(
                formatter,
                "PERF-01/{geometry}/{population}/{}/{scenario}",
                self.releases
            ),
        }
    }
}

/// The populations PERF-01 runs at `geometry`: 1, 10 and 100 sessions, and
/// at the boundary geometry the measured capacity instead of 100.
fn populations(geometry: Geometry) -> [Population; 3] {
    let largest = if geometry == BOUNDARY {
        Population::Capacity
    } else {
        Population::Sessions(100)
    };
    [Population::Sessions(1), Population::Sessions(10), largest]
}

/// Every case at the given geometries, in matrix order: geometry, then
/// population, then releases, then scenario; after each geometry's PERF-01
/// cases, its LIM-13 relay floods of many sessions, 10 and the largest;
/// then, at the boundary geometry, #860's drawer fades with its largest
/// population, and at [`WEB`] the web monitor's cases.
pub fn matrix(geometries: &[Geometry]) -> Vec<Case> {
    let mut cases = Vec::new();
    for &geometry in geometries {
        let populations = populations(geometry);
        for population in populations {
            for releases in [Releases::One, Releases::Mixed] {
                for scenario in SCENARIOS {
                    cases.push(Case {
                        geometry,
                        population,
                        releases,
                        scenario,
                    });
                }
            }
        }
        for population in &populations[1..] {
            cases.push(Case {
                geometry,
                population: *population,
                releases: Releases::One,
                scenario: Scenario::RelayFlood,
            });
        }
        if geometry == BOUNDARY {
            cases.push(Case {
                geometry,
                population: populations[2],
                releases: Releases::One,
                scenario: Scenario::DrawerFades,
            });
        }
        if geometry == WEB {
            cases.extend(WEB_CASES.map(|(scenario, sessions)| Case {
                geometry,
                population: Population::Sessions(sessions),
                releases: Releases::One,
                scenario,
            }));
        }
    }
    cases
}

/// The cases of [`matrix`] at `geometries` whose ID contains `only`, if
/// given, leaving out the relay floods unless `relay_flood`: Windows skips
/// LIM-13, as the owner decided (#519).
pub fn selected(geometries: &[Geometry], only: Option<&str>, relay_flood: bool) -> Vec<Case> {
    matrix(geometries)
        .into_iter()
        .filter(|case| relay_flood || case.scenario != Scenario::RelayFlood)
        .filter(|case| only.is_none_or(|only| case.to_string().contains(only)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    /// PERF-01: 1, 10 and 100 sessions at 80x24 and 200x60, and 1, 10 and
    /// the measured capacity at 500x200; one release and ten mixed; eight
    /// scenarios each.
    #[test]
    fn the_matrix_runs_every_evidence_point_and_capacity_at_the_boundary() {
        let cases = matrix(&GEOMETRIES);
        assert_eq!(cases.len(), 3 * (3 * 2 * 8 + 2) + 1 + 4);
        let ids: HashSet<_> = cases.iter().map(ToString::to_string).collect();
        assert_eq!(ids.len(), cases.len(), "every ID is unique");
        for id in [
            "PERF-01/80x24/1/one-release/passive-idle",
            "PERF-01/80x24/100/ten-releases/stalled-newer-starts",
            "PERF-01/200x60/10/one-release/selected-sustained-output",
            "PERF-01/200x60/100/one-release/continuous-arrivals",
            "PERF-01/500x200/1/one-release/cold-warm-loading",
            "PERF-01/500x200/10/ten-releases/reconnect-storm",
            "PERF-01/500x200/capacity/one-release/restoration-switching",
            "PERF-01/500x200/capacity/ten-releases/background-output",
        ] {
            assert!(ids.contains(id), "{id}");
        }
        assert!(!ids.contains("PERF-01/500x200/100/one-release/passive-idle"));
        assert!(!ids.contains("PERF-01/80x24/10/one-release/relay-flood"));
        assert!(!ids.contains("PERF-01/80x24/capacity/one-release/passive-idle"));
        assert_eq!(
            cases[0].to_string(),
            "PERF-01/80x24/1/one-release/passive-idle"
        );
    }

    /// A CI job measures one geometry: only its cases, in matrix order.
    #[test]
    fn a_geometry_selects_only_its_own_cases() {
        let cases = matrix(&[GEOMETRIES[1]]);
        assert_eq!(cases.len(), 54);
        assert!(cases.iter().all(|case| case.geometry == GEOMETRIES[1]));
        assert_eq!(
            cases[47].to_string(),
            "PERF-01/200x60/100/ten-releases/stalled-newer-starts"
        );
    }

    /// LIM-13: each geometry floods a relay from many sessions, 10 and its
    /// largest population, once each, with one release; half of them,
    /// rounded down, are remote. PERF-01's cases have none.
    #[test]
    fn each_geometry_floods_a_relay_from_10_sessions_and_its_largest_population() {
        let ids = |geometry: Geometry| {
            let cases = matrix(&[geometry]);
            let floods = cases.iter().filter(|case| case.remote() > 0);
            floods
                .map(|case| (case.to_string(), case.remote()))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            ids(GEOMETRIES[0]),
            [
                ("LIM-13/80x24/10/relay-flood".to_owned(), 5),
                ("LIM-13/80x24/100/relay-flood".to_owned(), 50),
            ]
        );
        assert_eq!(
            ids(GEOMETRIES[2]),
            [
                ("LIM-13/500x200/10/relay-flood".to_owned(), 5),
                ("LIM-13/500x200/capacity/relay-flood".to_owned(), 50),
            ]
        );
        let cases = matrix(&GEOMETRIES);
        let floods = cases
            .iter()
            .filter(|case| case.scenario == Scenario::RelayFlood);
        assert!(floods.clone().all(|case| case.releases == Releases::One));
        assert_eq!(floods.clone().count(), 6);
        let three = Case {
            population: Population::Sessions(3),
            ..*floods.clone().next_back().unwrap()
        };
        assert_eq!(three.remote(), 1);
    }

    /// `only` keeps the cases whose ID contains it; without `relay_flood`
    /// no LIM-13 case is left, and every PERF-01 case is.
    #[test]
    fn a_selection_keeps_matching_cases_and_relay_floods_only_where_measured() {
        let all = matrix(&GEOMETRIES);
        assert_eq!(selected(&GEOMETRIES, None, true), all);
        let local = selected(&GEOMETRIES, None, false);
        let perf: Vec<Case> = all
            .iter()
            .copied()
            .filter(|case| case.scenario != Scenario::RelayFlood)
            .collect();
        assert_eq!(local, perf);
        let floods = selected(&GEOMETRIES, Some("LIM-13"), true);
        assert_eq!(floods.len(), 6);
        assert!(
            floods
                .iter()
                .all(|case| case.scenario == Scenario::RelayFlood)
        );
        assert!(selected(&GEOMETRIES, Some("LIM-13"), false).is_empty());
        let one = selected(&GEOMETRIES, Some("LIM-13/80x24/10/"), true);
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].to_string(), "LIM-13/80x24/10/relay-flood");
    }

    #[test]
    fn only_the_matrix_geometries_parse() {
        assert_eq!("80x24".parse(), Ok(GEOMETRIES[0]));
        assert_eq!("500x200".parse(), Ok(GEOMETRIES[2]));
        assert!("80x25".parse::<Geometry>().is_err());
        assert!("".parse::<Geometry>().is_err());
    }

    /// #860's drawer fades (#946): one case, at 500x200 with the 100
    /// sessions its largest population offers, after its relay floods;
    /// none at the other geometries.
    #[test]
    fn the_drawer_fades_run_once_at_the_boundary_geometry() {
        let fades = |geometry: Geometry| {
            let cases = matrix(&[geometry]);
            let fading = cases
                .iter()
                .filter(|case| case.scenario == Scenario::DrawerFades);
            fading.map(ToString::to_string).collect::<Vec<_>>()
        };
        assert_eq!(
            fades(GEOMETRIES[2]),
            ["CHR-12/500x200/capacity/drawer-fades"]
        );
        assert!(fades(GEOMETRIES[0]).is_empty());
        assert!(fades(GEOMETRIES[1]).is_empty());
        let last = *matrix(&[GEOMETRIES[2]]).last().unwrap();
        assert_eq!(last.scenario, Scenario::DrawerFades);
        assert_eq!(last.population.offered(), 100);
        assert_eq!(last.remote(), 0);
        let only = selected(&GEOMETRIES, Some("drawer-fades"), false);
        assert_eq!(only, [last]);
    }

    /// WMEAS-01 to WMEAS-03: once each, at 200x60 alone, of one release. Two
    /// have sessions with more lines than the 10,000 rows that are kept.
    #[test]
    fn the_web_monitors_cases_run_once_at_200x60() {
        let web = |geometry: Geometry| -> Vec<Case> {
            let cases = matrix(&[geometry]).into_iter();
            cases.filter(|case| case.scenario.web().is_some()).collect()
        };
        let cases = web(GEOMETRIES[1]);
        let ids: Vec<String> = cases.iter().map(ToString::to_string).collect();
        assert_eq!(
            ids,
            [
                "WMEAS-01/200x60/16/web-views",
                "WMEAS-01/200x60/100/web-room",
                "WMEAS-02/200x60/2/web-typing",
                "WMEAS-03/200x60/1/web-load",
            ]
        );
        assert!(web(GEOMETRIES[0]).is_empty() && web(GEOMETRIES[2]).is_empty());
        let history: Vec<u32> = cases.iter().map(|case| case.scenario.history()).collect();
        assert_eq!(history, [12_000, 0, 0, 12_000]);
        assert_eq!(Scenario::PassiveIdle.history(), 0);
        assert!(cases.iter().all(|case| case.releases == Releases::One));
    }

    /// Mixed releases have no fixture. The web monitor's cases are not run
    /// on Windows, and those of a real browser only where there is one.
    #[test]
    fn a_case_that_cannot_be_measured_says_why() {
        let reasons = |only: &str, windows: bool, browser: bool| -> Vec<Option<&str>> {
            let cases = selected(&[GEOMETRIES[1]], Some(only), true);
            let reasons = cases.iter().map(|case| case.left_out(windows, browser));
            reasons
                .map(|reason| reason.and_then(|reason| reason.split(' ').nth(1)))
                .collect()
        };
        assert_eq!(reasons("WMEAS", true, true), [Some("web"); 4]);
        assert_eq!(reasons("WMEAS", false, true), [None; 4]);
        let browser = Some("browser");
        assert_eq!(
            reasons("WMEAS", false, false),
            [None, None, browser, browser]
        );
        let passive = [None, Some("ten-release")];
        assert_eq!(
            reasons("/10/one-release/passive-idle", true, false),
            passive[..1]
        );
        assert_eq!(
            reasons("/10/ten-releases/passive-idle", false, true),
            passive[1..]
        );
    }

    /// The capacity case offers 100 sessions, as many as the others' largest.
    #[test]
    fn a_population_offers_its_sessions() {
        assert_eq!(Population::Sessions(10).offered(), 10);
        assert_eq!(Population::Capacity.offered(), 100);
    }

    /// Fixed rates: ten 72-byte lines a second in the background, 256 KiB a
    /// second from the selected session and from each remote session of a
    /// relay flood, and silence elsewhere.
    #[test]
    fn output_scenarios_write_at_their_fixed_rates_and_the_rest_are_silent() {
        let rates = |scenario: Scenario| {
            let rates = scenario.rates();
            (rates.background, rates.selected, rates.remote)
        };
        assert_eq!(rates(Scenario::BackgroundOutput), (720, 0, 0));
        assert_eq!(rates(Scenario::SustainedOutput), (0, 262_144, 0));
        assert_eq!(rates(Scenario::RelayFlood), (720, 0, 262_144));
        assert_eq!(rates(Scenario::DrawerFades), (720, 720, 0));
        assert_eq!(rates(Scenario::WebViews), (262_144, 262_144, 0));
        assert_eq!(rates(Scenario::WebTyping), (262_144, 0, 0));
        assert_eq!(rates(Scenario::WebRoom), (0, 0, 0));
        assert_eq!(rates(Scenario::WebLoad), (0, 0, 0));
        for scenario in SCENARIOS {
            if !matches!(
                scenario,
                Scenario::BackgroundOutput | Scenario::SustainedOutput
            ) {
                assert_eq!(rates(scenario), (0, 0, 0), "{scenario}");
            }
        }
    }
}
