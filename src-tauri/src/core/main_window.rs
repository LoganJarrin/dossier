//! The main window. tauri.conf.json describes it with `"create": false` and
//! setup builds it here from that same config, so it can carry a new-window
//! handler: a link that asks for a new window (the Mail reader renders email
//! in a sandboxed iframe whose links target `_blank`) opens in the default
//! browser or mail app instead of doing nothing. No in-app window is created.

use tauri::webview::NewWindowResponse;
use tauri::{App, Runtime, WebviewWindowBuilder};

const LABEL: &str = "main";

/// Schemes handed to the system; anything else (about:, data:, file:) is dropped.
fn opens_externally(scheme: &str) -> bool {
    matches!(scheme, "http" | "https" | "mailto")
}

pub fn build<R: Runtime>(app: &App<R>) -> tauri::Result<()> {
    let Some(config) = app.config().app.windows.iter().find(|w| w.label == LABEL).cloned() else {
        log::error!("tauri.conf.json has no \"{LABEL}\" window");
        return Ok(());
    };
    WebviewWindowBuilder::from_config(app.handle(), &config)?
        .on_new_window(|url, _features| {
            if opens_externally(url.scheme()) {
                if let Err(e) = tauri_plugin_opener::open_url(url.as_str(), None::<&str>) {
                    log::warn!("could not open a {} link: {e}", url.scheme());
                }
            } else {
                log::info!("blocked a new window for a {} URL", url.scheme());
            }
            NewWindowResponse::Deny
        })
        .build()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_and_mail_links_leave_the_app() {
        assert!(opens_externally("https"));
        assert!(opens_externally("mailto"));
        assert!(!opens_externally("about"));
        assert!(!opens_externally("file"));
        assert!(!opens_externally("javascript"));
    }
}
