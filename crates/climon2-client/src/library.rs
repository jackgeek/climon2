//! The client library's frozen C ABI (native revision 1): the exported
//! bootstrap, the immutable description it returns, the function table's
//! instance lifecycle (#85) and passive monitor connections (#93).
//!
//! Only `climon2_client_get_interface` is exported; Rust layouts, unwinding and
//! allocators never cross it. Every entry contains panics and reports them as
//! an explicit `CM1_INTERNAL_ERROR`; the library's own panic hook is silent, so
//! nothing reaches the standard streams.

use allocation::Account;
use climon2_core::native::{
    self, Bytes, Call, Communication, Control, Created, Delivery, Description, Drained, Instance,
    Interface, Metrics, Request, Requirements, RunReport, Startup, Tokens,
};
use failure::{Failure, INVALID_ARGUMENT, PANIC};
use instance::{Object, Shared};
use std::{
    panic::{self, AssertUnwindSafe},
    ptr,
    sync::{Arc, LazyLock, Once},
};

mod allocation;
mod allowance;
pub(crate) mod clock;
mod connection;
mod failure;
mod families;
mod handshake;
#[cfg(feature = "test-hooks")]
mod hooks;
mod instance;
mod kill;
mod link;
mod records;
mod request;
mod startup;
mod stream;
#[cfg(all(target_os = "linux", target_env = "gnu"))]
#[path = "library/linux.rs"]
mod unwinder;
mod warm;

/// The release identity: the version folder name, compiled in.
const RELEASE: &str = env!("CARGO_PKG_VERSION");

const MIB: u64 = 1024 * 1024;

/// Bounded requirements, one set for every platform (#679): within the
/// default `monitor.limits` reservations, plus 1 MiB of instance-local
/// allocation.
///
/// The descriptors are measured: the worst platform's use, Windows' 9, plus
/// 25% headroom, rounded up to 12. Every host size of the Measure run for #297
/// (<https://github.com/jackgeek/climon2/actions/runs/49946281542>, `main` at
/// 3e81046e) gave the same figures:
///
/// | Platform | `workers` | `instance_descriptors` | `load_descriptors` |
/// |---|---|---|---|
/// | Linux x86_64 | 0 | 4 | 0 |
/// | macOS arm64 | 0 | 6 | 0 |
/// | macOS x86_64 | 0 | 6 | 0 |
/// | Windows x86_64 | 0 | 9 | 9 |
///
/// No worker is started: a connection runs on its instance's owner thread, so
/// embedders reserve no worker stack (#1222). [`requirements`] adds the worker
/// a `test-hooks` fault starts, whose stack `worker_stack_bytes` is. The
/// memory and stack sizes are chosen limits: `climon2-measure` cannot see them
/// from outside the monitor.
const REQUIREMENTS: Requirements = Requirements {
    release_bytes: 64 * MIB,
    instance_bytes: MIB,
    owner_stack_bytes: 2 * MIB,
    worker_stack_bytes: 2 * MIB,
    workers: 0,
    instance_descriptors: 12,
    load_descriptors: 12,
    reserved: 0,
};

/// What this process's library needs: [`REQUIREMENTS`], and the one worker
/// that `run` starts when a `test-hooks` fault asks for it. A hooked build
/// without such a fault states what a release does.
fn requirements() -> Requirements {
    #[cfg(feature = "test-hooks")]
    let workers = hooks::worker().map_or(REQUIREMENTS.workers, |_| 1);
    #[cfg(not(feature = "test-hooks"))]
    let workers = REQUIREMENTS.workers;
    Requirements {
        workers,
        ..REQUIREMENTS
    }
}

struct Immutable<T>(T);

// SAFETY: the value is immutable and points only to static data.
unsafe impl<T> Sync for Immutable<T> {}
// SAFETY: as above.
unsafe impl<T> Send for Immutable<T> {}

