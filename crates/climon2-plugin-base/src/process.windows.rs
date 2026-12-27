//! Windows: one `CreateProcessW` of the program by its full path. The
//! program is created inside a job of its own, so no instruction of it ever
//! runs outside that job. The job nests in the plugin's, which its host
//! made, lets nothing break away, and ends everything in it when its one
//! handle closes.
//!
//! The standard library's own start is not used: it can name no job, and
//! passes on every handle of the plugin's that can be inherited, which the
//! plugin's own three pipes can. Here a handle list names the program's
//! three streams.
//!
//! The program shares the plugin's console, which its host gave it with no
//! window, so none appears. It is the head of a console process group of
//! its own: Ctrl+Break can be sent to one group and reaches no program of
//! another, nor the plugin.
use crate::Stopping;
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString, c_void},
    fs::File,
    io::{self, PipeWriter},
    iter,
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
    },
    path::Path,
    process::Command,
    ptr,
};
use windows_sys::{
    Win32::{
        Foundation::{FALSE, HANDLE_FLAG_INHERIT, SetHandleInformation, TRUE},
        System::{
            Console::{CTRL_BREAK_EVENT, GenerateConsoleCtrlEvent},
            JobObjects::{
                CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
                SetInformationJobObject, TerminateJobObject,
            },
            Threading::{
                CREATE_NEW_PROCESS_GROUP, CREATE_UNICODE_ENVIRONMENT, CreateProcessW,
                DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, GetExitCodeProcess,
                INFINITE, InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROC_THREAD_ATTRIBUTE_JOB_LIST,
                PROCESS_INFORMATION, STARTF_USESTDHANDLES, STARTUPINFOEXW,
                UpdateProcThreadAttribute, WaitForSingleObject,
            },
        },
    },
    core::BOOL,
};

/// The exit code of what a kill ends.
const KILLED: u32 = 1;

pub(super) struct Process {
    /// The program's own process. While this is open its number names no
    /// other process.
    process: OwnedHandle,
    /// That number, which is its console process group's too.
    pid: u32,
    /// The job of this one start: the program and everything it starts. No
    /// other process has a handle to it.
    job: OwnedHandle,
}

impl Process {
    /// `command`'s folder is not read: no plugin sets one.
    pub(super) fn start(
        command: Command,
        output: PipeWriter,
        errors: PipeWriter,
    ) -> io::Result<Self> {
        let mut start = Start::of(&command)?;
        let nothing = File::open(r"\\.\NUL")?;
        let job = kill_on_close_job()?;
        let streams = [
            nothing.as_raw_handle(),
            output.as_raw_handle(),
            errors.as_raw_handle(),
        ];
        let (process, pid) = start.create(streams, job.as_raw_handle())?;
        Ok(Self { process, pid, job })
    }

    pub(super) fn ask(&self, stopping: Stopping) -> bool {
        // The call takes no pointers. The process is open, so the number
        // names its group and no other.
        stopping != Stopping::AtOnce
            && check(unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, self.pid) }).is_ok()
    }

    pub(super) fn kill(&mut self) {
        // The job is open. One with nothing left in it takes this too.
        unsafe { TerminateJobObject(self.job.as_raw_handle(), KILLED) };
    }

    /// What the program started ends here with it. That may hold the
    /// program's streams, which then would not close.
    pub(super) fn reap(&mut self) -> Option<i32> {
        wait_for(&self.process);
        self.kill();
        let mut code = u32::default();
        // The handle is open, and the call writes one u32.
        let read = check(unsafe { GetExitCodeProcess(self.process.as_raw_handle(), &mut code) });
        read.ok().map(|()| code.cast_signed())
    }

    pub(super) fn watch(&self) -> io::Result<Watch> {
        self.process.try_clone().map(Watch)
    }
}

pub(super) struct Watch(OwnedHandle);

impl Watch {
    pub(super) fn wait(self) {
        wait_for(&self.0);
    }
}

fn wait_for(process: &OwnedHandle) {
    // The handle is open for as long as the call lasts.
    unsafe { WaitForSingleObject(process.as_raw_handle(), INFINITE) };
}

