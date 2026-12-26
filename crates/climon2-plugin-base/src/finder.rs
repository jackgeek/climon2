//! Finding the provider's program and checking that it is recent enough,
//! the same for every first-party plugin (FP-04, FP-05): where the option
//! `program` says, or else on `PATH` and then where the provider's own
//! installer puts it. It is never looked for in the working directory.
use crate::{Answer, Code, Event, Host, Options, Question, RunEnd, Trouble};
use std::{
    collections::VecDeque,
    env,
    ffi::OsStr,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

/// How long after a search that found nothing the next one is.
const RECHECK: Duration = Duration::from_secs(60);

/// The option every first-party plugin has for the program's place.
const OPTION: &str = "program";

/// How many parts of a version are read.
const VERSION_PARTS: usize = 4;

/// The command-line program a plugin drives.
pub struct Program {
    /// Its name, which is its file's without `.exe`.
    pub name: &'static str,
    /// The oldest version the plugin works with, as `[1, 104, 2]`.
    pub minimum: &'static [u32],
    /// The arguments that make it print its version.
    pub version: &'static [&'static str],
    /// Variables every run of it gets beside the plugin's own.
    pub environment: &'static [(&'static str, &'static str)],
    /// The files to try after `PATH`: where its own installer puts it on
    /// this system.
    pub places: fn() -> Vec<PathBuf>,
    /// What the user does on this system to get a recent one, in a few
    /// words: `install ... from <address>`. It never pipes a script into a
    /// shell.
    pub fix: fn() -> String,
}

impl Program {
    /// A command that runs the program at `path`.
    pub fn command(&self, path: &Path) -> Command {
        let mut command = Command::new(path);
        command.envs(self.environment.iter().copied());
        command
    }
}

/// How a search ended.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Found {
    /// The full path of a program that is recent enough.
    Program(PathBuf),
    /// None: what is wrong, for the state `retrying`. The finder looks
    /// again 60 seconds later by itself.
    Missing(Trouble),
}

/// Looks for one program, again and again until it is there.
pub struct Finder {
    program: &'static Program,
    named: Option<PathBuf>,
    /// The files of this search not yet asked for their version.
    left: VecDeque<PathBuf>,
    asking: Option<(PathBuf, Question)>,
    /// What was wrong with the first file of this search.
    wrong: Option<String>,
    again: Option<Duration>,
}

impl Finder {
    /// A finder of `program`, at the place the option `program` names if the
    /// user wrote it.
    ///
    /// # Errors
    ///
    /// When that is no full path, which would be looked for from the
    /// working directory.
    pub fn new(program: &'static Program, options: &Options) -> Result<Self, String> {
        let named = options.get(OPTION).and_then(|path| path.as_str());
        let named = named.map(PathBuf::from);
        if named.as_ref().is_some_and(|path| !path.is_absolute()) {
            return Err(format!("{OPTION} must be a full path"));
        }
        Ok(Self {
            program,
            named,
            left: VecDeque::new(),
            asking: None,
            wrong: None,
            again: None,
        })
    }

    /// Starts a search. It gives how it ended if it did already.
    pub fn look(&mut self, now: Duration, host: &mut Host) -> Option<Found> {
        self.left = self.files().filter(|file| file.is_file()).collect();
        self.wrong = None;
        self.again = None;
        self.next(now, host)
    }

    /// Goes on with the search, or starts one whose time has come, and
    /// gives how it ended if this ended it.
    pub fn turn(&mut self, now: Duration, event: &Event, host: &mut Host) -> Option<Found> {
        if let Some((file, question)) = &mut self.asking {
            let answer = question.turn(now, event, host)?;
            let file = std::mem::take(file);
            self.asking = None;
            return self.judged(now, file, &answer, host);
        }
        if self.again.is_some_and(|due| due <= now) {
            return self.look(now, host);
        }
        None
    }

