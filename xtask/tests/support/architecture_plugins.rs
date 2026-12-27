//! FP-09: climon2's own transport plugins reach nothing of climon2 but the
//! public contract.
use super::*;

/// What climon2's own transport plugins share, and what each of their
/// packages' names begins with (ADR 0028; #2416).
pub const PLUGIN_BASE: &str = "climon2-plugin-base";
const PLUGIN_PREFIX: &str = "climon2-transport-";
/// The test tools written from the public contract, which depend on no
/// workspace package themselves: all a plugin's tests may use.
const PLUGIN_TEST_TOOLS: [&str; 2] = ["climon2-plugin-stand-in", "climon2-provider-stand-in"];

fn is_plugin(package: &Package) -> bool {
    package.name == PLUGIN_BASE || package.name.starts_with(PLUGIN_PREFIX)
}

/// FP-09: the packages of `workspace` that a first-party plugin's `package`
/// depends on, in any way, and a third party's plugin could not. A plugin
/// may use what the plugins share, and its tests the stand-ins.
fn plugin_violations(package: &Package, workspace: &BTreeSet<String>) -> Vec<String> {
    let allowed = |dependency: &Dependency| {
        let name = dependency.name.as_str();
        let tests = dependency.kind.as_deref() == Some("dev");
        (name == PLUGIN_BASE && package.name != PLUGIN_BASE)
            || (tests && PLUGIN_TEST_TOOLS.contains(&name))
    };
    let of_climon2 = |dependency: &&Dependency| {
        dependency.path.is_some() || workspace.contains(&dependency.name)
    };
    let dependencies = package.dependencies.iter().filter(of_climon2);
    dependencies
        .filter(|dependency| !allowed(dependency))
        .map(|dependency| format!("{} -> {}", package.name, dependency.name))
        .collect()
}

/// FP-09: every first-party plugin, and what they share, reaches nothing of
/// climon2 but the public contract, and neither do the tools of its tests.
#[test]
fn fp_09_first_party_plugins_use_only_the_public_contract() {
    let packages = metadata().packages;
    let workspace: BTreeSet<_> = packages.iter().map(|p| p.name.clone()).collect();
    let plugins: Vec<_> = packages.iter().filter(|p| is_plugin(p)).collect();
    let names: Vec<_> = plugins
        .iter()
        .map(|package| package.name.as_str())
        .collect();
    let expected = [
        PLUGIN_BASE,
        "climon2-transport-devtunnel",
        "climon2-transport-ngrok",
        "climon2-transport-tailscale",
    ];
    assert_eq!(names, expected);
    for package in plugins {
        assert_eq!(plugin_violations(package, &workspace), [""; 0]);
    }
    let tools = packages
        .iter()
        .filter(|package| PLUGIN_TEST_TOOLS.contains(&package.name.as_str()));
    for tool in tools {
        let mut paths = tool
            .dependencies
            .iter()
            .filter(|dependency| dependency.path.is_some());
        assert!(paths.next().is_none(), "{} depends on climon2", tool.name);
    }
}

/// FP-09: a sample crate that depends on a host crate is rejected, however
/// it does so.
#[test]
fn fp_09_a_plugin_that_depends_on_a_host_crate_is_rejected() {
    let workspace = BTreeSet::from(["climon2-platform".to_owned()]);
    let platform = "climon2-platform = { path = \"platform\" }\n";
    for table in [
        "[dependencies]\n",
        "[dev-dependencies]\n",
        "[build-dependencies]\n",
        "[target.'cfg(windows)'.dependencies]\n",
    ] {
        let manifest = format!("{table}{platform}");
        let (_directory, package) = sample_crate(&manifest, &[CLEAN, PLATFORM].concat());
        let violations = plugin_violations(&package, &workspace);
        assert_eq!(violations, ["sample -> climon2-platform"], "{table}");
    }
    // One of climon2's crates by its name alone, and a third party's.
    let manifest = "[dependencies]\nclimon2-platform = \"1\"\nserde_json = \"1\"\n";
    let (_directory, mut package) = sample_crate(manifest, CLEAN);
    let expected = ["sample -> climon2-platform"];
    assert_eq!(plugin_violations(&package, &workspace), expected);

    // What the plugins share is theirs to use, and not to use itself; a
    // stand-in is for tests alone.
    let mut one = package.dependencies.remove(0);
    one.path = Some(PathBuf::from("."));
    for (name, dependency, kind, violations) in [
        ("sample", PLUGIN_BASE, None, 0),
        (PLUGIN_BASE, PLUGIN_BASE, None, 1),
        ("sample", "climon2-provider-stand-in", Some("dev"), 0),
        ("sample", "climon2-provider-stand-in", None, 1),
        ("sample", "climon2-test-term", Some("dev"), 1),
    ] {
        package.name = name.to_owned();
        one.name = dependency.to_owned();
        one.kind = kind.map(str::to_owned);
        package.dependencies = vec![one.clone()];
        let found = plugin_violations(&package, &workspace).len();
        assert_eq!(found, violations, "{name} -> {dependency}");
    }
}