fn is_exe(program: &Path) -> bool {
    let extension = program.extension();
    extension.is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
}

/// A new job that ends whatever is left in it when its last handle closes.
/// No program inherits the handle, and nothing in the job may break away.
fn kill_on_close_job() -> io::Result<OwnedHandle> {
    // An anonymous job with default security.
    let raw = unsafe { CreateJobObjectW(ptr::null(), ptr::null()) };
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    // `raw` is a new job handle that nothing else owns.
    let job = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut information = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    information.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // The call reads one structure of the size given.
    check(unsafe {
        SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            (&raw const information).cast(),
            size_of_val(&information) as u32,
        )
    })?;
    Ok(job)
}

/// What `CreateProcessW` is given. The strings are NUL-terminated.
struct Start {
    program: Vec<u16>,
    line: Vec<u16>,
    environment: Vec<u16>,
}

impl Start {
    fn of(command: &Command) -> io::Result<Self> {
        let program = command.get_program();
        if !is_exe(Path::new(program)) {
            // Windows runs a script by its interpreter, which reads the
            // arguments by rules of its own.
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Ok(Self {
            program: wide(program)?,
            line: command_line(iter::once(program).chain(command.get_args()))?,
            environment: environment(std::env::vars_os(), command.get_envs())?,
        })
    }

    /// Starts it inside `job`, with `streams` as its standard input, output
    /// and error and as all that it inherits. Gives its process and number.
    fn create(
        &mut self,
        streams: [RawHandle; 3],
        job: RawHandle,
    ) -> io::Result<(OwnedHandle, u32)> {
        streams.into_iter().try_for_each(inheritable)?;
        let mut attributes = attributes(&streams, &job)?;
        let mut startup = STARTUPINFOEXW::default();
        startup.StartupInfo.cb = size_of_val(&startup) as u32;
        startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        [
            startup.StartupInfo.hStdInput,
            startup.StartupInfo.hStdOutput,
            startup.StartupInfo.hStdError,
        ] = streams;
        startup.lpAttributeList = attributes.list();
        let mut information = PROCESS_INFORMATION::default();
        // NUL-terminated program, mutable command line and environment, this
        // process's own folder, and the extended startup information, whose
        // lists name open handles that outlive the call.
        check(unsafe {
            CreateProcessW(
                self.program.as_ptr(),
                self.line.as_mut_ptr(),
                ptr::null(),
                ptr::null(),
                TRUE,
                CREATE_NEW_PROCESS_GROUP
                    | CREATE_UNICODE_ENVIRONMENT
                    | EXTENDED_STARTUPINFO_PRESENT,
                self.environment.as_ptr().cast(),
                ptr::null(),
                &startup.StartupInfo,
                &mut information,
            )
        })?;
        // Both handles are new and owned by nothing else.
        unsafe {
            drop(OwnedHandle::from_raw_handle(information.hThread));
            let process = OwnedHandle::from_raw_handle(information.hProcess);
            Ok((process, information.dwProcessId))
        }
    }
}

/// A process thread attribute list of a fixed number of attributes.
struct Attributes {
    buffer: Vec<u64>,
}

impl Attributes {
    fn new(count: u32) -> io::Result<Self> {
        let mut size = usize::default();
        // Asks for the size only; this call fails by design.
        unsafe { InitializeProcThreadAttributeList(ptr::null_mut(), count, 0u32, &mut size) };
        let mut attributes = Self {
            buffer: vec![u64::default(); size.div_ceil(8)],
        };
        // The buffer holds `size` bytes, aligned for the list.
        check(unsafe {
            InitializeProcThreadAttributeList(attributes.list(), count, 0u32, &mut size)
        })?;
        Ok(attributes)
    }

    fn list(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        self.buffer.as_mut_ptr().cast()
    }

