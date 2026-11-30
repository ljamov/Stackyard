//! Bun and Deno from their GitHub releases (checked against the SHA-256
//! GitHub records for each file), and the .NET SDK from Microsoft's release
//! lists, which give each file's SHA-512.

use serde::Deserialize;

use super::{Arch, Os, Platform, Release};
use crate::download::{is_checksum, Http};
use crate::services::github;
use crate::{Error, Result};

fn bun_asset(p: Platform) -> &'static str {
    match (p.os, p.arch) {
        (Os::Windows, _) => "bun-windows-x64.zip",
        (Os::Linux, Arch::X64) => "bun-linux-x64.zip",
        (Os::Linux, Arch::Arm64) => "bun-linux-aarch64.zip",
        (Os::Macos, Arch::X64) => "bun-darwin-x64.zip",
        (Os::Macos, Arch::Arm64) => "bun-darwin-aarch64.zip",
    }
}

fn deno_asset(p: Platform) -> &'static str {
    match (p.os, p.arch) {
        (Os::Windows, _) => "deno-x86_64-pc-windows-msvc.zip",
        (Os::Linux, Arch::X64) => "deno-x86_64-unknown-linux-gnu.zip",
        (Os::Linux, Arch::Arm64) => "deno-aarch64-unknown-linux-gnu.zip",
        (Os::Macos, Arch::X64) => "deno-x86_64-apple-darwin.zip",
        (Os::Macos, Arch::Arm64) => "deno-aarch64-apple-darwin.zip",
    }
}

/// `bun-v1.3.3` or `v2.5.6` as `1.3.3` / `2.5.6`.
fn plain_version(tag: &str) -> String {
    tag.trim_start_matches("bun-")
        .trim_start_matches('v')
        .to_string()
}

fn from_github(
    http: &Http,
    repo: &str,
    name: &str,
    asset: &str,
    major: &str,
    platform: Platform,
) -> Result<Release> {
    let mut release = github::newest_with(http, repo, name, &[asset.to_string()], platform)?;
    release.version = plain_version(&release.version);
    if release.version.split('.').next() != Some(major) {
        return Err(Error::NoBuild {
            name: name.into(),
            version: major.into(),
            platform: platform.to_string(),
        });
    }
    Ok(release)
}

pub(super) fn bun(http: &Http, major: &str, platform: Platform) -> Result<Release> {
    from_github(
        http,
        "oven-sh/bun",
        "Bun",
        bun_asset(platform),
        major,
        platform,
    )
}

pub(super) fn deno(http: &Http, major: &str, platform: Platform) -> Result<Release> {
    from_github(
        http,
        "denoland/deno",
        "Deno",
        deno_asset(platform),
        major,
        platform,
    )
}

#[derive(Deserialize)]
struct Channel {
    #[serde(rename = "latest-sdk")]
    latest_sdk: String,
    releases: Vec<ChannelRelease>,
}

#[derive(Deserialize)]
struct ChannelRelease {
    sdk: Option<Sdk>,
}

#[derive(Deserialize)]
struct Sdk {
    version: String,
    #[serde(default)]
    files: Vec<SdkFile>,
}

#[derive(Deserialize)]
struct SdkFile {
    name: String,
    #[serde(default)]
    rid: String,
    url: String,
    hash: String,
}

fn rid(p: Platform) -> &'static str {
    match (p.os, p.arch) {
        (Os::Windows, Arch::X64) => "win-x64",
        (Os::Windows, Arch::Arm64) => "win-arm64",
        (Os::Linux, Arch::X64) => "linux-x64",
        (Os::Linux, Arch::Arm64) => "linux-arm64",
        (Os::Macos, Arch::X64) => "osx-x64",
        (Os::Macos, Arch::Arm64) => "osx-arm64",
    }
}

/// The channel's latest SDK zip (or tar.gz) for `platform`, from its
/// `releases.json`.
pub(super) fn pick_dotnet(json: &str, platform: Platform) -> Option<Release> {
    let channel: Channel = serde_json::from_str(json).ok()?;
    let rid = rid(platform);
    let ending = if platform.os == Os::Windows {
        ".zip"
    } else {
        ".tar.gz"
    };
    let sdk = channel
        .releases
        .into_iter()
        .filter_map(|r| r.sdk)
        .find(|s| s.version == channel.latest_sdk)?;
    let file = sdk.files.into_iter().find(|f| {
        f.rid == rid
            && f.name.starts_with("dotnet-sdk")
            && f.name.ends_with(ending)
            && f.url.starts_with("https://")
            && f.hash.len() == 128
            && is_checksum(&f.hash)
    })?;
    let file_name = file.url.rsplit('/').next()?.to_string();
    if file_name.is_empty() || file_name.contains('\\') {
        return None;
    }
    Some(Release {
        version: sdk.version,
        url: file.url,
        file_name,
        checksum: file.hash.to_ascii_lowercase(),
    })
}

pub(super) fn dotnet(
    http: &Http,
    base: &str,
    channel: &str,
    platform: Platform,
) -> Result<Release> {
    let url = format!("{base}/{channel}.0/releases.json");
    let json = http.get_text(&url)?;
    pick_dotnet(&json, platform).ok_or_else(|| Error::NoBuild {
        name: ".NET SDK".into(),
        version: channel.into(),
        platform: platform.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_dotnet_release_lists() {
        let hash = "a".repeat(128);
        let json = format!(
            r#"{{"channel-version":"9.0","latest-release":"9.0.11","latest-sdk":"9.0.307","releases":[
            {{"release-version":"9.0.11","sdk":{{"version":"9.0.307","files":[
              {{"name":"dotnet-sdk-win-x64.exe","rid":"win-x64","url":"https://builds.dotnet.microsoft.com/dotnet/Sdk/9.0.307/dotnet-sdk-9.0.307-win-x64.exe","hash":"{hash}"}},
              {{"name":"dotnet-sdk-win-x64.zip","rid":"win-x64","url":"https://builds.dotnet.microsoft.com/dotnet/Sdk/9.0.307/dotnet-sdk-9.0.307-win-x64.zip","hash":"{hash}"}},
              {{"name":"dotnet-sdk-linux-x64.tar.gz","rid":"linux-x64","url":"https://builds.dotnet.microsoft.com/dotnet/Sdk/9.0.307/dotnet-sdk-9.0.307-linux-x64.tar.gz","hash":"{hash}"}}
            ]}}}},
            {{"release-version":"9.0.10","sdk":{{"version":"9.0.306","files":[]}}}}
            ]}}"#
        );
        let windows = Platform {
            os: Os::Windows,
            arch: Arch::X64,
        };
        let r = pick_dotnet(&json, windows).unwrap();
        assert_eq!(r.version, "9.0.307");
        assert_eq!(r.file_name, "dotnet-sdk-9.0.307-win-x64.zip");
        assert_eq!(r.checksum.len(), 128);
        let linux = Platform {
            os: Os::Linux,
            arch: Arch::X64,
        };
        assert!(pick_dotnet(&json, linux)
            .unwrap()
            .file_name
            .ends_with(".tar.gz"));
        let mac = Platform {
            os: Os::Macos,
            arch: Arch::Arm64,
        };
        assert!(pick_dotnet(&json, mac).is_none());
    }

    #[test]
    fn plain_versions() {
        assert_eq!(plain_version("bun-v1.3.3"), "1.3.3");
        assert_eq!(plain_version("v2.5.6"), "2.5.6");
        assert_eq!(
            bun_asset(Platform {
                os: Os::Windows,
                arch: Arch::X64
            }),
            "bun-windows-x64.zip"
        );
    }
}
