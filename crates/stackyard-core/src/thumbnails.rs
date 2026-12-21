//! Pictures of sites for the Sites screen and the WordPress view.
//!
//! A picture is a screenshot of the site's home page, taken by a Chromium
//! browser already on the computer (Edge, which every Windows has, Chrome,
//! Chromium or Brave) running headless, shrunk to a small JPEG and kept in
//! `cache/thumbnails`. Without such a browser a WordPress site shows its
//! theme's own `screenshot.png`. Nothing is downloaded for this.

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime};

use image::imageops::FilterType;
use image::ImageReader;

use crate::{Error, Result};

/// How big the kept pictures are, in pixels: 16:10, like the screenshot.
const WIDTH: u32 = 480;
const HEIGHT: u32 = 300;
/// A picture older than this is taken again when it is next shown. Each
/// one loads the site's home page, which on a slow disk keeps PHP and the
/// disk busy for minutes, so pictures stay a week unless asked for anew.
pub const FRESH: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// A browser that takes longer than this is stopped.
const TIMEOUT: Duration = Duration::from_secs(45);

pub fn dir(home: &Path) -> PathBuf {
    home.join("cache").join("thumbnails")
}

/// Where the picture of the site with `domain` is kept.
pub fn file(home: &Path, domain: &str) -> PathBuf {
    let safe: String = domain
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    dir(home).join(format!("{safe}.jpg"))
}

/// The kept picture, if there is one, and whether it is still fresh.
pub fn cached(home: &Path, domain: &str) -> Option<(PathBuf, bool)> {
    let path = file(home, domain);
    let modified = std::fs::metadata(&path).ok()?.modified().ok()?;
    let age = SystemTime::now()
        .duration_since(modified)
        .unwrap_or_default();
    Some((path, age < FRESH))
}

/// A Chromium browser on this computer: `STACKYARD_BROWSER` when set.
pub fn browser() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("STACKYARD_BROWSER") {
        return Some(PathBuf::from(path)).filter(|p| p.is_file());
    }
    let mut places: Vec<PathBuf> = Vec::new();
    if cfg!(windows) {
        let roots = ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"]
            .into_iter()
            .filter_map(std::env::var_os)
            .map(PathBuf::from);
        for root in roots {
            places.push(root.join(r"Microsoft\Edge\Application\msedge.exe"));
            places.push(root.join(r"Google\Chrome\Application\chrome.exe"));
            places.push(root.join(r"BraveSoftware\Brave-Browser\Application\brave.exe"));
            places.push(root.join(r"Chromium\Application\chrome.exe"));
        }
    } else if cfg!(target_os = "macos") {
        for app in [
            "Google Chrome.app/Contents/MacOS/Google Chrome",
            "Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
            "Chromium.app/Contents/MacOS/Chromium",
            "Brave Browser.app/Contents/MacOS/Brave Browser",
        ] {
            places.push(Path::new("/Applications").join(app));
            if let Some(home) = dirs::home_dir() {
                places.push(home.join("Applications").join(app));
            }
        }
    } else {
        let path = std::env::var_os("PATH").unwrap_or_default();
        for dir in std::env::split_paths(&path) {
            for name in [
                "google-chrome",
                "google-chrome-stable",
                "chromium",
                "chromium-browser",
                "microsoft-edge",
                "brave-browser",
            ] {
                places.push(dir.join(name));
            }
        }
    }
    places.into_iter().find(|p| p.is_file())
}

/// Takes a screenshot of `url` with `browser` and keeps it as the
/// picture of `domain`. A page that comes out blank (still loading, or
/// white with next to nothing on it) is tried once more with longer to
/// load; if it is still blank no picture is kept, so the site's logo shows.
pub fn capture(home: &Path, browser: &Path, domain: &str, url: &str) -> Result<PathBuf> {
    let dir = dir(home);
    std::fs::create_dir_all(&dir).map_err(|source| Error::Io {
        path: dir.clone(),
        source,
    })?;
    let dest = file(home, domain);
    let mut bytes = shoot(&dir, browser, url, 8_000, (1280, 800))?;
    if is_blank(&bytes) {
        bytes = shoot(&dir, browser, url, 20_000, (1280, 800))?;
        if is_blank(&bytes) {
            forget(home, domain);
            return Err(Error::Shell("the page came out blank".into()));
        }
    }
    save_small(&bytes, &dest)?;
    Ok(dest)
}

/// A full-size PNG of the top `height` pixels of `url`, `width` wide, for
/// comparing pages (Look before push). Uses the same browser and profile as
/// site pictures, kept in `home`'s picture cache.
pub fn page_picture(
    home: &Path,
    browser: &Path,
    url: &str,
    width: u32,
    height: u32,
) -> Result<Vec<u8>> {
    shoot(&dir(home), browser, url, 10_000, (width, height))
}

