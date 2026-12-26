//! The console a client bridges on Windows (#321): one thread reads its
//! input and one writes its output, each through a bounded channel, and
//! each signals a manual-reset event the client's wait watches (ADR 0003,
//! "Multiplexing"). Only key-down records become input: their characters
//! are UTF-16, sent on as UTF-8. A window-size record is a resize. Output is
//! cut only between whole UTF-8 characters.
use super::{RESIZED, check, raw, window_size};
use crate::{
    notifier::Notifier,
    waiting::{self, Interest, Watch},
};
use climon2_core::{protocol::TerminalSize, utf8};
use std::{
    fs::File,
    io::{self, Read, Write},
    os::windows::io::{AsHandle, BorrowedHandle},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender, TryRecvError},
    },
    thread::{self, JoinHandle},
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::{
        Console::{INPUT_RECORD, KEY_EVENT, ReadConsoleInputW, WINDOW_BUFFER_SIZE_EVENT},
        Threading::WaitForSingleObject,
    },
};

/// The most input records one read takes.
const RECORDS: usize = 128;
/// How long the input thread waits for input before it looks at its stop
/// flag again.
const INPUT_POLL: Duration = Duration::from_millis(50);
/// The most output one write queues, and how many writes the queue holds:
/// together the 64 KiB of output the bridge lets wait on Unix.
const OUTPUT_CHUNK: usize = 16 * 1024;
const QUEUED: usize = 4;
/// How long the end of a bridge waits for queued output to reach the console.
const DRAIN: Duration = Duration::from_secs(5);

/// The console while a client bridges it or the monitor owns it (#285):
/// input read and output written without blocking, each with the wait
/// slot that is ready when it can make progress. Reading 0 bytes means
/// the console hung up.
pub(in crate::terminal) struct Bridged {
    keys: Receiver<Vec<u8>>,
    /// Received input not yet read.
    unread: Vec<u8>,
    /// Signalled while input may wait.
    typed: Arc<Notifier>,
    screen: SyncSender<Vec<u8>>,
    /// Signalled while the output queue may have room.
    room: Arc<Notifier>,
    /// The start of a character whose rest has not been written yet.
    carry: Vec<u8>,
    stop: Arc<AtomicBool>,
    reader: Option<JoinHandle<()>>,
    writer: Option<JoinHandle<()>>,
}

impl Bridged {
    /// Starts the threads for the console's input, `terminal`, and for
    /// stdout.
    pub(in crate::terminal) fn new(terminal: File) -> io::Result<Self> {
        let output = File::from(io::stdout().as_handle().try_clone_to_owned()?);
        let (typed, room) = (Arc::new(Notifier::new()?), Arc::new(Notifier::new()?));
        let stop = Arc::new(AtomicBool::new(false));
        let (keys, received) = mpsc::sync_channel(QUEUED);
        let reader = Reader {
            console: terminal,
            keys,
            typed: typed.clone(),
            stop: stop.clone(),
        };
        let reader = thread::spawn(move || reader.run());
        let (screen, chunks) = mpsc::sync_channel(QUEUED);
        let space = room.clone();
        let writer = thread::spawn(move || write_console(output, &chunks, &space));
        room.set(true);
        Ok(Self {
            keys: received,
            unread: Vec::new(),
            typed,
            screen,
            room,
            carry: Vec::new(),
            stop,
            reader: Some(reader),
            writer: Some(writer),
        })
    }

