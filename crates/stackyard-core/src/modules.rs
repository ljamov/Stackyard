//! Modules: every runtime, service and feature can be switched off.
//! A module that is off downloads nothing, starts nothing and hides its screen.

use serde::Serialize;

use crate::platform::{Os, Platform};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ModuleGroup {
    Runtime,
    Service,
    Feature,
}

#[derive(Debug, Clone, Serialize)]
pub struct ModuleDef {
    pub id: &'static str,
    pub name: &'static str,
    pub group: ModuleGroup,
    pub description: &'static str,
    /// State on a fresh install.
    pub on_by_default: bool,
    /// `false` = listed as "coming soon" and cannot be switched on yet.
    pub available: bool,
    /// Systems this module has no build for.
    #[serde(skip)]
    pub not_on: &'static [Os],
}

impl ModuleDef {
    const fn not_on(mut self, os: &'static [Os]) -> Self {
        self.not_on = os;
        self
    }

    /// Available, and offered for the system Stackyard runs on.
    pub fn available_here(&self) -> bool {
        self.available && !self.not_on.contains(&Platform::current().os)
    }
}

const fn module(
    id: &'static str,
    name: &'static str,
    group: ModuleGroup,
    description: &'static str,
    on_by_default: bool,
    available: bool,
) -> ModuleDef {
    ModuleDef {
        id,
        name,
        group,
        description,
        on_by_default,
        available,
        not_on: &[],
    }
}

use ModuleGroup::{Feature, Runtime, Service};

