//! Builds the client library stand-in, `stand-in/client-library.c`: a clearly
//! labelled, test-only client library that is never shipped. Tests compile it
//! exact or with one defect; with a defect it is the faulty library.
use crate::run;
#[cfg(unix)]
use std::process::Command;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// The library the dependent stand-in needs, which nothing installs.
pub const DEPENDENCY: &str = "climon2_stand_in_dependency";

fn stand_in() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("stand-in")
}

/// The published header the stand-in implements.
fn header() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/for-humans/protocol/monitor-client")
}

/// Compiles the stand-in describing `release` to `output`, with `options`:
/// its defect macros, architectures or link options. Like rustc's cdylib, the
/// library exports only `climon2_client_*` symbols; on macOS it is ad-hoc
/// signed. Compiler diagnostics go to `<output>.log`.
///
/// On Windows MSVC's cl builds it, found as the `cc` crate finds it, with the
/// C runtime linked statically as the shipped library has it. Each `-D`
/// option there is written into a small source, `<output>.c`, that includes
/// the stand-in, so no macro value depends on how cl's command line is
/// quoted; any other option is passed to cl unchanged. Its object, import
/// library and export file land beside the output.
#[cfg(unix)]
pub fn compile(output: &Path, release: &str, options: &[&str]) -> io::Result<()> {
    let mut command = Command::new("cc");
    #[cfg(target_os = "linux")]
    command.args(["-shared", "-fPIC"]).arg(format!(
        "-Wl,--version-script={}",
        stand_in().join("client-library.map").display()
    ));
    #[cfg(target_os = "macos")]
    command.arg("-dynamiclib");
    command
        .args(["-std=c11", "-Wall", "-Wextra", "-Werror", "-I"])
        .arg(header())
        .arg(format!("-DRELEASE=\"{release}\""))
        .args(options)
        .arg("-o")
        .arg(output)
        .arg(stand_in().join("client-library.c"));
    run(&mut command, &output.with_extension("log"))?;
    #[cfg(target_os = "macos")]
    run(
        Command::new("codesign")
            .args(["--force", "-s", "-"])
            .arg(output),
        &output.with_extension("log"),
    )?;
    Ok(())
}

/// See the Unix [`compile`]: MSVC builds the stand-in here.
#[cfg(windows)]
pub fn compile(output: &Path, release: &str, options: &[&str]) -> io::Result<()> {
    let mut command = find_msvc_tools::find("x86_64-pc-windows-msvc", "cl.exe")
        .ok_or_else(|| io::Error::other("MSVC's cl.exe is not installed"))?;
    let (text, passed) = msvc_source(release, options);
    let source = output.with_extension("c");
    fs::write(&source, text)?;
    run(
        command.args(msvc_arguments(output, &passed, &source)),
        &output.with_extension("log"),
    )
}

/// What MSVC compiles for the stand-in describing `release` with `options`:
/// a source defining each `-D` option as `cc` would (a bare name is 1) and
/// then the release, which includes the stand-in; and the options it passes
/// cl unchanged.
#[cfg(any(windows, test))]
fn msvc_source<'a>(release: &str, options: &[&'a str]) -> (String, Vec<&'a str>) {
    let mut source = String::new();
    let mut passed = Vec::new();
    for option in options {
        match option.strip_prefix("-D") {
            Some(definition) => {
                let (name, value) = definition.split_once('=').unwrap_or((definition, "1"));
                source.push_str(&format!("#define {name} {value}\n"));
            }
            None => passed.push(*option),
        }
    }
    let release = release.replace('\\', "\\\\").replace('"', "\\\"");
    source.push_str(&format!(
        "#define RELEASE \"{release}\"\n#include \"client-library.c\"\n"
    ));
    (source, passed)
}

/// cl's arguments to build `source` into the one DLL `output`: C11, every
/// warning an error, the C runtime linked statically, the published header
/// and the stand-in on the include path, `passed` options, and the object
/// beside the output.
#[cfg(any(windows, test))]
fn msvc_arguments(output: &Path, passed: &[&str], source: &Path) -> Vec<std::ffi::OsString> {
    let mut arguments: Vec<std::ffi::OsString> = [
        "/nologo",
        "/LD",
        "/MT",
        "/std:c11",
        "/W4",
        "/WX",
        "/D_CRT_SECURE_NO_WARNINGS",
    ]
    .map(Into::into)
    .into();
    for directory in [header(), stand_in()] {
        let mut include = std::ffi::OsString::from("/I");
        include.push(directory);
        arguments.push(include);
    }
    arguments.extend(passed.iter().map(Into::into));
    for (flag, path) in [
        ("/Fe", output.to_owned()),
        ("/Fo", output.with_extension("obj")),
    ] {
        let mut argument = std::ffi::OsString::from(flag);
        argument.push(plain(&path));
        arguments.push(argument);
    }
    arguments.push(plain(source).into());
    arguments
}