    pub(in crate::terminal) fn watch_input(&self) -> Watch<'_> {
        self.typed.watch()
    }

    pub(in crate::terminal) fn watch_output(&self) -> Watch<'_> {
        self.room.watch()
    }

    pub(in crate::terminal) fn size(&self) -> io::Result<TerminalSize> {
        window_size()
    }

    /// Queues `chunk`; a full queue is `WouldBlock`.
    fn queue(&self, chunk: Vec<u8>) -> io::Result<()> {
        // Cleared before the send, so the output thread's next taking sets it
        // again. Spelled `bool::default()`, false: leaving it set would only
        // make the waiter spin until the thread takes a chunk, an equivalent
        // mutant.
        self.room.set(bool::default());
        self.screen
            .try_send(chunk)
            .map_err(|_| io::Error::from(io::ErrorKind::WouldBlock))?;
        self.room.set(true);
        Ok(())
    }

    /// Takes the next chunk of input; `None` when there is none yet, and an
    /// empty chunk once the console hung up.
    fn receive(&mut self) -> Option<Vec<u8>> {
        // Cleared before the look, so the input thread's next send sets it
        // again. Spelled `bool::default()`, false: leaving it set would only
        // make the waiter spin, an equivalent mutant.
        self.typed.set(bool::default());
        match self.keys.try_recv() {
            Ok(chunk) => {
                // More may wait behind it.
                self.typed.set(true);
                Some(chunk)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Vec::new()),
        }
    }

    /// Queues the start of a character that never got its rest, closes the
    /// queue and waits up to `DRAIN` for the output thread to write it all.
    fn drain(&mut self) {
        let carry = std::mem::take(&mut self.carry);
        let _ = self.queue(carry);
        self.screen = mpsc::sync_channel(QUEUED).0;
        let writer = self.writer.take().expect("one drain");
        // A thread's handle is signalled once it has ended.
        let _ = waiting::wait(&mut [Watch::new(writer.as_handle(), Interest::Read)], DRAIN);
    }
}

impl Read for Bridged {
    /// `WouldBlock` while no input waits; 0 bytes once the console hung up.
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        if self.unread.is_empty() {
            self.unread = self.receive().ok_or(io::ErrorKind::WouldBlock)?;
        }
        let count = bytes.len().min(self.unread.len());
        bytes[..count].copy_from_slice(&self.unread[..count]);
        self.unread.drain(..count);
        Ok(count)
    }
}

impl Write for Bridged {
    /// Takes up to one chunk, queueing it up to the last whole character;
    /// the start of a character waits for its rest.
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let taken = bytes.len().min(OUTPUT_CHUNK);
        let mut chunk = [self.carry.as_slice(), &bytes[..taken]].concat();
        let rest = chunk.split_off(utf8::whole_characters(&chunk));
        self.queue(chunk)?;
        self.carry = rest;
        Ok(taken)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for Bridged {
    /// Stops reading, then gives queued output its chance to be written.
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Unblocks a reader waiting for room in the queue.
        self.keys = mpsc::sync_channel(QUEUED).1;
        let _ = self.reader.take().expect("one drop").join();
        self.drain();
    }
}

/// The input thread's state.
struct Reader {
    console: File,
    keys: SyncSender<Vec<u8>>,
    typed: Arc<Notifier>,
    stop: Arc<AtomicBool>,
}

impl Reader {
    /// Reads until told to stop or nothing receives. A console that fails is
    /// a hang-up, which the bridge reads as 0 bytes.
    fn run(self) {
        let mut decoder = Keys::default();
        while !self.stop.load(Ordering::SeqCst) {
            let Ok(records) = self.records() else {
                // Closed before the signal, so the read it wakes sees the
                // hang-up rather than an empty queue.
                drop(self.keys);
                self.typed.set(true);
                return;
            };
            // A console that fails here fails the next look too.
            let more = || self.look(Duration::ZERO).unwrap_or_default();
            if self.forward(whole(records, more), &mut decoder).is_err() {
                return;
            }
        }
    }

    fn forward(&self, records: Vec<INPUT_RECORD>, decoder: &mut Keys) -> Result<(), ()> {
        RESIZED.fetch_or(resized(&records), Ordering::SeqCst);
        let bytes = decoder.feed(&records);
        if !bytes.is_empty() {
            self.keys.send(bytes).map_err(drop)?;
            self.typed.set(true);
        }
        Ok(())
    }

    fn records(&self) -> io::Result<Vec<INPUT_RECORD>> {
        self.look(INPUT_POLL)
    }

    fn look(&self, wait: Duration) -> io::Result<Vec<INPUT_RECORD>> {
        records_within(self.console.as_handle(), RECORDS, wait)
    }
}

/// `records`, and `more` after them while they type an Escape last and more
/// wait: a read cut after the Escape of a mouse report or a key would let
/// it be taken for a pressed one (#2316).
fn whole(
    mut records: Vec<INPUT_RECORD>,
    mut more: impl FnMut() -> Vec<INPUT_RECORD>,
) -> Vec<INPUT_RECORD> {
    while ends_with_escape(&records) {
        let next = more();
        if next.is_empty() {
            break;
        }
        records.extend(next);
    }
    records
}