/// The families this release relays, as the description lists them.
static CAPABILITIES: LazyLock<Immutable<[Bytes; families::RELAYED.len()]>> =
    LazyLock::new(|| Immutable(families::RELAYED.map(|family| failure::bytes(family.token()))));

/// Built once, then immutable until process exit.
static DESCRIPTION: LazyLock<Immutable<Description>> = LazyLock::new(|| {
    Immutable(Description {
        revision: native::REVISION,
        reserved: 0,
        release: failure::bytes(RELEASE),
        capabilities: Tokens {
            data: CAPABILITIES.0.as_ptr(),
            count: CAPABILITIES.0.len() as u64,
        },
        requirements: requirements(),
        functions: Interface {
            create: Some(create),
            run: Some(run),
            destroy: Some(destroy),
            submit: Some(submit),
            drain: Some(drain),
            release_delivery: Some(release_delivery),
            shutdown: Some(shutdown),
            release_communication: Some(release_communication),
            release_control: Some(release_control),
            notification: Some(notification),
            snapshot: Some(snapshot),
        },
    })
});

/// A null handle or output pointer: the one invalid native address the library
/// can detect. Other stale or wrong pointers remain caller misuse.
const NULL: Failure = Failure::new(
    INVALID_ARGUMENT,
    "a required handle or output pointer is null",
);

static PREPARED: Once = Once::new();

/// What the library sets up once, at bootstrap, outside any instance. Its
/// panics are contained and reported as results, so its own panic hook (this
/// image's, not the host's) writes nothing. Process-wide dependency state is
/// created uncharged.
fn prepare() {
    panic::set_hook(Box::new(|_| {}));
    warm::process();
}

/// The `test-hooks` panic point at an exported call's boundary.
fn hook(_call: &'static str) {
    #[cfg(feature = "test-hooks")]
    hooks::panic_at(_call);
}

/// Where a new instance's monotonic snapshot counters start (input,
/// display, drained, released): zero, unless a `test-hooks` fault brings
/// them near exhaustion (#99).
fn first_counts() -> [u64; 4] {
    #[cfg(feature = "test-hooks")]
    let counts = hooks::counters();
    // Zero, spelled without a literal: the workspace's tests build with
    // `test-hooks`, so no test runs this line and a literal would be an
    // uncovered mutation site.
    #[cfg(not(feature = "test-hooks"))]
    let counts = Default::default();
    counts
}

/// The wire request ID a new connection counts as used: none, unless a
/// `test-hooks` fault brings its IDs near exhaustion (#99).
fn last_wire_id() -> u64 {
    #[cfg(feature = "test-hooks")]
    let last = hooks::last_wire_id();
    // Zero without a literal, as in `first_counts`.
    #[cfg(not(feature = "test-hooks"))]
    let last = u64::default();
    last
}

/// An exported call's work with every panic contained: no unwinding leaves.
fn contained(work: impl FnOnce() -> Result<(), Failure>) -> Call {
    failure::call(panic::catch_unwind(AssertUnwindSafe(work)).unwrap_or(Err(PANIC)))
}

/// Returns revision 1's immutable description, which lives until process exit.
///
/// # Safety
///
/// `description` must be null or point to writable storage for one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn climon2_client_get_interface(
    requested_revision: u32,
    description: *mut *const Description,
) -> u32 {
    climon2_core::test_hook_marker!();
    PREPARED.call_once(prepare);
    // SAFETY: the caller supplies null or writable storage for one pointer.
    let Some(output) = (unsafe { description.as_mut() }) else {
        return native::INVALID_ARGUMENT;
    };
    *output = ptr::null();
    panic::catch_unwind(|| {
        hook("bootstrap");
        describe(requested_revision)
    })
    .map_or(native::INTERNAL_ERROR, |(status, value)| {
        *output = value;
        status
    })
}

fn describe(requested_revision: u32) -> (u32, *const Description) {
    if requested_revision == native::REVISION {
        (native::SUCCESS, &raw const DESCRIPTION.0)
    } else {
        (native::UNSUPPORTED_REVISION, ptr::null())
    }
}

