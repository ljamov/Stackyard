//! Ollama, which runs AI models on this computer for apps and AI tools to
//! use over HTTP, offline. Downloads come from the project's official
//! GitHub releases (MIT). The Windows build carries its GPU libraries, so
//! it is large (about 1.5 GB); models are kept in Stackyard's data folder.
//! Ollama unloads a model after 5 minutes without use, so it needs little
//! memory while idle.

use super::{slash, Context};
use crate::download::Http;
use crate::install::Release;
use crate::platform::{Arch, Os, Platform};
use crate::supervisor::ProcessSpec;
use crate::{Error, Result};

const REPO: &str = "ollama/ollama";

/// The release file for a platform, or `None` where none is published.
pub(super) fn asset_name(p: Platform) -> Option<&'static str> {
    Some(match (p.os, p.arch) {
        (Os::Windows, Arch::X64) => "ollama-windows-amd64.zip",
        (Os::Windows, Arch::Arm64) => "ollama-windows-arm64.zip",
        (Os::Macos, _) => "ollama-darwin.tgz",
        (Os::Linux, _) => return None,
    })
}

pub(super) fn resolve(http: &Http, platform: Platform) -> Result<Release> {
    let Some(file_name) = asset_name(platform) else {
        return Err(Error::NoBuild {
            name: "Ollama".into(),
            version: super::github::latest(http, REPO)?.version().into(),
            platform: platform.to_string(),
        });
    };
    super::github::newest_with(http, REPO, "Ollama", &[file_name.to_string()], platform)
}

pub(super) fn spec(ctx: &Context) -> Result<ProcessSpec> {
    let port = ctx.ports[0];
    let mut spec = ctx.base_spec(vec!["serve".into()]);
    spec.env.extend([
        ("OLLAMA_HOST".into(), format!("127.0.0.1:{port}")),
        ("OLLAMA_MODELS".into(), slash(&ctx.data.join("models"))),
        // Only pages on this computer may call it from a browser.
        (
            "OLLAMA_ORIGINS".into(),
            "http://localhost,https://localhost,http://127.0.0.1,https://*.stack,http://*.stack"
                .into(),
        ),
        ("OLLAMA_NOPRUNE".into(), "1".into()),
    ]);
    Ok(spec)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_assets_like_the_releases() {
        let p = |os, arch| Platform { os, arch };
        assert_eq!(
            asset_name(p(Os::Windows, Arch::X64)),
            Some("ollama-windows-amd64.zip")
        );
        assert_eq!(asset_name(p(Os::Linux, Arch::X64)), None);
    }
}