/// Whether the last character `records` type is an Escape.
fn ends_with_escape(records: &[INPUT_RECORD]) -> bool {
    let last = records.iter().rev().find_map(|record| typed(record).pop());
    last == Some(0x1b)
}

/// Up to `most` of the records waiting, after waiting up to `INPUT_POLL`
/// for any.
pub(in crate::terminal) fn wait_records(
    console: BorrowedHandle<'_>,
    most: usize,
) -> io::Result<Vec<INPUT_RECORD>> {
    records_within(console, most, INPUT_POLL)
}

/// Up to `most` of the records waiting, after waiting up to `wait` for any.
fn records_within(
    console: BorrowedHandle<'_>,
    most: usize,
    wait: Duration,
) -> io::Result<Vec<INPUT_RECORD>> {
    let handle = raw(console);
    let milliseconds = u32::try_from(wait.as_millis()).unwrap_or_default();
    // SAFETY: a console input handle the caller owns.
    match unsafe { WaitForSingleObject(handle, milliseconds) } {
        WAIT_OBJECT_0 => read_records(handle, most),
        WAIT_TIMEOUT => Ok(Vec::new()),
        _ => Err(io::Error::last_os_error()),
    }
}

fn read_records(handle: HANDLE, most: usize) -> io::Result<Vec<INPUT_RECORD>> {
    let mut records = vec![INPUT_RECORD::default(); most];
    let mut count = 0u32;
    let length = u32::try_from(most).unwrap_or(u32::MAX);
    // SAFETY: room for `most` records; the call writes `count` of them.
    check(unsafe { ReadConsoleInputW(handle, records.as_mut_ptr(), length, &mut count) })?;
    records.truncate(count as usize);
    Ok(records)
}

/// Test hook: appends one line for each record a prompt took to the file
/// `CLIMON2_PROMPT_TRACE` names, so a test whose key started nothing can
/// say whether the key reached the prompt.
#[cfg(feature = "test-hooks")]
pub(in crate::terminal) fn trace(records: &[INPUT_RECORD]) {
    if let Some(path) = std::env::var_os("CLIMON2_PROMPT_TRACE") {
        append_trace(std::path::Path::new(&path), records);
    }
}

/// Appends `records`' lines to the file at `path`, creating it if missing.
#[cfg(feature = "test-hooks")]
fn append_trace(path: &std::path::Path, records: &[INPUT_RECORD]) {
    let lines: String = records.iter().map(described).collect();
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = file.write_all(lines.as_bytes());
    }
}

/// One line saying what `record` is: a key with its direction, character,
/// virtual key and repeat count; a window size; or another type's number.
#[cfg(feature = "test-hooks")]
fn described(record: &INPUT_RECORD) -> String {
    match u32::from(record.EventType) {
        KEY_EVENT => {
            // SAFETY: a key record's active member is its key event.
            let key = unsafe { record.Event.KeyEvent };
            // SAFETY: the character is UTF-16 under ReadConsoleInputW.
            let unit = unsafe { key.uChar.UnicodeChar };
            format!(
                "key down={} unit={unit:04x} vk={:02x} repeat={}\n",
                key.bKeyDown, key.wVirtualKeyCode, key.wRepeatCount
            )
        }
        WINDOW_BUFFER_SIZE_EVENT => "size\n".to_owned(),
        other => format!("other {other}\n"),
    }
}

/// Whether any record is a window-size record.
fn resized(records: &[INPUT_RECORD]) -> bool {
    records
        .iter()
        .any(|record| u32::from(record.EventType) == WINDOW_BUFFER_SIZE_EVENT)
}

/// The characters a key-down record types, once per repeat; none for any
/// other record.
fn typed(record: &INPUT_RECORD) -> Vec<u16> {
    if u32::from(record.EventType) != KEY_EVENT {
        return Vec::new();
    }
    // SAFETY: a key record's active member is its key event, whose character
    // is UTF-16 under ReadConsoleInputW.
    let (key, unit) = unsafe {
        (
            record.Event.KeyEvent,
            record.Event.KeyEvent.uChar.UnicodeChar,
        )
    };
    let count = if key.bKeyDown != 0 && unit != 0 {
        key.wRepeatCount
    } else {
        0
    };
    vec![unit; usize::from(count)]
}

