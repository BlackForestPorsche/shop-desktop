//! "The shop site didn't answer" page (Electron `did-fail-load`). Neither web engine
//! tells us that a page failed, so each load is checked from here: ask the shop
//! ourselves, and if it does not answer and no shop page came up either, show the page.

use crate::session::SHOP_BASE;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::time::Duration;
use tauri::{AppHandle, Manager};

/// Shop pages that came up. Counted by inject.js, which does not run on an error page.
static PAGES: AtomicU64 = AtomicU64::new(0);
static LOADS: AtomicU64 = AtomicU64::new(0);

/// Release builds serve ../public from this address.
#[cfg(windows)]
const OFFLINE_PAGE: &str = "http://tauri.localhost/offline.html";
#[cfg(not(windows))]
const OFFLINE_PAGE: &str = "tauri://localhost/offline.html";

pub fn page_came_up() {
    PAGES.fetch_add(1, SeqCst);
}

/// Call right before the window loads or reloads the shop.
pub fn watch_load(app: &AppHandle) {
    let pages = PAGES.load(SeqCst);
    let load = LOADS.fetch_add(1, SeqCst) + 1;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        for _ in 0..2 {
            if answers(&format!("{SHOP_BASE}/version.json")).await {
                return;
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
        // The page can come up although we got no answer, through a proxy for example.
        if PAGES.load(SeqCst) != pages || LOADS.load(SeqCst) != load {
            return;
        }
        crate::crash_log::warn("the shop did not answer; showing the offline page");
        if let (Some(win), Ok(page)) = (app.get_webview_window("main"), OFFLINE_PAGE.parse()) {
            let _ = win.navigate(page);
        }
    });
}

/// Any reply counts, an error page from the shop too: then the window shows that.
async fn answers(url: &str) -> bool {
    let client = reqwest::Client::builder().timeout(Duration::from_secs(8)).build();
    match client {
        Ok(client) => client.get(url).header("Cache-Control", "no-cache").send().await.is_ok(),
        Err(_) => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn only_no_reply_at_all_is_offline() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/version.json", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let _ = stream.read(&mut [0u8; 1024]).await;
            let _ = stream
                .write_all(b"HTTP/1.1 500 Oops\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .await;
        });
        assert!(answers(&url).await);
        server.await.unwrap();
        assert!(!answers(&url).await);
    }

    #[test]
    fn the_window_may_open_the_offline_page() {
        use crate::allowlist::{classify_url, UrlKind};
        assert_eq!(classify_url(OFFLINE_PAGE).0, UrlKind::Shop);
    }
}