/// `path` without the verbatim prefix `\\?\` that a canonical Windows path
/// has: cl cannot open such a path (C1083). `\\?\UNC\server\share` becomes
/// `\\server\share`.
#[cfg(any(windows, test))]
fn plain(path: &Path) -> String {
    let path = path.to_string_lossy();
    if let Some(share) = path.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{share}");
    }
    path.strip_prefix(r"\\?\").unwrap_or(&path).to_owned()
}

/// Compiles the exact stand-in describing `release` to `output`, needing a
/// library that is found nowhere: it links one built in `scratch`, which it
/// then deletes. On macOS that library would sit beside the stand-in.
#[cfg(unix)]
pub fn compile_needing_a_missing_library(
    output: &Path,
    release: &str,
    scratch: &Path,
) -> io::Result<()> {
    let name = format!(
        "{}{DEPENDENCY}{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    );
    let dependency = scratch.join(&name);
    let mut command = Command::new("cc");
    #[cfg(target_os = "linux")]
    command.args(["-shared", "-fPIC"]);
    #[cfg(target_os = "macos")]
    command
        .arg("-dynamiclib")
        .arg(format!("-Wl,-install_name,@loader_path/{name}"));
    run(
        command
            .args(["-x", "c", "/dev/null", "-o"])
            .arg(&dependency),
        &dependency.with_extension("log"),
    )?;
    let search = format!("-L{}", scratch.display());
    let link = format!("-l{DEPENDENCY}");
    // Ubuntu's toolchain drops an unused needed library unless told not to.
    let keep: &[&str] = if cfg!(target_os = "linux") {
        &["-Wl,--no-as-needed"]
    } else {
        &[]
    };
    compile(output, release, &[keep, &[search.as_str(), &link]].concat())?;
    fs::remove_file(dependency)
}

/// Compiles the exact stand-in describing `release` to `output` for another
/// architecture than this process's: on Linux an x86-64 one whose ELF
/// header then names AArch64, on macOS a thin library of the other Mac
/// architecture.
#[cfg(unix)]
pub fn compile_for_another_architecture(output: &Path, release: &str) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        compile(output, release, &[])?;
        name_aarch64(output)
    }
    #[cfg(target_os = "macos")]
    {
        let other = if cfg!(target_arch = "aarch64") {
            "x86_64"
        } else {
            "arm64"
        };
        compile(output, release, &["-arch", other])
    }
}

/// The one function of the library a dependent Windows stand-in needs.
#[cfg(any(windows, test))]
const NEEDED: &str = "climon2_stand_in_needed";

/// The source of the library a dependent Windows stand-in needs: it exports
/// [`NEEDED`] and nothing else.
#[cfg(any(windows, test))]
fn needed_source() -> String {
    format!("__declspec(dllexport) int {NEEDED}(void)\n{{\n    return 0;\n}}\n")
}

/// What MSVC compiles for the stand-in describing `release` that needs the
/// library exporting [`NEEDED`]: the exact stand-in, then a pointer to that
/// function, which the linker can resolve only by importing it. The pointer
/// is not exported.
#[cfg(any(windows, test))]
fn needing_source(release: &str) -> String {
    let (mut source, _) = msvc_source(release, &[]);
    source.push_str(&format!(
        "int {NEEDED}(void);\nint (*const climon2_stand_in_needs)(void) = {NEEDED};\n"
    ));
    source
}

/// Compiles the exact stand-in describing `release` to `output`, needing the
/// library `<DEPENDENCY>.dll`, which it builds in `scratch` and returns.
/// Windows loads this stand-in only where it finds that library, so a test
/// puts the library where a load must, or must not, look for it.
#[cfg(windows)]
pub fn compile_needing_a_library(
    output: &Path,
    release: &str,
    scratch: &Path,
) -> io::Result<PathBuf> {
    let cl = || {
        find_msvc_tools::find("x86_64-pc-windows-msvc", "cl.exe")
            .ok_or_else(|| io::Error::other("MSVC's cl.exe is not installed"))
    };
    let dependency = scratch.join(format!("{DEPENDENCY}.dll"));
    let source = dependency.with_extension("c");
    fs::write(&source, needed_source())?;
    run(
        cl()?.args(msvc_arguments(&dependency, &[], &source)),
        &dependency.with_extension("log"),
    )?;
    let source = output.with_extension("c");
    fs::write(&source, needing_source(release))?;
    let import = plain(&dependency.with_extension("lib"));
    run(
        cl()?.args(msvc_arguments(output, &[&import], &source)),
        &output.with_extension("log"),
    )?;
    Ok(dependency)
}