/// Turns key records into UTF-8, keeping a high surrogate that ends one read
/// for the low surrogate that starts the next.
#[derive(Default)]
pub(in crate::terminal) struct Keys {
    high: Option<u16>,
}

impl Keys {
    pub(in crate::terminal) fn feed(&mut self, records: &[INPUT_RECORD]) -> Vec<u8> {
        let mut units: Vec<u16> = self.high.take().into_iter().collect();
        units.extend(records.iter().flat_map(typed));
        if units
            .last()
            .is_some_and(|unit| (0xD800..0xDC00).contains(unit))
        {
            self.high = units.pop();
        }
        String::from_utf16_lossy(&units).into_bytes()
    }
}

/// The output thread: writes each queued chunk, in full, until the queue
/// closes. Taking a chunk makes room. Once the console fails, chunks are
/// only taken: a failed console has hung up, which its input reports.
fn write_console(mut console: File, chunks: &Receiver<Vec<u8>>, room: &Notifier) {
    let mut working = true;
    for chunk in chunks {
        room.set(true);
        working = working && console.write_all(&chunk).is_ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::core::BOOL;

    fn key(unit: u16, down: bool, repeat: u16) -> INPUT_RECORD {
        let mut record = INPUT_RECORD {
            EventType: KEY_EVENT as u16,
            ..INPUT_RECORD::default()
        };
        record.Event.KeyEvent.bKeyDown = BOOL::from(down);
        record.Event.KeyEvent.wRepeatCount = repeat;
        record.Event.KeyEvent.uChar.UnicodeChar = unit;
        record
    }

    #[cfg(feature = "test-hooks")]
    #[test]
    fn a_traced_record_says_what_it_is() {
        assert_eq!(
            described(&key(0x0d, true, 1)),
            "key down=1 unit=000d vk=00 repeat=1\n"
        );
        assert_eq!(described(&resize()), "size\n");
        let focus = INPUT_RECORD {
            EventType: 0x10,
            ..INPUT_RECORD::default()
        };
        assert_eq!(described(&focus), "other 16\n");
    }

    #[cfg(feature = "test-hooks")]
    #[test]
    fn the_trace_creates_its_file_and_appends_to_it() {
        let path =
            std::env::temp_dir().join(format!("climon2-prompt-trace-{}.txt", std::process::id()));
        let _ = std::fs::remove_file(&path);
        append_trace(&path, &[key(u16::from(b'a'), true, 1)]);
        append_trace(&path, &[resize()]);
        let traced = std::fs::read_to_string(&path).expect("the trace");
        let _ = std::fs::remove_file(&path);
        assert_eq!(traced, "key down=1 unit=0061 vk=00 repeat=1\nsize\n");
    }

    fn resize() -> INPUT_RECORD {
        INPUT_RECORD {
            EventType: WINDOW_BUFFER_SIZE_EVENT as u16,
            ..INPUT_RECORD::default()
        }
    }

    #[test]
    fn only_key_down_characters_are_typed_once_per_repeat() {
        let mut keys = Keys::default();
        let records = [
            key(u16::from(b'a'), true, 1),
            key(u16::from(b'a'), false, 1),
            key(u16::from(b'b'), true, 3),
            // A modifier alone types nothing.
            key(0, true, 1),
            resize(),
            key(0x03, true, 1),
            key(0x03, false, 1),
        ];
        assert_eq!(keys.feed(&records), b"abbb\x03");
    }

    #[test]
    fn the_key_up_record_that_accompanies_ctrl_break_types_nothing() {
        // Windows Terminal sends no key-down for Ctrl+Break, only a key-up
        // carrying ETX (#326).
        let mut keys = Keys::default();
        assert_eq!(keys.feed(&[key(0x03, false, 1)]), b"");
    }

    #[test]
    fn a_surrogate_pair_split_across_reads_is_one_character() {
        let mut keys = Keys::default();
        assert_eq!(
            keys.feed(&[key(u16::from(b'x'), true, 1), key(0xD83D, true, 1)]),
            b"x"
        );
        assert_eq!(keys.feed(&[key(0xDE00, true, 1)]), "\u{1F600}".as_bytes());
        // A lone surrogate is a replacement character, not held for good.
        assert_eq!(keys.feed(&[key(0xDE00, true, 1)]), "\u{FFFD}".as_bytes());
        assert_eq!(keys.feed(&[key(0xD83D, true, 1)]), b"");
        assert_eq!(
            keys.feed(&[key(u16::from(b'y'), true, 1)]),
            "\u{FFFD}y".as_bytes()
        );
        assert_eq!(keys.feed(&[key(0xDBFF, true, 1)]), b"");
        assert_eq!(keys.feed(&[key(0xDFFF, true, 1)]), "\u{10FFFF}".as_bytes());
        assert_eq!(keys.feed(&[key(0xDC00, true, 1)]), "\u{FFFD}".as_bytes());
    }

    /// #2316: records whose last character is an Escape are read on from,
    /// past records that type nothing, until another character follows it
    /// or none wait; any others are left as they are.
    #[test]
    fn records_end_with_an_escape_only_when_none_wait_behind_it() {
        let escape = || [key(0x1b, true, 1), key(0x1b, false, 1)].to_vec();
        let wholly = |first: Vec<INPUT_RECORD>, waiting: Vec<Vec<INPUT_RECORD>>| {
            let mut waiting = waiting.into_iter();
            let records = whole(first, || waiting.next().unwrap_or_default());
            (Keys::default().feed(&records), waiting.count())
        };
        let typed = |unit: u8| vec![key(u16::from(unit), true, 1)];
        assert_eq!(
            wholly(escape(), vec![vec![resize()], typed(b'['), typed(b'A')]),
            (b"\x1b[".to_vec(), 1)
        );
        assert_eq!(wholly(escape(), vec![]), (b"\x1b".to_vec(), 0));
        assert_eq!(wholly(typed(b'a'), vec![typed(b'b')]), (b"a".to_vec(), 1));
        assert_eq!(wholly(vec![resize()], vec![typed(b'b')]), (vec![], 1));
    }

    #[test]
    fn a_window_size_record_is_a_resize() {
        assert!(resized(&[key(u16::from(b'a'), true, 1), resize()]));
        assert!(!resized(&[key(u16::from(b'a'), true, 1)]));
    }

    #[test]
    fn queued_output_leaves_room_signalled_until_the_queue_is_full() {
        // No output thread takes chunks, so only `queue` sets the room.
        let (screen, _chunks) = mpsc::sync_channel(QUEUED);
        let room = Arc::new(Notifier::new().expect("a notifier"));
        let mut bridged = Bridged {
            keys: mpsc::sync_channel(QUEUED).1,
            unread: Vec::new(),
            typed: Arc::new(Notifier::new().expect("a notifier")),
            screen,
            room,
            carry: Vec::new(),
            stop: Arc::new(AtomicBool::new(false)),
            reader: Some(thread::spawn(|| {})),
            writer: Some(thread::spawn(|| {})),
        };
        let has_room =
            |bridged: &Bridged| waiting::wait(&mut [bridged.watch_output()], Duration::ZERO);
        assert_eq!(has_room(&bridged).expect("a wait"), 0);
        for _ in 0..QUEUED {
            assert_eq!(bridged.write(b"x").expect("a write"), 1);
            assert_eq!(has_room(&bridged).expect("a wait"), 1);
        }
        let full = bridged.write(b"x").expect_err("a full queue");
        assert_eq!(full.kind(), io::ErrorKind::WouldBlock);
        assert_eq!(has_room(&bridged).expect("a wait"), 0);
    }

    #[test]
    fn a_failing_console_wakes_the_waiter_and_reads_as_a_hang_up() {
        // A file is no console: it is always signalled, and reading console
        // input from it fails.
        let path =
            std::env::temp_dir().join(format!("climon2-not-a-console-{}", std::process::id()));
        let file = File::create(&path).expect("a file");
        let mut bridged = Bridged::new(file).expect("a bridge");
        let woken = waiting::wait(&mut [bridged.watch_input()], Duration::from_secs(10));
        assert_eq!(woken.expect("a wait"), 1);
        assert_eq!(bridged.read(&mut [0u8; 8]).expect("a read"), 0);
        drop(bridged);
        let _ = std::fs::remove_file(path);
    }
}
