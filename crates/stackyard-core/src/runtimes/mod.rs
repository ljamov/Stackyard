//! Installs and removes runtime versions (PHP, Node.js, Python, Go, Java,
//! Bun, Deno and .NET).
//!
//! Each version lives in its own folder, `runtimes/<kind>/<version>/`, e.g.
//! `runtimes/php/8.4/`, so versions sit side by side and removing one is a
//! single folder delete. A receipt file in that folder records which exact
//! release is installed and where it came from.

mod go;
mod java;
mod more;
mod node;
mod php;
mod python;

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::catalog::{self, RuntimeKind};
use crate::download::Http;
use crate::settings::Settings;
use crate::{install, paths, Error, Result};

pub use crate::install::{Release, Step};
pub use crate::platform::{Arch, Os, Platform};

const NODE_DIST: &str = "https://nodejs.org/dist";
const PHP_WINDOWS: &str = "https://www.php.net/~windows/releases";
const PHP_MANIFEST: &str =
    "https://github.com/ljamov/Stackyard/releases/download/php-builds/manifest.json";
const PYTHON_LATEST: &str = "https://raw.githubusercontent.com/astral-sh/python-build-standalone/latest-release/latest-release.json";
const GO_DL: &str = "https://go.dev/dl";
const ADOPTIUM_API: &str = "https://api.adoptium.net/v3";
const DOTNET_META: &str = "https://builds.dotnet.microsoft.com/dotnet/release-metadata";

/// Where downloads come from. Each can be pointed at a mirror with an
/// environment variable, which also lets tests use a local server.
#[derive(Debug, Clone)]
pub struct Sources {
    pub node_dist: String,
    pub php_windows: String,
    pub php_manifest: String,
    pub python_latest: String,
    pub go_dl: String,
    pub adoptium_api: String,
    pub dotnet_meta: String,
}

