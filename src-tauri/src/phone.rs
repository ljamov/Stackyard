//! Open a site on a phone on the same Wi-Fi: the web server also answers
//! on a port of its own on the network, over plain HTTP, and the window
//! shows a QR code with the address.

use std::net::{IpAddr, UdpSocket};
use std::sync::Arc;

use serde::Serialize;
use stackyard_core::engine::Engine;
use stackyard_core::sites::SiteStore;
use tauri::{AppHandle, Manager};

use crate::sitetools::find_site;
use crate::{err, sites_changed, CmdResult};

/// Ports handed out to sites, in order.
const FIRST_PORT: u16 = 8800;

#[derive(Debug, Clone, Serialize)]
pub struct PhoneLink {
    pub on: bool,
    /// `http://192.168.1.20:8800`, when on and the computer is on a network.
    pub url: Option<String>,
    /// The QR code of `url`, as an SVG image.
    pub qr: Option<String>,
}

/// This computer's address on the local network: the one a connection to
/// the internet would leave from. Nothing is sent.
fn lan_address() -> Option<IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("8.8.8.8:80").ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then_some(ip)
}

/// A QR code as a small SVG, dark squares on white with a quiet zone.
pub(crate) fn qr_svg(text: &str) -> Option<String> {
    let code = qrcode::QrCode::new(text.as_bytes()).ok()?;
    let width = code.width();
    let colors = code.to_colors();
    let margin = 4;
    let size = width + margin * 2;
    let mut path = String::new();
    for (i, color) in colors.iter().enumerate() {
        if *color == qrcode::Color::Dark {
            let (x, y) = (i % width + margin, i / width + margin);
            path.push_str(&format!("M{x} {y}h1v1h-1z"));
        }
    }
    Some(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {size} {size}\" shape-rendering=\"crispEdges\"><rect width=\"{size}\" height=\"{size}\" fill=\"#fff\"/><path d=\"{path}\" fill=\"#000\"/></svg>"
    ))
}

fn view(port: Option<u16>) -> PhoneLink {
    let url = port.and_then(|p| lan_address().map(|ip| format!("http://{ip}:{p}")));
    PhoneLink {
        on: port.is_some(),
        qr: url.as_deref().and_then(qr_svg),
        url,
    }
}

#[tauri::command(async)]
pub fn phone_link(domain: String) -> CmdResult<PhoneLink> {
    let (site, _) = find_site(&domain)?;
    Ok(view(site.settings.lan_port))
}

#[tauri::command]
pub async fn set_phone_link(app: AppHandle, domain: String, on: bool) -> CmdResult<PhoneLink> {
    let (_, parked) = find_site(&domain)?;
    if parked {
        return Err("This site comes from a parked folder, which keeps no settings. Add the folder as its own site first.".into());
    }
    let mut store = SiteStore::load().map_err(err)?;
    let port = if on {
        let taken: Vec<u16> = store
            .list()
            .iter()
            .filter_map(|s| s.settings.lan_port)
            .collect();
        let port = (FIRST_PORT..FIRST_PORT + 200)
            .find(|p| !taken.contains(p) && stackyard_core::ports::is_free(*p))
            .ok_or("no free port between 8800 and 9000")?;
        Some(port)
    } else {
        None
    };
    let site = store.set_lan_port(&domain, port).map_err(err)?;
    store.save().map_err(err)?;
    sites_changed(&app);
    if on {
        let engine = app.state::<Arc<Engine>>().inner().clone();
        tauri::async_runtime::spawn_blocking(move || crate::ensure_web(&engine))
            .await
            .map_err(|e| e.to_string())??;
    }
    Ok(view(site.settings.lan_port))
}