    /// Takes `file`, or goes on to the next one.
    fn judged(
        &mut self,
        now: Duration,
        file: PathBuf,
        answer: &Answer,
        host: &mut Host,
    ) -> Option<Found> {
        if let Err(wrong) = self.program.judge(answer) {
            self.wrong.get_or_insert(wrong);
            return self.next(now, host);
        }
        Some(Found::Program(file))
    }

    /// When it wants a turn whatever happens.
    pub fn wakes(&self) -> Option<Duration> {
        let asking = self.asking.as_ref().map(|(_, question)| question.wakes());
        asking.or(self.again)
    }

    /// Asks the next file for its version, or gives up until later.
    fn next(&mut self, now: Duration, host: &mut Host) -> Option<Found> {
        if let Some(file) = self.left.pop_front() {
            let mut command = self.program.command(&file);
            command.args(self.program.version);
            self.asking = Some((file, Question::ask(now, command, host)));
            return None;
        }
        self.again = Some(now + RECHECK);
        let wrong = self.wrong.take();
        let wrong = wrong.unwrap_or_else(|| format!("{} was not found", self.program.name));
        let fix = (self.program.fix)();
        let message = format!(
            "{wrong}; {fix}, or set the option {OPTION} to the full path of one that works"
        );
        Some(Found::Missing(Trouble::new(Code::ProviderMissing, message)))
    }

    /// Every file that may be the program, the best first.
    fn files(&self) -> Box<dyn Iterator<Item = PathBuf>> {
        if let Some(named) = &self.named {
            return Box::new(std::iter::once(named.clone()));
        }
        let path = env::var_os("PATH").unwrap_or_default();
        let on_path = on_path(&path, self.program.name);
        Box::new(on_path.into_iter().chain((self.program.places)()))
    }
}

/// The file of the program `name` in each folder of `path`, but for those
/// that are no full path: they are in the working directory.
fn on_path(path: &OsStr, name: &str) -> Vec<PathBuf> {
    let file = format!("{name}{}", env::consts::EXE_SUFFIX);
    let folders = env::split_paths(path).filter(|folder| folder.is_absolute());
    folders.map(|folder| folder.join(&file)).collect()
}

impl Program {
    /// Whether what it answered when asked for its version is good enough,
    /// or what is wrong.
    fn judge(&self, answer: &Answer) -> Result<(), String> {
        let name = self.name;
        if answer.end == Some(RunEnd::NotStarted) {
            return Err(format!("{name} cannot be run"));
        }
        let version = version(&answer.output).or_else(|| version(&answer.errors));
        let version = version.filter(|_| answer.succeeded());
        let version = version.ok_or_else(|| format!("{name} did not say its version"))?;
        if version.as_slice() < self.minimum {
            let (is, needs) = (dotted(&version), dotted(self.minimum));
            return Err(format!("{name} is version {is}, older than {needs}"));
        }
        Ok(())
    }
}

/// The first version in `text`: numbers with a dot between them, whatever
/// stands around them, as in `OpenSSH_9.6p1`.
fn version(text: &str) -> Option<Vec<u32>> {
    let words = text.split(|part: char| !part.is_ascii_digit() && part != '.');
    words.map(numbers).find(|numbers| numbers.len() > 1)
}

/// The numbers of `word`, which holds only digits and dots; none if one is
/// missing or too large.
fn numbers(word: &str) -> Vec<u32> {
    let numbers = word.trim_matches('.').split('.').take(VERSION_PARTS);
    let numbers: Result<_, _> = numbers.map(str::parse).collect();
    numbers.unwrap_or_default()
}