pub const MODULES: &[ModuleDef] = &[
    module(
        "php",
        "PHP",
        Runtime,
        "PHP versions for sites and the shell",
        true,
        true,
    ),
    module(
        "node",
        "Node.js",
        Runtime,
        "Node.js versions for sites and the shell",
        true,
        true,
    ),
    module(
        "python",
        "Python",
        Runtime,
        "Python versions for Django, Flask and FastAPI sites and the shell",
        false,
        true,
    ),
    module(
        "go",
        "Go",
        Runtime,
        "Go toolchains for Go sites and the shell",
        false,
        true,
    ),
    module(
        "java",
        "Java",
        Runtime,
        "Java JDKs (Eclipse Temurin) for Spring Boot, Quarkus and Micronaut sites and the shell",
        false,
        true,
    ),
    module(
        "bun",
        "Bun",
        Runtime,
        "Bun for Bun apps (Hono, Elysia) and the shell",
        false,
        true,
    ),
    module(
        "deno",
        "Deno",
        Runtime,
        "Deno for Deno apps (Fresh) and the shell",
        false,
        true,
    ),
    module(
        "dotnet",
        ".NET",
        Runtime,
        ".NET SDKs for ASP.NET Core sites and the shell",
        false,
        true,
    ),
    module(
        "caddy",
        "Caddy",
        Service,
        "Web server for local sites, with automatic HTTPS",
        true,
        true,
    ),
    module(
        "mysql",
        "MySQL",
        Service,
        "MySQL database server",
        true,
        true,
    ),
    module(
        "mariadb",
        "MariaDB",
        Service,
        "MySQL-compatible database (Windows and Linux)",
        false,
        true,
    )
    .not_on(&[Os::Macos]),
    module(
        "mailpit",
        "Mailpit",
        Service,
        "Catches outgoing mail for testing",
        false,
        true,
    ),
    module(
        "postgres",
        "PostgreSQL",
        Service,
        "PostgreSQL database server",
        false,
        true,
    ),
    module(
        "redis",
        "Redis",
        Service,
        "Cache and queues, for WordPress object cache and Laravel cache, sessions and queues",
        false,
        true,
    ),
    module(
        "meilisearch",
        "Meilisearch",
        Service,
        "Fast search engine for apps, with a search preview page",
        false,
        true,
    ),
    module(
        "mongodb",
        "MongoDB",
        Service,
        "Document database (MongoDB Community Server, downloaded from mongodb.com)",
        false,
        true,
    ),
    module(
        "seaweedfs",
        "SeaweedFS",
        Service,
        "S3-compatible storage for uploads and buckets, like MinIO or AWS S3",
        false,
        true,
    ),
    module(
        "nats",
        "NATS",
        Service,
        "Message queue with JetStream, for jobs and events between apps",
        false,
        true,
    ),
    module(
        "ollama",
        "Ollama",
        Service,
        "Run AI models on this computer, offline, for apps and AI tools (about 1.5 GB download)",
        false,
        true,
    ),
    module(
        "shell",
        "Stackyard Shell",
        Feature,
        "Terminal and PATH shims with each project's versions",
        true,
        true,
    ),
    module(
        "mcp",
        "MCP server",
        Feature,
        "Lets AI coding tools see and manage sites and services",
        false,
        true,
    ),
    module(
        "ai",
        "AI coding tools",
        Feature,
        "Install Claude Code, Codex, Gemini CLI and more on Stackyard's Node.js, and open them in a site's folder",
        true,
        true,
    ),
    module(
        "phpmyadmin",
        "phpMyAdmin",
        Feature,
        "Full database manager in your browser at phpmyadmin.stack: import, export, edit tables",
        false,
        true,
    ),
    module(
        "databases",
        "Databases screen",
        Feature,
        "Browse tables, run queries, back up and restore MySQL, MariaDB and PostgreSQL",
        true,
        true,
    ),
    module(
        "updates",
        "Updates",
        Feature,
        "Checks for new Stackyard versions every half hour and tells you; you choose when to install",
        true,
        true,
    ),
    module(
        "logs",
        "Log viewer",
        Feature,
        "Live logs from every service, with search",
        true,
        true,
    ),
    module(
        "remote",
        "Remote servers",
        Feature,
        "Upload and download site files over SFTP, FTPS or FTP (Cloudways, cPanel, any VPS)",
        true,
        true,
    ),
    module(
        "git",
        "Git",
        Feature,
        "Link sites to GitHub or any Git host, then pull, commit and push (uses Git on your computer)",
        true,
        true,
    ),
    module(
        "sitesettings",
        "Site settings",
        Feature,
        "Per-site folder served, domain ending, HTTPS, environment variables, PHP settings and a start command",
        true,
        true,
    ),
    module(
        "sitebackups",
        "Site backups",
        Feature,
        "Back up a site's files and database in one zip, and restore it",
        true,
        true,
    ),
    module(
        "sitetransfer",
        "Site import and export",
        Feature,
        "Pack a site, with its database and settings, into one file to open on another computer",
        true,
        true,
    ),
    module(
        "wordpress",
        "WordPress tools",
        Feature,
        "Plugins, themes, users, debug log, search and replace and WooCommerce tools for WordPress sites (WP-CLI is downloaded when you first use them)",
        true,
        true,
    ),
    module(
        "share",
        "Public links",
        Feature,
        "Share a local site at a temporary public address through Cloudflare's free quick tunnels (cloudflared is downloaded when you first use it)",
        false,
        true,
    ),
    module(
        "terminal",
        "Terminal",
        Feature,
        "A terminal in the window's panel that opens in a site's folder with its PHP and Node.js versions",
        true,
        true,
    ),
    module(
        "scheduler",
        "Task scheduler",
        Feature,
        "Run commands on a schedule in a project folder, like cron",
        false,
        true,
    ),
    module(
        "images",
        "Image optimizer",
        Feature,
        "Make WebP and AVIF copies of JPG and PNG images, and smaller JPGs and PNGs",
        true,
        true,
    ),
    module(
        "videos",
        "Video optimizer",
        Feature,
        "Make web-ready MP4, WebM and GIF copies of videos with FFmpeg (downloaded when you first use it)",
        true,
        true,
    ),
    module(
        "sleep",
        "Sleep when idle",
        Feature,
        "Stop MySQL, MariaDB and PHP after a while without use to free memory; the next visit starts them again",
        true,
        true,
    ),
    module(
        "workers",
        "Background workers",
        Feature,
        "Keep queue workers, schedulers and other commands running beside a site, with logs and restart on crash",
        true,
        true,
    ),
    module(
        "sitechecks",
        "Preview and checks",
        Feature,
        "A site's preview that reloads when you save, a broken-link and SEO check, and export as plain HTML",
        true,
        true,
    ),
    module(
        "customservices",
        "Your own services",
        Feature,
        "Run programs of your own as services, described in a file in services.d (start, stop, restart on crash, log)",
        true,
        true,
    ),
    module(
        "webhooks",
        "Webhook inspector",
        Feature,
        "Catch webhooks from payment providers and Git hosts, read them, pass them on to a site and send them again; runs only while switched on",
        true,
        true,
    ),
];

pub fn find(id: &str) -> Option<&'static ModuleDef> {
    MODULES.iter().find(|m| m.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique() {
        let mut ids: Vec<_> = MODULES.iter().map(|m| m.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), MODULES.len());
    }

    #[test]
    fn every_catalog_entry_has_a_module() {
        for service in crate::catalog::SERVICES {
            assert!(find(service.id).is_some(), "no module for {}", service.id);
        }
    }
}