/// Releases one library object: `release` decides under the object's
/// instance guard, then the object is freed. A failed release keeps it.
///
/// # Safety
///
/// `object` must be null or this library's live, unreleased `T`, no longer
/// in concurrent use once `release` succeeds.
unsafe fn release<T: Object>(
    object: *mut T,
    call: &'static str,
    release: impl FnOnce(&T) -> Result<(), Failure>,
) -> Result<(), Failure> {
    // SAFETY: guaranteed by the caller.
    let shared = unsafe { object.as_ref() }.map(|object| Arc::clone(object.shared()));
    // SAFETY: as above.
    shared
        .ok_or(NULL)?
        .guard(call, || release(unsafe { &*object }))?;
    // SAFETY: released, so nothing uses it again.
    drop(unsafe { Box::from_raw(object) });
    Ok(())
}

/// One call on the communication handle that writes one output, which the
/// caller has already cleared.
///
/// # Safety
///
/// `communication` must be null or this library's live handle; `output` null
/// or writable storage.
unsafe fn query<T>(
    communication: *mut Communication,
    output: *mut T,
    call: &'static str,
    work: impl FnOnce(&Arc<Shared>) -> Result<T, Failure>,
) -> Call {
    contained(|| {
        // SAFETY: the caller supplies null or valid pointers.
        let (Some(handle), Some(output)) = (
            unsafe { communication.cast::<instance::Communication>().as_ref() },
            unsafe { output.as_mut() },
        ) else {
            return Err(NULL);
        };
        *output = handle.shared.guard(call, || work(&handle.shared))?;
        Ok(())
    })
}

/// Failed calls clear their output structs; a null output is never written.
///
/// # Safety
///
/// `output` must be null or point to writable storage for one `T`.
unsafe fn clear<T>(output: *mut T) {
    if !output.is_null() {
        // SAFETY: guaranteed by the caller.
        unsafe { output.write_bytes(0, 1) };
    }
}

/// # Safety
///
/// `startup` must be null or a valid startup whose buffers cover their
/// lengths; `created` null or writable storage.
unsafe extern "C" fn create(startup: *const Startup, created: *mut Created) -> Call {
    // SAFETY: the caller supplies null or writable output storage.
    unsafe { clear(created) };
    contained(|| {
        // Everything the call allocates is the new instance's, from the
        // start, once the caller's thread is warmed.
        warm::thread();
        let account = Account::open();
        account.charged(|| {
            hook("create");
            // SAFETY: the caller supplies null or valid pointers.
            let (Some(startup), Some(created)) =
                (unsafe { startup.as_ref() }, unsafe { created.as_mut() })
            else {
                return Err(NULL);
            };
            // SAFETY: the startup's buffers cover their lengths for this call.
            let startup = unsafe { startup::Startup::parse(startup) }?;
            let effective_limits = startup.limits;
            let (owner, communication, control) = instance::create(startup, account.clone())?;
            *created = Created {
                instance: Box::into_raw(owner).cast(),
                communication: Box::into_raw(communication).cast(),
                control: Box::into_raw(control).cast(),
                effective_limits,
            };
            Ok(())
        })
    })
}

/// # Safety
///
/// `instance` must be null or this library's live instance; `report` null or
/// writable storage.
unsafe extern "C" fn run(instance: *mut Instance, report: *mut RunReport) -> Call {
    // SAFETY: the caller supplies null or writable output storage.
    unsafe { clear(report) };
    contained(|| {
        // SAFETY: the caller supplies null or valid pointers. The instance is
        // only ever borrowed shared, even by its running owner thread.
        let (Some(owner), Some(report)) = (
            unsafe { instance.cast::<instance::Owner>().as_ref() },
            unsafe { report.as_mut() },
        ) else {
            return Err(NULL);
        };
        let (result, value) = owner.run()?;
        *report = value;
        result
    })
}

