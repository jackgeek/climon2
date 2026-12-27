//! `cargo xtask page-build <dir> [--same-as <dir>]`: the web monitor's page
//! (ADR 0021), built by the code that `climon2-web`'s build script runs, on
//! whichever system this is. It leaves every file the web monitor would
//! serve, and its compressed copies, in the first folder.
//!
//! With `--same-as` it then fails unless the second folder holds the same
//! files, byte for byte, and names each that differs. The full Page tests
//! run on Linux alone, and the page a Windows web monitor serves is built on
//! Windows, so the checks build both and compare them (#1432).
use crate::{bun, page, page_tools::files};
use std::{
    collections::BTreeSet,
    env,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
};

const BUN_PIN: &str = include_str!("../../pins/bun.txt");

/// Builds the page of the workspace `root` as `args` say.
pub(crate) fn run(root: &Path, args: &[OsString]) -> io::Result<()> {
    let (to, same_as) = options(args)?;
    let to = root.join(to);
    clear(&to)?;
    let built = build(root)?;
    page::copy_all(&built.folder.join("site"), &to)?;
    eprintln!("Built the page {} in {}", built.build, to.display());
    same_as.map_or(Ok(()), |other| compare(&to, &root.join(other)))
}

/// The page of the workspace `root`, built with the pinned Bun.
fn build(root: &Path) -> io::Result<page::Built> {
    let work = root.join("target/page-build");
    let bun = bun::pinned(BUN_PIN, |name| env::var_os(name), &work.join("bun"))?;
    let sources = root.join("crates/climon2-web/page");
    let pins = root.join("pins/xterm.txt");
    page::build(&bun, &sources, &pins, &work.join("page"))
}

/// `<dir> [--same-as <dir>]`.
fn options(args: &[OsString]) -> io::Result<(&Path, Option<&Path>)> {
    match args {
        [to] => Ok((Path::new(to), None)),
        [to, flag, other] if flag == "--same-as" => Ok((Path::new(to), Some(Path::new(other)))),
        _ => Err(io::Error::other(
            "usage: page-build <dir> [--same-as <dir>]",
        )),
    }
}

/// Removes the page an earlier run left in `to`, or an empty folder there. A
/// folder that holds anything else is refused: a mistyped name must not cost
/// its files.
fn clear(to: &Path) -> io::Result<()> {
    // Only an empty folder can be removed so.
    if !to.exists() || fs::remove_dir(to).is_ok() {
        return Ok(());
    }
    if to.join("index.html").is_file() && to.join("assets").is_dir() {
        return fs::remove_dir_all(to);
    }
    Err(io::Error::other(format!(
        "{} is there and holds no page",
        to.display()
    )))
}

/// Fails unless the pages in the folders `one` and `other` are the same
/// files with the same bytes.
fn compare(one: &Path, other: &Path) -> io::Result<()> {
    let faults = faults(one, other)?;
    if faults.is_empty() {
        eprintln!("The page in {} is the same.", other.display());
        return Ok(());
    }
    Err(io::Error::other(format!(
        "the pages in {} and {} are not the same:\n{}",
        one.display(),
        other.display(),
        faults.join("\n")
    )))
}

/// Each way in which the page in `one` is not the page in `other`.
fn faults(one: &Path, other: &Path) -> io::Result<Vec<String>> {
    let held: BTreeSet<_> = files(one)?.into_iter().collect();
    let others: BTreeSet<_> = files(other)?.into_iter().collect();
    if held.is_empty() {
        return Ok(vec![format!("{} holds no page", one.display())]);
    }
    let mut faults = only(&held - &others, one);
    faults.extend(only(&others - &held, other));
    faults.extend(differing(&held & &others, one, other)?);
    Ok(faults)
}

/// Says of each of `files` that `one` and `other` hold different bytes, where they do.
fn differing(files: BTreeSet<PathBuf>, one: &Path, other: &Path) -> io::Result<Vec<String>> {
    let mut faults = Vec::new();
    for file in files {
        let fault = difference(&fs::read(one.join(&file))?, &fs::read(other.join(&file))?);
        faults.extend(fault.map(|fault| format!("{} differs: {fault}", file.display())));
    }
    Ok(faults)
}

/// Says of each of `files` that only `folder` has it.
fn only(files: BTreeSet<PathBuf>, folder: &Path) -> Vec<String> {
    let folder = folder.display();
    let said = |file: PathBuf| format!("{} is only in {folder}", file.display());
    files.into_iter().map(said).collect()
}