    /// `value` must outlive every use of the list.
    fn update<T>(&mut self, attribute: u32, value: &T) -> io::Result<()> {
        // As the caller guarantees.
        check(unsafe {
            UpdateProcThreadAttribute(
                self.list(),
                0u32,
                attribute as usize,
                ptr::from_ref(value).cast::<c_void>(),
                size_of::<T>(),
                ptr::null_mut(),
                ptr::null(),
            )
        })
    }
}

impl Drop for Attributes {
    fn drop(&mut self) {
        // The list was initialized in `new`.
        unsafe { DeleteProcThreadAttributeList(self.list()) };
    }
}

/// The attributes that name `job` and, as all it inherits, `streams`.
fn attributes(streams: &[RawHandle; 3], job: &RawHandle) -> io::Result<Attributes> {
    let mut attributes = Attributes::new(2)?;
    attributes.update(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, streams)?;
    attributes.update(PROC_THREAD_ATTRIBUTE_JOB_LIST, job)?;
    Ok(attributes)
}

/// Makes `stream` a handle a program can inherit. Only a handle list passes
/// it on.
fn inheritable(stream: RawHandle) -> io::Result<()> {
    // The handle is open.
    check(unsafe { SetHandleInformation(stream, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) })
}

fn check(result: BOOL) -> io::Result<()> {
    if result == FALSE {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// The variables `own`, as `set` changes them: a name with a value is set,
/// and one without is taken out. Windows ignores the case of a name.
fn environment<'a>(
    own: impl Iterator<Item = (OsString, OsString)>,
    set: impl Iterator<Item = (&'a OsStr, Option<&'a OsStr>)>,
) -> io::Result<Vec<u16>> {
    let mut variables: BTreeMap<OsString, OsString> = BTreeMap::new();
    let mut put = |name: &OsStr, value: Option<&OsStr>| {
        let key = name.to_ascii_uppercase();
        match value {
            Some(value) => variables.insert(key, [name, value].join(OsStr::new("="))),
            None => variables.remove(&key),
        };
    };
    own.for_each(|(name, value)| put(&name, Some(&value)));
    set.for_each(|(name, value)| put(name, value));
    let mut block = Vec::new();
    for variable in variables.values() {
        block.extend(wide(variable)?);
    }
    // An empty string ends the block; the second unit is its own.
    block.extend([0u16, 0u16]);
    Ok(block)
}

/// `text` as a NUL-terminated UTF-16 string.
///
/// # Errors
///
/// When it holds a NUL, which would cut it short.
fn wide(text: &OsStr) -> io::Result<Vec<u16>> {
    let mut units: Vec<u16> = text.encode_wide().collect();
    if units.contains(&0u16) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    units.push(0u16);
    Ok(units)
}

/// The command line of `words`, NUL-terminated, each word quoted as the
/// Microsoft C runtime parses it.
fn command_line<'a>(words: impl Iterator<Item = &'a OsStr>) -> io::Result<Vec<u16>> {
    let quoted: Vec<OsString> = words.map(quoted).collect();
    wide(&quoted.join(OsStr::new(" ")))
}

/// `word` in quotes. A quote in it, and each backslash that stands before
/// one, has a backslash of its own.
fn quoted(word: &OsStr) -> OsString {
    let mut units = vec![QUOTE];
    let mut backslashes = usize::default();
    for unit in word.encode_wide() {
        if unit == QUOTE {
            units.extend(iter::repeat_n(BACKSLASH, backslashes + 1));
        }
        backslashes = if unit == BACKSLASH {
            backslashes + 1
        } else {
            0
        };
        units.push(unit);
    }
    units.extend(iter::repeat_n(BACKSLASH, backslashes));
    units.push(QUOTE);
    OsString::from_wide(&units)
}

const QUOTE: u16 = b'"' as u16;
const BACKSLASH: u16 = b'\\' as u16;

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_provider_stand_in::{End, Program, ProviderStandIn, Script};
    use std::io::{Read, pipe};

