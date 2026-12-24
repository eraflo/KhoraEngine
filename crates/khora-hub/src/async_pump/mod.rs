// Copyright 2025 eraflo
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0

//! Per-frame async-message drain. Run once at the top of
//! `App::update` so the rest of the frame paints against a coherent
//! state.

use crate::app::HubApp;
use crate::services::github::auth;
use crate::state::{AuthState, Banner, StatusLine};
use khora_sdk::tool_ui::AppContext;

/// Applies every message the background channels queued since the last frame.
///
/// Updates the banner and download progress, and finishes a project
/// creation whose engine download completed.
pub(crate) fn pump_async_messages(app: &mut HubApp, ctx: &mut dyn AppContext) {
    pump_releases(app, ctx);
    pump_engine_download(app, ctx);
    pump_auth(app, ctx);
    expire_banner(app);
}

/// Takes the releases asked for, asking for frames until they come.
fn pump_releases(app: &mut HubApp, ctx: &mut dyn AppContext) {
    if app.releases.poll() {
        ctx.request_repaint();
    }
}

/// Follows the engine download, asking for frames until it ends.
///
/// An engine installed is added to the config, and the project creation that
/// waited for it is finished.
fn pump_engine_download(app: &mut HubApp, ctx: &mut dyn AppContext) {
    let Some(download) = app.engine_download.as_mut() else {
        return;
    };
    let Some(outcome) = download.poll() else {
        ctx.request_repaint();
        return;
    };
    app.engine_download = None;
    app.new_project
        .status
        .take_if(|status| status.while_downloading);

    match outcome {
        Ok(install) => {
            log::info!("Engine {} installed", install.version);
            app.config.engines.push(install.clone());
            let _ = app.config.save();
            if app.new_project.creating_after_download {
                app.create_new_project(&install);
            } else {
                app.banner = Some(Banner::info(format!(
                    "Engine {} downloaded and installed!",
                    install.version
                )));
            }
        }
        Err(e) => {
            let message = format!("Engine download failed: {e}");
            if std::mem::take(&mut app.new_project.creating_after_download) {
                app.new_project.status = Some(StatusLine::problem(message.clone()));
            }
            app.banner = Some(Banner::error(message));
        }
    }
}

fn pump_auth(app: &mut HubApp, ctx: &mut dyn AppContext) {
    let mut auth_done: Option<auth::AuthMessage> = None;
    if let Some(ref rx) = app.settings.auth_rx {
        while let Ok(msg) = rx.try_recv() {
            auth_done = Some(msg);
        }
        ctx.request_repaint();
    }
    if let Some(msg) = auth_done {
        match msg {
            auth::AuthMessage::DeviceCodeReady(code) => {
                let uri = code.verification_uri.clone();
                let user_code = code.user_code.clone();
                if let Err(e) = open::that(&uri) {
                    log::warn!("Could not open browser at {uri}: {e}");
                }
                app.settings.auth = AuthState::Connecting {
                    message: format!("Enter code {user_code} on {uri}"),
                };
            }
            auth::AuthMessage::Authenticated { token, login } => {
                app.banner = Some(Banner::info(format!("Connected to GitHub as @{login}")));
                app.settings.auth = AuthState::Connected { token, login };
                app.settings.auth_rx = None;
            }
            auth::AuthMessage::Failed(e) => {
                app.banner = Some(Banner::error(format!("GitHub auth failed: {e}")));
                app.settings.auth = AuthState::Disconnected;
                app.settings.auth_rx = None;
            }
        }
    }
}

fn expire_banner(app: &mut HubApp) {
    if let Some(b) = app.banner.as_ref()
        && b.is_expired()
    {
        app.banner = None;
    }
}

#[cfg(test)]
mod tests;
