//! Core logic shared by the Stackyard desktop app, the `stackyard` CLI and
//! the MCP server. Nothing in here knows about windows or terminals.

pub mod agents;
pub mod ai;
pub mod aimodels;
pub mod appactions;
pub mod apps;
pub mod archive;
pub mod catalog;
pub mod cleanup;
pub mod cloudlink;
pub mod control;
pub mod customsvc;
pub mod databases;
pub mod debugbundle;
pub mod defender;
pub mod detect;
pub mod dns;
pub mod doctor;
pub mod domain;
pub mod download;
pub mod dumps;
pub mod editors;
pub mod engine;
pub mod error;
pub mod git;
pub mod htaccess;
pub mod images;
pub mod install;
pub mod interface;
pub mod languages;
pub mod licence;
pub mod livepaths;
pub mod logs;
pub(crate) mod manifest;
pub mod mcp;
pub mod modules;
pub mod movein;
pub mod pagediff;
pub mod paths;
pub mod phpcheck;
pub mod phpconfig;
pub mod phpmyadmin;
pub mod platform;
pub mod ports;
pub mod projectfile;
pub mod projects;
pub mod remote;
pub mod runner;
pub mod runtimes;
pub mod scheduler;
pub mod services;
pub mod settings;
pub mod setup;
pub mod share;
pub mod sharelog;
pub mod shell;
pub mod sitecache;
pub mod sitecopy;
pub mod sitedb;
pub mod siteorder;
pub mod sitepack;
pub mod sitepurge;
pub mod sites;
pub mod sitesize;
pub mod starters;
pub mod supervisor;
pub mod system;
pub mod themes;
pub mod thumbnails;
pub mod updateall;
pub mod usage;
pub mod videos;
pub mod wake;
pub mod watch;
pub mod web;
pub mod webhooks;
pub mod wordpress;
pub mod workers;
pub mod workspace;
pub mod wppackage;

pub use error::{Error, Result};

#[cfg(test)]
pub(crate) mod testutil {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A fresh, empty folder for one test.
    pub fn tempdir() -> PathBuf {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "stackyard-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
}