impl Default for Sources {
    fn default() -> Self {
        let env =
            |name: &str, default: &str| std::env::var(name).unwrap_or_else(|_| default.into());
        Self {
            node_dist: env("STACKYARD_NODE_MIRROR", NODE_DIST),
            php_windows: env("STACKYARD_PHP_WINDOWS_MIRROR", PHP_WINDOWS),
            php_manifest: env("STACKYARD_PHP_MANIFEST", PHP_MANIFEST),
            python_latest: env("STACKYARD_PYTHON_MIRROR", PYTHON_LATEST),
            go_dl: env("STACKYARD_GO_MIRROR", GO_DL),
            adoptium_api: env("STACKYARD_JAVA_MIRROR", ADOPTIUM_API),
            dotnet_meta: env("STACKYARD_DOTNET_MIRROR", DOTNET_META),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Installed {
    pub kind: RuntimeKind,
    /// The catalog version, e.g. `8.4` or `22`.
    pub version: String,
    /// The exact release, e.g. `8.4.26` or `22.23.3`.
    pub release: String,
    pub path: PathBuf,
    pub binary: PathBuf,
}

pub struct RuntimeManager {
    root: PathBuf,
    downloads: PathBuf,
    http: Http,
    sources: Sources,
    platform: Platform,
}

impl RuntimeManager {
    /// The manager for Stackyard's data folder.
    pub fn open() -> Self {
        Self::new(&paths::home())
    }

    pub fn new(home: &Path) -> Self {
        Self {
            root: home.join("runtimes"),
            downloads: home.join("downloads"),
            http: Http::new(),
            sources: Sources::default(),
            platform: Platform::current(),
        }
    }

    pub fn with_sources(mut self, sources: Sources) -> Self {
        self.sources = sources;
        self
    }

    pub fn platform(&self) -> Platform {
        self.platform
    }

    pub fn dir(&self, kind: RuntimeKind, version: &str) -> PathBuf {
        self.root.join(kind.id()).join(version)
    }

    /// Every installed version, in catalog order.
    pub fn installed(&self) -> Vec<Installed> {
        catalog::RUNTIMES
            .iter()
            .flat_map(|family| {
                family
                    .versions
                    .iter()
                    .filter_map(|v| self.get(family.kind, v))
            })
            .collect()
    }

    pub fn get(&self, kind: RuntimeKind, version: &str) -> Option<Installed> {
        let path = self.dir(kind, version);
        let receipt = install::read_receipt(&path)?;
        Some(Installed {
            kind,
            version: version.to_string(),
            release: receipt.release,
            binary: path.join(binary_path(kind, self.platform.os)),
            path,
        })
    }

    /// Looks up the newest release of `version` for this computer.
    pub fn resolve(&self, kind: RuntimeKind, version: &str) -> Result<Release> {
        check_offered(kind, version)?;
        let family = catalog::runtime(kind);
        if !family.offers_on(version, self.platform.os) {
            return Err(Error::WindowsOnly {
                name: family.name.into(),
                version: version.into(),
            });
        }
        match kind {
            RuntimeKind::Node => node::resolve(
                &self.http,
                self.sources.node_dist.trim_end_matches('/'),
                version,
                self.platform,
            ),
            RuntimeKind::Php => php::resolve(&self.http, &self.sources, version, self.platform),
            RuntimeKind::Python => python::resolve(
                &self.http,
                &self.sources.python_latest,
                version,
                self.platform,
            ),
            RuntimeKind::Go => go::resolve(
                &self.http,
                self.sources.go_dl.trim_end_matches('/'),
                version,
                self.platform,
            ),
            RuntimeKind::Java => java::resolve(
                &self.http,
                self.sources.adoptium_api.trim_end_matches('/'),
                version,
                self.platform,
            ),
            RuntimeKind::Bun => more::bun(&self.http, version, self.platform),
            RuntimeKind::Deno => more::deno(&self.http, version, self.platform),
            RuntimeKind::Dotnet => more::dotnet(
                &self.http,
                self.sources.dotnet_meta.trim_end_matches('/'),
                version,
                self.platform,
            ),
        }
    }

    /// Downloads, verifies and unpacks the newest release of `version`,
    /// replacing an older release of the same version if one is installed.
    pub fn install(
        &self,
        kind: RuntimeKind,
        version: &str,
        progress: &mut dyn FnMut(Step),
    ) -> Result<Installed> {
        progress(Step::Resolving);
        let release = self.resolve(kind, version)?;
        self.install_release(kind, version, &release, progress)
    }

    pub fn install_release(
        &self,
        kind: RuntimeKind,
        version: &str,
        release: &Release,
        progress: &mut dyn FnMut(Step),
    ) -> Result<Installed> {
        check_offered(kind, version)?;
        install::install(
            &self.http,
            &self.downloads,
            release,
            &self.dir(kind, version),
            binary_path(kind, self.platform.os),
            progress,
        )?;
        self.get(kind, version).ok_or(Error::NotInstalled {
            name: catalog::runtime(kind).name.into(),
            version: version.into(),
        })
    }

    pub fn uninstall(&self, kind: RuntimeKind, version: &str) -> Result<()> {
        check_offered(kind, version)?;
        let dest = self.dir(kind, version);
        if self.get(kind, version).is_none() {
            return Err(Error::NotInstalled {
                name: catalog::runtime(kind).name.into(),
                version: version.into(),
            });
        }
        install::remove(&dest)
    }
}

impl RuntimeManager {
    /// The default version for `kind`, if it is set and still installed.
    pub fn default_for(&self, settings: &Settings, kind: RuntimeKind) -> Option<Installed> {
        self.get(kind, settings.default_runtime(kind)?)
    }

    pub fn set_default(
        &self,
        settings: &mut Settings,
        kind: RuntimeKind,
        version: &str,
    ) -> Result<()> {
        check_offered(kind, version)?;
        if self.get(kind, version).is_none() {
            return Err(Error::NotInstalled {
                name: catalog::runtime(kind).name.into(),
                version: version.into(),
            });
        }
        settings.set_default_runtime(kind, Some(version));
        Ok(())
    }

    /// Keeps the default pointing at an installed version after an install
    /// or uninstall: the first install becomes the default, and removing the
    /// default hands it to the newest version left. Returns whether it changed.
    pub fn fix_default(&self, settings: &mut Settings, kind: RuntimeKind) -> bool {
        if self.default_for(settings, kind).is_some() {
            return false;
        }
        let newest = catalog::runtime(kind)
            .versions
            .iter()
            .copied()
            .find(|v| self.get(kind, v).is_some());
        let changed = settings.default_runtime(kind) != newest;
        settings.set_default_runtime(kind, newest);
        changed
    }
}

/// The main program inside an installed runtime folder.
pub fn binary_path(kind: RuntimeKind, os: Os) -> &'static str {
    match (kind, os) {
        (RuntimeKind::Php, Os::Windows) => "php.exe",
        (RuntimeKind::Php, _) => "bin/php",
        (RuntimeKind::Node, Os::Windows) => "node.exe",
        (RuntimeKind::Node, _) => "bin/node",
        (RuntimeKind::Python, Os::Windows) => "python.exe",
        (RuntimeKind::Python, _) => "bin/python3",
        (RuntimeKind::Go, Os::Windows) => "bin/go.exe",
        (RuntimeKind::Go, _) => "bin/go",
        (RuntimeKind::Java, Os::Windows) => "bin/java.exe",
        // macOS JDKs are app bundles.
        (RuntimeKind::Java, Os::Macos) => "Contents/Home/bin/java",
        (RuntimeKind::Java, Os::Linux) => "bin/java",
        (RuntimeKind::Bun, Os::Windows) => "bun.exe",
        (RuntimeKind::Bun, _) => "bun",
        (RuntimeKind::Deno, Os::Windows) => "deno.exe",
        (RuntimeKind::Deno, _) => "deno",
        (RuntimeKind::Dotnet, Os::Windows) => "dotnet.exe",
        (RuntimeKind::Dotnet, _) => "dotnet",
    }
}

/// `JAVA_HOME` for a JDK installed in `install`.
pub fn java_home(install: &Path, os: Os) -> PathBuf {
    match os {
        Os::Macos => install.join("Contents/Home"),
        _ => install.to_owned(),
    }
}

/// Only catalog versions are accepted, which also keeps user input out of paths.
fn check_offered(kind: RuntimeKind, version: &str) -> Result<()> {
    let family = catalog::runtime(kind);
    if !family.available {
        return Err(Error::ModuleUnavailable(family.name.into()));
    }
    if !family.offers(version) {
        return Err(Error::UnknownVersion {
            name: family.name.into(),
            version: version.into(),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::fixtures;
    use crate::download::{sha256_file, testserver};

    fn node_archive(dir: &Path, release: &str) -> (Vec<u8>, String) {
        let path = dir.join("fixture.tar.gz");
        let top = format!("node-v{release}-test");
        fixtures::tar_gz(
            &path,
            &[
                (&format!("{top}/bin/node"), b"#!/bin/sh\necho node\n", 0o755),
                (&format!("{top}/node.exe"), b"MZ", 0o755),
                (&format!("{top}/LICENSE"), b"MIT", 0o644),
            ],
        );
        (std::fs::read(&path).unwrap(), sha256_file(&path).unwrap())
    }

    fn release(base: &str, version: &str, checksum: String) -> Release {
        let file_name = format!("node-v{version}-test.tar.gz");
        Release {
            version: version.into(),
            url: format!("{base}/{file_name}"),
            file_name,
            checksum,
        }
    }

    #[test]
    fn installs_upgrades_and_uninstalls() {
        let home = crate::testutil::tempdir();
        let manager = RuntimeManager::new(&home);
        assert!(manager.installed().is_empty());

        let (bytes, sha) = node_archive(&home, "22.1.0");
        let base = testserver::serve(bytes);
        let mut steps = Vec::new();
        let installed = manager
            .install_release(
                RuntimeKind::Node,
                "22",
                &release(&base, "22.1.0", sha),
                &mut |s| steps.push(s),
            )
            .unwrap();
        assert_eq!(installed.release, "22.1.0");
        assert_eq!(installed.path, home.join("runtimes/node/22"));
        assert!(installed.binary.is_file());
        assert!(installed.path.join("LICENSE").is_file());
        assert_eq!(steps.last(), Some(&Step::Unpacking));
        assert!(steps.iter().any(|s| matches!(s, Step::Downloading { .. })));
        assert_eq!(manager.installed(), vec![installed]);

        // A newer release of the same version replaces the old folder.
        let (bytes, sha) = node_archive(&home, "22.2.0");
        let base = testserver::serve(bytes);
        let upgraded = manager
            .install_release(
                RuntimeKind::Node,
                "22",
                &release(&base, "22.2.0", sha),
                &mut |_| {},
            )
            .unwrap();
        assert_eq!(upgraded.release, "22.2.0");
        assert_eq!(manager.installed().len(), 1);
        let leftovers: Vec<_> = std::fs::read_dir(home.join("runtimes/node"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(leftovers, vec!["22"], "no staging or old folders left");
        assert_eq!(
            std::fs::read_dir(home.join("downloads")).unwrap().count(),
            0
        );

        let mut settings = Settings::default();
        assert!(manager.fix_default(&mut settings, RuntimeKind::Node));
        assert_eq!(settings.default_runtime(RuntimeKind::Node), Some("22"));
        assert!(!manager.fix_default(&mut settings, RuntimeKind::Node));
        assert!(manager
            .set_default(&mut settings, RuntimeKind::Node, "24")
            .is_err());

        manager.uninstall(RuntimeKind::Node, "22").unwrap();
        assert!(manager.installed().is_empty());
        assert!(manager.fix_default(&mut settings, RuntimeKind::Node));
        assert_eq!(settings.default_runtime(RuntimeKind::Node), None);
        assert!(!home.join("runtimes/node/22").exists());
        assert!(manager.uninstall(RuntimeKind::Node, "22").is_err());
    }

    #[test]
    fn a_bad_download_leaves_the_old_install_alone() {
        let home = crate::testutil::tempdir();
        let manager = RuntimeManager::new(&home);
        let (bytes, sha) = node_archive(&home, "22.1.0");
        let base = testserver::serve(bytes);
        manager
            .install_release(
                RuntimeKind::Node,
                "22",
                &release(&base, "22.1.0", sha),
                &mut |_| {},
            )
            .unwrap();

        let wrong = "0".repeat(64);
        let err = manager
            .install_release(
                RuntimeKind::Node,
                "22",
                &release(&base, "22.9.0", wrong),
                &mut |_| {},
            )
            .unwrap_err();
        assert!(matches!(err, Error::Checksum { .. }), "{err}");
        assert_eq!(
            manager.get(RuntimeKind::Node, "22").unwrap().release,
            "22.1.0"
        );
    }

    #[test]
    fn refuses_versions_outside_the_catalog() {
        let home = crate::testutil::tempdir();
        let manager = RuntimeManager::new(&home);
        let fake = Release {
            version: "1".into(),
            url: "http://127.0.0.1:9/x.tar.gz".into(),
            file_name: "x.tar.gz".into(),
            checksum: "0".repeat(64),
        };
        for version in ["../../etc", "19", ""] {
            let err = manager
                .install_release(RuntimeKind::Node, version, &fake, &mut |_| {})
                .unwrap_err();
            assert!(matches!(err, Error::UnknownVersion { .. }), "{err}");
        }
    }

    #[test]
    fn archives_without_the_program_are_rejected() {
        let home = crate::testutil::tempdir();
        let manager = RuntimeManager::new(&home);
        let path = home.join("empty.tar.gz");
        fixtures::tar_gz(&path, &[("node-v1/README.md", b"hi", 0o644)]);
        let sha = sha256_file(&path).unwrap();
        let base = testserver::serve(std::fs::read(&path).unwrap());
        let err = manager
            .install_release(
                RuntimeKind::Node,
                "22",
                &release(&base, "22.1.0", sha),
                &mut |_| {},
            )
            .unwrap_err();
        assert!(err.to_string().contains("does not contain"), "{err}");
        assert!(manager.get(RuntimeKind::Node, "22").is_none());
    }

    /// Downloads real Node.js: `cargo test -p stackyard-core -- --ignored live_`.
    #[test]
    #[ignore]
    fn live_installs_node() {
        let home = crate::testutil::tempdir();
        let manager = RuntimeManager::new(&home);
        let installed = manager
            .install(RuntimeKind::Node, "22", &mut |_| {})
            .unwrap();
        let out = std::process::Command::new(&installed.binary)
            .arg("--version")
            .output()
            .unwrap();
        let printed = String::from_utf8_lossy(&out.stdout);
        assert_eq!(printed.trim(), format!("v{}", installed.release));
        let _ = std::fs::remove_dir_all(&home);
    }

    /// Installs a real runtime and returns what `<program> <arg>` prints.
    fn live_install(kind: RuntimeKind, version: &str, arg: &str) -> (Installed, String) {
        let home = crate::testutil::tempdir();
        let manager = RuntimeManager::new(&home);
        let installed = manager.install(kind, version, &mut |_| {}).unwrap();
        let out = std::process::Command::new(&installed.binary)
            .arg(arg)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        // `java -version` prints to stderr.
        let printed = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        (installed, printed)
    }

    /// Downloads real Python: `cargo test -p stackyard-core -- --ignored live_`.
    #[test]
    #[ignore]
    fn live_installs_python() {
        let (installed, printed) = live_install(RuntimeKind::Python, "3.13", "--version");
        assert_eq!(printed.trim(), format!("Python {}", installed.release));
        // pip and venv come with it.
        let out = std::process::Command::new(&installed.binary)
            .args(["-m", "pip", "--version"])
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        let _ = std::fs::remove_dir_all(installed.path.parent().unwrap());
    }

    #[test]
    #[ignore]
    fn live_installs_go() {
        let (installed, printed) = live_install(RuntimeKind::Go, "1.26", "version");
        assert!(
            printed.contains(&format!("go{} ", installed.release)),
            "{printed}"
        );
    }

    #[test]
    #[ignore]
    fn live_installs_java() {
        let (installed, printed) = live_install(RuntimeKind::Java, "21", "-version");
        let short = installed.release.split('+').next().unwrap().to_string();
        assert!(printed.contains(&short), "{printed}");
        let javac = installed
            .binary
            .with_file_name(format!("javac{}", std::env::consts::EXE_SUFFIX));
        assert!(javac.is_file());
    }
}
