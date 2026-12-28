//! Immutable source preparation for the browser demo (#2524, #2532).
//! Preparing source is not building or qualifying a demo.

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

pub fn inspect(repository: &Path, reference: &OsStr) -> io::Result<()> {
    let reference = reference
        .to_str()
        .ok_or_else(|| io::Error::other("non-UTF-8 product reference"))?;
    let selected = SelectedSource::resolve(repository, reference)?;
    selected.prepare()?.close()?;
    println!("{}", selected.report());
    Ok(())
}

const INPUTS: &[&str] = &[
    "crates/climon2-web/page/build.ts",
    "crates/climon2-web/page/package.json",
    "crates/climon2-web/page/bun.lock",
    "crates/climon2-web/page/src/index.html",
    "crates/climon2-web/page/src/main.ts",
    "crates/climon2-web/page/src/web-view.ts",
    "crates/climon2-web/page/src/requests.ts",
    "crates/climon2-web/page/src/connection.ts",
    "pins/bun.txt",
    "pins/xterm.txt",
    "pins/jetbrains-mono.txt",
    "pins/page-tests.txt",
];

fn git(root: &Path, args: &[&str]) -> io::Result<Vec<u8>> {
    let output = Command::new("git")
        .current_dir(root)
        .arg("--no-replace-objects")
        .args(args)
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "git {}: {}",
            args[0],
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(output.stdout)
}

fn text(root: &Path, args: &[&str]) -> io::Result<String> {
    let bytes = git(root, args)?;
    Ok(String::from_utf8(bytes)
        .map_err(io::Error::other)?
        .trim_end()
        .to_owned())
}

fn commit(root: &Path, reference: &str) -> io::Result<String> {
    if reference.is_empty() || reference.starts_with('-') {
        return Err(io::Error::other("expected a product branch, tag or commit"));
    }
    text(
        root,
        &[
            "rev-parse",
            "--verify",
            "--end-of-options",
            &format!("{reference}^{{commit}}"),
        ],
    )
}

pub struct SelectedSource {
    repository: PathBuf,
    product: String,
    tooling: String,
    inputs: BTreeMap<&'static str, String>,
}

impl SelectedSource {
    pub fn resolve(repository: &Path, reference: &str) -> io::Result<Self> {
        let product = commit(repository, reference)?;
        let tooling = commit(repository, "HEAD")?;
        let mut inputs = BTreeMap::new();
        for &path in INPUTS {
            let entry = text(repository, &["ls-tree", &product, "--", path])?;
            if !matches!(entry.split_once(' '), Some(("100644" | "100755", _))) {
                return Err(io::Error::other(format!(
                    "{product}: expected regular file {path}"
                )));
            }
            let bytes = git(
                repository,
                &["cat-file", "blob", &format!("{product}:{path}")],
            )?;
            inputs.insert(path, format!("{:x}", Sha256::digest(bytes)));
        }
        Ok(Self {
            repository: repository.canonicalize()?,
            product,
            tooling,
            inputs,
        })
    }

    pub fn product_sha(&self) -> &str {
        &self.product
    }

    pub fn tooling_sha(&self) -> &str {
        &self.tooling
    }

    pub fn report(&self) -> Value {
        json!({
            "product_sha": self.product_sha(),
            "tooling_sha": self.tooling_sha(),
            "inputs": self.inputs,
            "qualification": "pending",
        })
    }

    pub fn prepare(&self) -> io::Result<PreparedSource> {
        let common = PathBuf::from(text(
            &self.repository,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )?);
        let main = common
            .parent()
            .ok_or_else(|| io::Error::other("missing main checkout"))?;
        let folder = main.with_file_name("climon2.worktrees");
        fs::create_dir_all(&folder)?;
        let directory = tempfile::Builder::new()
            .prefix("demo-source-")
            .tempdir_in(folder)?;
        let path = directory
            .path()
            .to_str()
            .ok_or_else(|| io::Error::other("non-UTF-8 worktree path"))?;
        let name = directory.path().file_name().unwrap().to_string_lossy();
        let branch = format!("demo/{}", name.trim_start_matches("demo-"));
        // Own the branch before checkout: even a failed post-checkout hook can
        // leave both the branch and the worktree registered.
        git(
            &self.repository,
            &["branch", "--no-track", &branch, &self.product],
        )?;
        let checkout = git(&self.repository, &["worktree", "add", path, &branch]);
        let prepared = PreparedSource {
            repository: self.repository.clone(),
            root: Some(directory),
            branch,
            product: self.product.clone(),
        };
        checkout?;
        if commit(prepared.root(), "HEAD")? != self.product {
            return Err(io::Error::other("checkout is not the selected product"));
        }
        for (path, expected) in &self.inputs {
            let bytes = fs::read(prepared.root().join(path))?;
            if format!("{:x}", Sha256::digest(bytes)) != *expected {
                return Err(io::Error::other(format!(
                    "checkout changed pinned input {path}"
                )));
            }
        }
        Ok(prepared)
    }
}

pub struct PreparedSource {
    repository: PathBuf,
    root: Option<tempfile::TempDir>,
    branch: String,
    product: String,
}

impl PreparedSource {
    pub fn root(&self) -> &Path {
        self.root.as_ref().unwrap().path()
    }

    fn cleanup(&mut self) -> io::Result<()> {
        if let Some(directory) = self.root.take() {
            if directory.path().join(".git").exists() {
                let path = directory.keep();
                git(
                    &self.repository,
                    &["worktree", "remove", "--force", path.to_str().unwrap()],
                )?;
            }
            git(
                &self.repository,
                &[
                    "update-ref",
                    "-d",
                    &format!("refs/heads/{}", self.branch),
                    &self.product,
                ],
            )?;
        }
        Ok(())
    }

    pub fn close(mut self) -> io::Result<()> {
        self.cleanup()
    }
}

impl Drop for PreparedSource {
    fn drop(&mut self) {
        if let Err(error) = self.cleanup() {
            eprintln!("could not clean up {}: {error}", self.branch);
        }
    }
}