/// Rewrites the ELF header of the library at `path` to name AArch64, so that
/// it is not a library for an x86-64 process.
pub fn name_aarch64(path: &Path) -> io::Result<()> {
    const AARCH64: u16 = 183;
    let mut bytes = fs::read(path)?;
    bytes[18..20].copy_from_slice(&AARCH64.to_le_bytes());
    fs::write(path, bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every `-D` option becomes a definition in the source MSVC compiles,
    /// one as `cc` reads it (a bare name is 1), then the release as a C
    /// string; other options pass to cl unchanged.
    #[test]
    fn msvc_defines_each_macro_option_and_the_release_in_its_source() {
        let (source, passed) = msvc_source(
            "0.1.0",
            &["-DNO_BOOTSTRAP", "-DWORKERS=2", "/Zi", "-DSAID=\"a b\""],
        );
        assert_eq!(
            source,
            "#define NO_BOOTSTRAP 1\n\
             #define WORKERS 2\n\
             #define SAID \"a b\"\n\
             #define RELEASE \"0.1.0\"\n\
             #include \"client-library.c\"\n"
        );
        assert_eq!(passed, ["/Zi"]);
    }

    /// The library a dependent stand-in needs exports one function, and the
    /// dependent stand-in is the exact one followed by a pointer to that
    /// function, which only an import of it resolves.
    #[test]
    fn msvc_builds_a_dependent_stand_in_from_a_pointer_to_its_dependencys_export() {
        assert_eq!(
            needed_source(),
            "__declspec(dllexport) int climon2_stand_in_needed(void)\n{\n    return 0;\n}\n"
        );
        assert_eq!(
            needing_source("0.1.0"),
            "#define RELEASE \"0.1.0\"\n\
             #include \"client-library.c\"\n\
             int climon2_stand_in_needed(void);\n\
             int (*const climon2_stand_in_needs)(void) = climon2_stand_in_needed;\n"
        );
    }

    /// A release text is escaped as a C string literal.
    #[test]
    fn msvc_escapes_the_release_text() {
        let (source, _) = msvc_source(r#"a"b\c"#, &[]);
        assert!(source.contains(r#"#define RELEASE "a\"b\\c""#), "{source}");
    }

    /// cl cannot open a verbatim path, which a canonical Windows path is: the
    /// output, object and source go to it plain (C1083 on windows-2025).
    #[test]
    fn msvc_gets_verbatim_paths_plain() {
        let arguments = msvc_arguments(
            Path::new(r"\\?\D:\home\0.1.0\climon2_client.dll"),
            &[],
            Path::new(r"\\?\UNC\server\share\climon2_client.c"),
        );
        assert_eq!(
            arguments[arguments.len() - 3..],
            [
                r"/FeD:\home\0.1.0\climon2_client.dll",
                r"/FoD:\home\0.1.0\climon2_client.obj",
                r"\\server\share\climon2_client.c",
            ]
        );
    }

    /// cl builds one DLL at `output` with the C runtime linked statically,
    /// C11 and every warning an error, finding the published header and the
    /// stand-in, its object beside the output.
    #[test]
    fn msvc_builds_one_static_runtime_dll_at_the_output() {
        let output = Path::new("home/0.1.0/climon2_client.dll");
        let arguments = msvc_arguments(output, &["/Zi"], Path::new("home/0.1.0/climon2_client.c"));
        let header = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/for-humans/protocol/monitor-client");
        let expected: Vec<std::ffi::OsString> = [
            "/nologo".into(),
            "/LD".into(),
            "/MT".into(),
            "/std:c11".into(),
            "/W4".into(),
            "/WX".into(),
            "/D_CRT_SECURE_NO_WARNINGS".into(),
            format!("/I{}", header.display()),
            format!("/I{}", stand_in().display()),
            "/Zi".into(),
            "/Fehome/0.1.0/climon2_client.dll".into(),
            "/Fohome/0.1.0/climon2_client.obj".into(),
            "home/0.1.0/climon2_client.c".into(),
        ]
        .map(Into::into)
        .into();
        assert_eq!(arguments, expected);
    }
}