    /// A stand-in in a folder with a space in its name, which prints what
    /// `stdout` says and exits with 7.
    fn provider() -> (tempfile::TempDir, ProviderStandIn) {
        let folder = tempfile::tempdir().unwrap();
        let spaced = folder.path().join("Program Files");
        std::fs::create_dir(&spaced).unwrap();
        let provider = ProviderStandIn::install(Program::Ssh, &spaced);
        let script = r#"{"program": "ssh", "source": {"by-hand": "a test of the plugin base"},
            "run": [{"stdout": "out"}, {"stderr": "err"}], "then": {"exit": 7}}"#;
        provider.answer(&[], Script::parse(script).unwrap());
        (folder, provider)
    }

    fn start(command: Command) -> io::Result<(Process, [io::PipeReader; 2])> {
        let (output, its_output) = pipe()?;
        let (errors, its_errors) = pipe()?;
        let process = Process::start(command, its_output, its_errors)?;
        Ok((process, [output, errors]))
    }

    /// Each argument arrives as it was given, whatever is in it, and so do
    /// the variables: the plugin's own, but for the one that is set and the
    /// one that is taken out, by names in another case.
    #[test]
    fn a_program_gets_its_arguments_its_variables_and_its_two_streams() {
        let (_folder, provider) = provider();
        let arguments = [
            "serve",
            "",
            "two words",
            r#"say "hi""#,
            r"C:\a folder\",
            r#"\\"\"#,
            "tab\there",
            "café",
        ];
        let mut command = Command::new(provider.path());
        command.args(arguments);
        command.env("cargo_pkg_name", "set").env("NEW", "a=b");
        command.env_remove("cargo_pkg_version");
        let (mut process, streams) = start(command).unwrap();
        let said = streams.map(|stream| io::read_to_string(stream).unwrap());
        assert_eq!(said, ["out", "err"]);
        process.watch().unwrap().wait();
        assert_eq!(process.reap(), Some(7));
        let call = provider.wait_for_call(&[], 1);
        assert_eq!(call.arguments(), arguments);
        let variable = |name| call.environment(name);
        assert_eq!(variable("cargo_pkg_name").as_deref(), Some("set"));
        assert_eq!(variable("CARGO_PKG_NAME"), None);
        assert_eq!(variable("CARGO_PKG_VERSION"), None);
        assert_eq!(variable("NEW").as_deref(), Some("a=b"));
        let own = std::env::var("CARGO_MANIFEST_DIR").unwrap();
        assert_eq!(variable("CARGO_MANIFEST_DIR"), Some(own));
    }

    /// A program that is killed is gone when it is reaped, and its streams
    /// close.
    #[test]
    fn a_killed_program_ends_with_the_code_of_a_kill() {
        let (_folder, provider) = provider();
        let script = r#"{"program": "ssh", "source": {"by-hand": "a test of the plugin base"},
            "run": [], "then": "stays"}"#;
        provider.answer(&["stays"], Script::parse(script).unwrap());
        let mut command = Command::new(provider.path());
        command.arg("stays");
        let (mut process, streams) = start(command).unwrap();
        let call = provider.wait_for_call(&["stays"], 1);
        process.kill();
        assert_eq!(process.reap(), Some(1));
        for mut stream in streams {
            assert_eq!(stream.read(&mut [0]).unwrap(), 0);
        }
        assert_eq!(call.wait_for_end(), End::Killed);
        // Once more is nothing.
        process.kill();
    }

    /// A NUL would cut a text short, so the program would get another one.
    #[test]
    fn a_text_with_a_nul_in_it_starts_nothing() {
        let (_folder, provider) = provider();
        let refused = |command| {
            let error = start(command).err().unwrap();
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        };
        let command = || Command::new(provider.path());
        let mut argument = command();
        argument.arg("a\0b");
        refused(argument);
        let mut variable = command();
        variable.env("NAME", "a\0b");
        refused(variable);
        assert!(provider.calls().is_empty());
    }

    /// Windows itself refuses what is there and is no program.
    #[test]
    fn a_file_that_is_no_program_is_an_error() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("ssh.EXE");
        assert!(start(Command::new(&file)).is_err());
        std::fs::write(&file, "this is no program").unwrap();
        assert!(start(Command::new(&file)).is_err());
    }
}