fn dotted(version: &[u32]) -> String {
    let parts: Vec<String> = version.iter().map(u32::to_string).collect();
    parts.join(".")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Ask, Fixed, Kind, Opt, Run, Shown, Stream};
    use serde_json::json;
    use std::{ffi::OsString, fs};

    const NOW: Duration = Duration::from_millis(86_400_123);
    const MILLISECOND: Duration = Duration::from_millis(1);

    static PROVIDER: Program = Program {
        name: "climon2-no-such-provider",
        minimum: &[1, 104, 2],
        version: &["version", "--short"],
        environment: &[("PROVIDER_QUIET", "1")],
        places: || vec![env::temp_dir().join("climon2-no-such-place")],
        fix: || "install one from https://provider.example/".to_owned(),
    };

    const PROGRAM: &[Opt] = &[Opt {
        key: "program",
        kind: Kind::Text,
        description: "Where it is",
        shown: Shown::Example(Fixed::Text("/opt/provider")),
        retired: false,
    }];

    fn finder(program: Option<&Path>) -> Result<Finder, String> {
        let written = program.map_or(json!({}), |path| json!({"program": path}));
        let written = written.as_object().unwrap().clone();
        Finder::new(&PROVIDER, &Options::judge(PROGRAM, written).unwrap())
    }

    fn missing(wrong: &str) -> Found {
        let message = format!(
            "{wrong}; install one from https://provider.example/, \
             or set the option program to the full path of one that works"
        );
        Found::Missing(Trouble::new(Code::ProviderMissing, message))
    }

    /// Has `finder`, which is asking, hear `line` and an end with `end`.
    fn answers(
        finder: &mut Finder,
        host: &mut Host,
        run: Run,
        line: &str,
        end: RunEnd,
    ) -> Option<Found> {
        let line = line.to_owned();
        let stream = Stream::Output;
        assert_eq!(
            finder.turn(NOW, &Event::Printed { run, stream, line }, host),
            None
        );
        finder.turn(NOW, &Event::Ended { run, end }, host)
    }

    /// The run the finder asked for, of which program.
    fn started(host: &mut Host) -> (Run, PathBuf) {
        let Some(Ask::Start(run, command, _)) = host.asked() else {
            panic!("no run was asked for");
        };
        let arguments: Vec<_> = command.get_args().collect();
        assert_eq!(arguments, ["version", "--short"]);
        let variable = (OsStr::new("PROVIDER_QUIET"), Some(OsStr::new("1")));
        assert_eq!(command.get_envs().collect::<Vec<_>>(), [variable]);
        (run, command.get_program().into())
    }

    #[test]
    fn the_program_is_named_by_a_full_path_or_not_at_all() {
        for relative in ["provider", "./provider", "bin/provider"] {
            let refused = finder(Some(Path::new(relative))).err();
            assert_eq!(refused.unwrap(), "program must be a full path");
        }
        let named = env::temp_dir().join("provider");
        let finder = finder(Some(&named)).unwrap();
        assert_eq!(finder.files().collect::<Vec<_>>(), [named]);
        assert_eq!(finder.wakes(), None);
    }

    #[test]
    fn unnamed_it_is_looked_for_on_path_and_then_in_its_own_place() {
        let path = env::var_os("PATH").unwrap();
        let mut expected = on_path(&path, PROVIDER.name);
        assert!(!expected.is_empty());
        expected.extend((PROVIDER.places)());
        let finder = finder(None).unwrap();
        assert_eq!(finder.files().collect::<Vec<_>>(), expected);
    }

    #[test]
    fn a_folder_of_path_that_is_the_working_directorys_is_left_out() {
        let [one, two] = ["one", "two"].map(|name| env::temp_dir().join(name));
        let folders = ["", ".", "bin", ".."].map(OsString::from);
        let folders = [one.clone().into()].into_iter().chain(folders);
        let path = env::join_paths(folders.chain([two.clone().into()])).unwrap();
        let file = format!("provider{}", env::consts::EXE_SUFFIX);
        let expected = [one.join(&file), two.join(&file)];
        assert_eq!(on_path(&path, "provider"), expected);
    }

    /// The pair of the 60-second recheck, and the program appearing.
    #[test]
    fn it_looks_again_60_seconds_after_it_found_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("provider");
        let mut finder = finder(Some(&file)).unwrap();
        let host = &mut Host::default();
        // A folder of its name is no program.
        fs::create_dir(&file).unwrap();
        let nothing = missing("climon2-no-such-provider was not found");
        assert_eq!(finder.look(NOW, host), Some(nothing.clone()));
        let again = NOW + Duration::from_secs(60);
        assert_eq!(finder.wakes(), Some(again));
        assert_eq!(finder.turn(again - MILLISECOND, &Event::Due, host), None);
        assert_eq!(finder.wakes(), Some(again));
        assert_eq!(finder.turn(again, &Event::Due, host), Some(nothing));
        fs::remove_dir(&file).unwrap();
        fs::write(&file, "").unwrap();
        let later = again + Duration::from_secs(60);
        assert_eq!(finder.turn(later, &Event::Due, host), None);
        let (run, program) = started(host);
        assert_eq!(program, file);
        assert_eq!(finder.wakes(), Some(later + Duration::from_secs(15)));
        let found = answers(&mut finder, host, run, "1.104.2", RunEnd::Exited(Some(0)));
        assert_eq!(found, Some(Found::Program(file)));
        assert_eq!(finder.wakes(), None);
    }

    #[test]
    fn each_file_is_tried_and_the_first_is_the_one_that_is_told_of() {
        let folder = tempfile::tempdir().unwrap();
        let files = ["a", "b"].map(|name| folder.path().join(name));
        let mut finder = finder(None).unwrap();
        let host = &mut Host::default();
        let good = RunEnd::Exited(Some(0));
        for (second, end) in [
            ("2.0", Some(Found::Program(files[1].clone()))),
            (
                "none",
                Some(missing(
                    "climon2-no-such-provider is version 1.99, older than 1.104.2",
                )),
            ),
        ] {
            finder.left = files.clone().into();
            assert_eq!(finder.next(NOW, host), None);
            let (run, program) = started(host);
            assert_eq!(program, files[0]);
            assert_eq!(answers(&mut finder, host, run, "1.99", good), None);
            let (run, program) = started(host);
            assert_eq!(program, files[1]);
            assert_eq!(answers(&mut finder, host, run, second, good), end);
            // The next search starts with nothing wrong.
            finder.look(NOW, host);
        }
    }

    #[test]
    fn a_program_is_judged_by_the_version_it_says() {
        let answer = |output: &str, errors: &str, end| Answer {
            output: output.to_owned(),
            errors: errors.to_owned(),
            end,
        };
        let good = Some(RunEnd::Exited(Some(0)));
        for said in ["1.104.2", "1.104.3", "1.105", "provider v2.0-rc1 (go1.20)"] {
            assert_eq!(PROVIDER.judge(&answer(said, "", good)), Ok(()), "{said}");
            assert_eq!(PROVIDER.judge(&answer("", said, good)), Ok(()), "{said}");
        }
        let silent = "climon2-no-such-provider did not say its version";
        let failed = Some(RunEnd::Exited(Some(1)));
        for (answer, wrong) in [
            (
                answer("", "", Some(RunEnd::NotStarted)),
                "climon2-no-such-provider cannot be run",
            ),
            (answer("1.104.2", "", failed), silent),
            (answer("1.104.2", "", None), silent),
            (answer("version one", "", good), silent),
            (
                answer("1.104.1", "", good),
                "climon2-no-such-provider is version 1.104.1, older than 1.104.2",
            ),
        ] {
            assert_eq!(PROVIDER.judge(&answer), Err(wrong.to_owned()));
        }
    }

    #[test]
    fn a_version_is_the_first_numbers_with_dots_between_them() {
        for (text, read) in [
            (
                "OpenSSH_9.6p1 Ubuntu-3ubuntu13, OpenSSL 3.0.13",
                &[9, 6][..],
            ),
            ("OpenSSH_for_Windows_8.6p1, LibreSSL 3.4.3", &[8, 6]),
            ("ngrok version 3.39.14", &[3, 39, 14]),
            ("in 2026: 1.0.2214+ab.", &[1, 0, 2214]),
            ("1.2.3.4.5", &[1, 2, 3, 4]),
            ("1..2 then 3.4", &[3, 4]),
            ("99999999999.1", &[]),
        ] {
            assert_eq!(version(text).unwrap_or_default(), read, "{text}");
        }
    }
}