/// Where the bytes `one` and `other` of a file first differ, if they do.
fn difference(one: &[u8], other: &[u8]) -> Option<String> {
    if one == other {
        return None;
    }
    let same = one.iter().zip(other).take_while(|(a, b)| a == b).count();
    Some(format!(
        "{} and {} bytes, the first {same} the same",
        one.len(),
        other.len()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(words: &[&str]) -> Vec<OsString> {
        words.iter().map(OsString::from).collect()
    }

    #[test]
    fn the_folder_to_compare_with_may_be_left_out_and_nothing_else_may_be_said() {
        let (alone, compared) = (args(&["a"]), args(&["a", "--same-as", "b"]));
        assert_eq!(options(&alone).unwrap(), (Path::new("a"), None));
        let both = (Path::new("a"), Some(Path::new("b")));
        assert_eq!(options(&compared).unwrap(), both);
        for words in [
            &[][..],
            &["a", "--same-as"],
            &["a", "--like", "b"],
            &["a", "--same-as", "b", "c"],
        ] {
            let error = options(&args(words)).unwrap_err().to_string();
            assert_eq!(error, "usage: page-build <dir> [--same-as <dir>]");
        }
    }

    /// An empty folder has nothing to lose. A build cache that keeps
    /// `target` without the page in it leaves one behind.
    #[test]
    fn an_empty_folder_is_no_page_and_is_replaced() {
        let root = tempfile::tempdir().unwrap();
        let to = root.path().join("page");
        fs::create_dir(&to).unwrap();
        clear(&to).unwrap();
        assert!(!to.exists());
    }

    #[test]
    fn only_an_earlier_page_is_replaced() {
        let root = tempfile::tempdir().unwrap();
        let to = root.path().join("page");
        clear(&to).unwrap();
        fs::create_dir_all(to.join("src")).unwrap();
        fs::write(to.join("index.html"), "").unwrap();
        let error = clear(&to).unwrap_err().to_string();
        assert!(
            error.ends_with("page is there and holds no page"),
            "{error}"
        );
        fs::create_dir(to.join("assets")).unwrap();
        fs::remove_file(to.join("index.html")).unwrap();
        assert!(clear(&to).is_err());
        assert!(to.join("src").is_dir());
        fs::write(to.join("index.html"), "").unwrap();
        clear(&to).unwrap();
        assert!(!to.exists());
    }

    /// Two folders of `files`, each a path and its content.
    fn compared(one: &[(&str, &str)], other: &[(&str, &str)]) -> Result<(), String> {
        let root = tempfile::tempdir().unwrap();
        let folders = [("one", one), ("other", other)].map(|(name, files)| {
            let folder = root.path().join(name);
            fs::create_dir(&folder).unwrap();
            for (path, text) in files {
                fs::create_dir_all(folder.join(path).parent().unwrap()).unwrap();
                fs::write(folder.join(path), text).unwrap();
            }
            folder
        });
        let below = format!("{}/", root.path().display());
        compare(&folders[0], &folders[1]).map_err(|error| error.to_string().replace(&below, ""))
    }

    #[test]
    fn pages_with_the_same_files_and_bytes_are_the_same() {
        let page = [("index.html", "<p>"), ("assets/main.js", "1")];
        assert_eq!(compared(&page, &page), Ok(()));
    }

    /// Every file that differs is named, not only the first, and where it does.
    #[test]
    fn each_file_that_differs_or_is_missing_is_named() {
        let one = [
            ("a.js", "same"),
            ("b.js", "abc"),
            ("c/d.js", "x"),
            ("e", "12"),
        ];
        let other = [
            ("a.js", "same"),
            ("b.js", "abd"),
            ("c/f.js", "x"),
            ("e", "1"),
        ];
        assert_eq!(
            compared(&one, &other).unwrap_err(),
            "the pages in one and other are not the same:\n\
             c/d.js is only in one\n\
             c/f.js is only in other\n\
             b.js differs: 3 and 3 bytes, the first 2 the same\n\
             e differs: 2 and 1 bytes, the first 1 the same"
        );
    }

    /// Two empty folders prove nothing about a page.
    #[test]
    fn a_folder_without_a_page_is_no_match() {
        let error = compared(&[], &[]).unwrap_err();
        assert!(error.ends_with("one holds no page"), "{error}");
        let root = tempfile::tempdir().unwrap();
        assert!(compare(root.path(), &root.path().join("none")).is_err());
    }
}