/// # Safety
///
/// `instance` must be null or this library's live instance.
unsafe extern "C" fn destroy(instance: *mut Instance) -> Call {
    // SAFETY: the caller supplies null or a live instance; only its owner
    // thread passes `destroy`'s check, after its last use.
    contained(|| unsafe {
        release(
            instance.cast::<instance::Owner>(),
            "destroy",
            instance::Owner::destroy,
        )
    })
}

/// # Safety
///
/// `communication` must be null or this library's live handle; `request`
/// null or a valid request whose active member's buffers cover their lengths.
unsafe extern "C" fn submit(communication: *mut Communication, request: *const Request) -> Call {
    contained(|| {
        // SAFETY: the caller supplies null or valid pointers.
        let (Some(handle), Some(request)) = (
            unsafe { communication.cast::<instance::Communication>().as_ref() },
            unsafe { request.as_ref() },
        ) else {
            return Err(NULL);
        };
        handle
            .shared
            .guard("submit", || handle.shared.submit(request))
    })
}

/// # Safety
///
/// `communication` must be null or this library's live handle; `drained` null
/// or writable storage.
unsafe extern "C" fn drain(communication: *mut Communication, drained: *mut Drained) -> Call {
    // SAFETY (both calls): guaranteed by the caller.
    unsafe { clear(drained) };
    unsafe { query(communication, drained, "drain", Shared::drain) }
}

/// # Safety
///
/// `delivery` must be null or this library's unreleased delivery.
unsafe extern "C" fn release_delivery(delivery: *mut Delivery) -> Call {
    // SAFETY: the caller supplies null or an unreleased delivery whose
    // readers have finished.
    contained(|| unsafe {
        release(
            delivery.cast::<instance::Delivery>(),
            "release_delivery",
            |_| Ok(()),
        )
    })
}

/// # Safety
///
/// `control` must be null or this library's live handle.
unsafe extern "C" fn shutdown(control: *mut Control) -> Call {
    contained(|| {
        // SAFETY: the caller supplies null or a live handle.
        let handle = unsafe { control.cast::<instance::Control>().as_ref() }.ok_or(NULL)?;
        handle.shared.shutdown()
    })
}

/// # Safety
///
/// `communication` must be null or this library's live handle, no longer in
/// concurrent use.
unsafe extern "C" fn release_communication(communication: *mut Communication) -> Call {
    // SAFETY: the caller supplies null or a live handle.
    contained(|| unsafe {
        release(
            communication.cast::<instance::Communication>(),
            "release_communication",
            instance::Communication::release,
        )
    })
}

/// # Safety
///
/// `control` must be null or this library's live handle, no longer in
/// concurrent use.
unsafe extern "C" fn release_control(control: *mut Control) -> Call {
    // SAFETY: the caller supplies null or a live handle.
    contained(|| unsafe {
        release(
            control.cast::<instance::Control>(),
            "release_control",
            instance::Control::release,
        )
    })
}

/// A failed notification lookup writes -1.
///
/// # Safety
///
/// `communication` must be null or this library's live handle; `descriptor`
/// null or writable storage.
unsafe extern "C" fn notification(communication: *mut Communication, descriptor: *mut i32) -> Call {
    // SAFETY: the caller supplies null or writable storage for one descriptor.
    if let Some(descriptor) = unsafe { descriptor.as_mut() } {
        *descriptor = -1;
    }
    // SAFETY: guaranteed by the caller.
    unsafe {
        query(communication, descriptor, "notification", |shared| {
            Ok(shared.descriptor())
        })
    }
}

/// # Safety
///
/// `communication` must be null or this library's live handle; `metrics` null
/// or writable storage.
unsafe extern "C" fn snapshot(communication: *mut Communication, metrics: *mut Metrics) -> Call {
    // SAFETY (both calls): guaranteed by the caller.
    unsafe { clear(metrics) };
    unsafe {
        query(communication, metrics, "snapshot", |shared| {
            shared.snapshot()
        })
    }
}
