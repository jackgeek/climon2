//! The hand-over value's shape, the same on every platform: the numbers of
//! the listeners and then the lock, a comma between each two.
use std::ffi::OsStr;

/// The listeners' numbers and the lock's in `value`: at least two numbers
/// `accepted` takes, none twice, a comma between each two, the lock's last.
pub(crate) fn listeners_and_lock<T: Ord + Copy>(
    value: &OsStr,
    accepted: impl Fn(&str) -> Option<T>,
) -> Option<(Vec<T>, T)> {
    let numbers = numbers_in(value, accepted)?;
    let (lock, listeners) = numbers.split_last()?;
    (!listeners.is_empty() && distinct(&numbers)).then(|| (listeners.to_vec(), *lock))
}

/// Every comma-separated number in `value`, if `accepted` takes each.
fn numbers_in<T>(value: &OsStr, accepted: impl Fn(&str) -> Option<T>) -> Option<Vec<T>> {
    value.to_str()?.split(',').map(accepted).collect()
}

/// Whether no number in `numbers` appears twice.
fn distinct<T: Ord + Copy>(numbers: &[T]) -> bool {
    let mut sorted = numbers.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    sorted.len() == numbers.len()
}