/// One headless screenshot of `url`, letting the page load for `budget_ms`.
///
/// A browser that quits at once without a picture has usually handed the
/// page to another copy of itself still holding the profile; those are
/// stopped and the picture is tried once more. The cache folder is made
/// again before each try, in case it was cleaned away meanwhile.
fn shoot(
    dir: &Path,
    browser: &Path,
    url: &str,
    budget_ms: u32,
    size: (u32, u32),
) -> Result<Vec<u8>> {
    static SHOT: AtomicU64 = AtomicU64::new(0);
    // A browser left from an earlier picture (or an earlier Stackyard) holds
    // the profile: a new one would hand the page to it and quit at once,
    // leaving no file. Once per run, and after every browser that had to be
    // stopped, those are ended first.
    static CHECKED: AtomicBool = AtomicBool::new(false);
    // Two browsers on one profile hand pages to each other: one at a time.
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let profile = dir.join("profile");
    for attempt in 0..2 {
        std::fs::create_dir_all(dir).map_err(|source| Error::Io {
            path: dir.to_path_buf(),
            source,
        })?;
        if !CHECKED.swap(true, Ordering::SeqCst) {
            stop_profile_browsers(&profile);
        }
        let shot = dir.join(format!(
            "{}-{}.png",
            std::process::id(),
            SHOT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_file(&shot);
        let timed_out = run_browser(browser, &profile, url, budget_ms, size, &shot)?;
        if timed_out {
            CHECKED.store(false, Ordering::SeqCst);
        }
        match std::fs::read(&shot) {
            Ok(bytes) => {
                let _ = std::fs::remove_file(&shot);
                return Ok(bytes);
            }
            Err(_) if attempt == 0 => {
                // No picture: clear out any browser holding the profile and
                // try again.
                CHECKED.store(false, Ordering::SeqCst);
            }
            Err(_) => {}
        }
    }
    Err(Error::Shell(
        "the browser closed without taking a picture; it is tried again next time".into(),
    ))
}

/// Runs the headless browser until it ends or runs out of time; true when
/// it had to be stopped.
fn run_browser(
    browser: &Path,
    profile: &Path,
    url: &str,
    budget_ms: u32,
    (width, height): (u32, u32),
    shot: &Path,
) -> Result<bool> {
    let mut command = Command::new(browser);
    command
        .arg("--headless=new")
        .arg("--disable-gpu")
        .arg("--hide-scrollbars")
        .arg("--mute-audio")
        .arg("--no-first-run")
        .arg("--no-default-browser-check")
        .arg("--disable-extensions")
        // Sites use Stackyard's own local certificate authority, which a
        // separate profile may not trust yet.
        .arg("--ignore-certificate-errors")
        .arg(format!("--user-data-dir={}", profile.display()))
        .arg(format!("--window-size={width},{height}"))
        .arg(format!("--virtual-time-budget={budget_ms}"))
        .arg(format!("--screenshot={}", shot.display()))
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // Chromium refuses to run as root with its sandbox on (some Linux
    // setups and containers run Stackyard as root).
    #[cfg(unix)]
    if unsafe { libc::geteuid() } == 0 {
        command.arg("--no-sandbox");
    }
    crate::platform::hide_console(&mut command);
    let mut child = command.spawn().map_err(|source| Error::Spawn {
        program: browser.display().to_string(),
        source,
    })?;
    // It ends with Stackyard, whatever happens.
    #[cfg(windows)]
    crate::platform::end_with_this_process(&child);
    let started = Instant::now();
    loop {
        if child.try_wait().ok().flatten().is_some() {
            return Ok(false);
        }
        if started.elapsed() > TIMEOUT {
            stop_tree(child);
            return Ok(true);
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Stops the browser and every process it started: ending only the first
/// one left Edge's page, GPU and helper processes running (hundreds of MB).
fn stop_tree(mut child: Child) {
    #[cfg(windows)]
    {
        let mut taskkill = Command::new("taskkill");
        taskkill
            .args(["/PID", &child.id().to_string(), "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        crate::platform::hide_console(&mut taskkill);
        let _ = taskkill.status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Ends browsers still running with the picture profile (left by a stopped
/// picture, or by an earlier Stackyard). Only processes whose command line
/// names that profile folder are touched, never the person's own browser.
fn stop_profile_browsers(profile: &Path) {
    #[cfg(windows)]
    {
        let script = "$want = $env:STACKYARD_PROFILE; \
            Get-CimInstance Win32_Process -ErrorAction SilentlyContinue | \
            Where-Object { $_.CommandLine -and $_.CommandLine.Contains($want) } | \
            ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }";
        let _ = crate::system::powershell_command(script)
            .env(
                "STACKYARD_PROFILE",
                format!("--user-data-dir={}", profile.display()),
            )
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(not(windows))]
    let _ = profile;
}

/// Whether a screenshot is one colour all over, give or take a few specks:
/// in a thumbnail that is only a white (or grey) box. Unreadable counts as blank.
pub fn is_blank(bytes: &[u8]) -> bool {
    let Ok(img) = image::load_from_memory(bytes) else {
        return true;
    };
    let img = img.to_rgb8();
    let Some(&first) = img.pixels().next() else {
        return true;
    };
    let differs = |p: &image::Rgb<u8>| {
        p.0.iter()
            .zip(first.0)
            .map(|(a, b)| a.abs_diff(b) as u32)
            .sum::<u32>()
            > 24
    };
    let other = img.pixels().filter(|p| differs(p)).count();
    // Under half a percent: a word or two of text on an empty page.
    other * 200 < img.pixels().len()
}

/// Shrinks an image (PNG, JPEG or WebP) to the picture size, cropping to
/// 16:10 from the top, and saves it as a JPEG.
pub fn save_small(bytes: &[u8], dest: &Path) -> Result<()> {
    let jpeg = small_jpeg(bytes, WIDTH, HEIGHT)?;
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|source| Error::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    std::fs::write(dest, jpeg).map_err(|source| Error::Io {
        path: dest.to_path_buf(),
        source,
    })
}

/// `bytes` as a JPEG of `width` × `height`, cropped from the top so a page's
/// header stays in the picture.
pub fn small_jpeg(bytes: &[u8], width: u32, height: u32) -> Result<Vec<u8>> {
    let bad = |e: String| Error::Shell(format!("could not read the picture: {e}"));
    let img = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| bad(e.to_string()))?
        .decode()
        .map_err(|e| bad(e.to_string()))?;
    let scale = (width as f32 / img.width() as f32).max(height as f32 / img.height() as f32);
    let resized = img.resize_exact(
        ((img.width() as f32 * scale).ceil() as u32).max(width),
        ((img.height() as f32 * scale).ceil() as u32).max(height),
        FilterType::Triangle,
    );
    let x = (resized.width() - width) / 2;
    let cropped = resized.crop_imm(x, 0, width, height).to_rgb8();
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 82)
        .encode_image(&cropped)
        .map_err(|e| bad(e.to_string()))?;
    Ok(out)
}

/// Forgets a site's picture, e.g. when the site is removed.
pub fn forget(home: &Path, domain: &str) {
    let _ = std::fs::remove_file(file(home, domain));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrinks_and_crops_from_the_top() {
        let mut png = Vec::new();
        image::RgbImage::from_pixel(1280, 2000, image::Rgb([200, 30, 30]))
            .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let jpeg = small_jpeg(&png, WIDTH, HEIGHT).unwrap();
        let back = image::load_from_memory(&jpeg).unwrap();
        assert_eq!((back.width(), back.height()), (WIDTH, HEIGHT));
    }

    #[test]
    fn tells_a_blank_page_from_a_real_one() {
        let png = |img: image::RgbImage| {
            let mut out = Vec::new();
            img.write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
                .unwrap();
            out
        };
        let white = image::RgbImage::from_pixel(400, 250, image::Rgb([255, 255, 255]));
        assert!(is_blank(&png(white.clone())));
        // A header bar across the top of a white page is a page.
        let mut page = white;
        for y in 0..40 {
            for x in 0..400 {
                page.put_pixel(x, y, image::Rgb([30, 60, 120]));
            }
        }
        assert!(!is_blank(&png(page)));
        assert!(is_blank(b"not a picture"));
    }

    #[test]
    fn names_files_after_the_domain() {
        let home = Path::new("/h");
        assert!(file(home, "shop.stack").ends_with("cache/thumbnails/shop.stack.jpg"));
        assert!(file(home, "../x").ends_with("cache/thumbnails/.._x.jpg"));
    }

    #[cfg(unix)]
    fn fake_browser(dir: &Path, script: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join("browser.sh");
        std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[cfg(unix)]
    #[test]
    fn a_browser_that_leaves_no_picture_gives_a_plain_error() {
        let tmp = crate::testutil::tempdir();
        let browser = fake_browser(&tmp, "exit 0");
        // The cache folder is gone (cleaned away): it is made again.
        let cache = tmp.join("cache/thumbnails");
        let err = shoot(&cache, &browser, "https://a.stack/", 100, (1280, 800)).unwrap_err();
        assert!(
            err.to_string().contains("without taking a picture"),
            "{err}"
        );
        assert!(cache.is_dir());
    }

    #[cfg(unix)]
    #[test]
    fn a_picture_the_browser_writes_is_read_back() {
        let tmp = crate::testutil::tempdir();
        // Writes "png" to the file named by --screenshot=.
        let browser = fake_browser(
            &tmp,
            r#"for a in "$@"; do case "$a" in --screenshot=*) printf png > "${a#--screenshot=}";; esac; done"#,
        );
        let cache = tmp.join("cache/thumbnails");
        assert_eq!(
            shoot(&cache, &browser, "https://a.stack/", 100, (1280, 800)).unwrap(),
            b"png"
        );
    }
}
