//! A choice on the three layer address forms, never a second copy of the pasted credential.
//! Nothing happens on paste, opening a connection, or picking a row: only on Add or Connect.

use crate::{RustGisApp, connectionui, i18n};
use rustgis_engine::cmd::connections::token_offer;
use serde_json::{Value, json};

#[derive(Default)]
pub(crate) struct Choice {
    pub enabled: bool,
    target: Option<(String, u64, u64)>,
    remember: bool,
    insecure: bool,
}

/// Editing the address withdraws every consent, even for a different key at the same origin.
pub(crate) fn offer(app: &mut RustGisApp, ui: &mut egui::Ui) {
    let s = &app.session;
    let choice = &mut app.dialogs.move_token;
    let Some(offer) = s.connections.connections.first().and_then(|_| token_offer(app.dialogs.text.trim())) else {
        *choice = Choice::default();
        return;
    };
    let eligible = || s.connections.connections.iter().filter(|c| offer.matches(s, c));
    if !choice.enabled && eligible().next().is_none() {
        return;
    }
    ui.separator();
    if ui.checkbox(&mut choice.enabled, tl!("Move token to a saved connection")).changed() {
        *choice = Choice { enabled: choice.enabled, ..Choice::default() };
    }
    if !choice.enabled {
        ui.weak(tl!("Leave this off to keep the token in the address for this session only."));
        return;
    }
    let current = choice.target.as_ref().and_then(|(id, generation, project)| {
        eligible().find(|c| c.id == *id && *generation == s.connections.generation && *project == s.opened)
    });
    let mut picked = None;
    ui.horizontal(|ui| {
        let label = ui.label(tl!("Connection"));
        egui::ComboBox::from_id_salt("move_token")
            .width(280.0)
            .selected_text(current.map_or_else(|| tl!("Choose a connection…").to_string(), |c| c.name.clone()))
            .show_ui(ui, |ui| {
                for c in eligible() {
                    if ui.selectable_label(current == Some(c), &c.name).on_hover_text(&c.address).clicked() {
                        picked = Some(c.id.clone());
                    }
                }
            })
            .response
            .labelled_by(label.id);
    });
    if let Some(id) = picked {
        choice.target = Some((id, s.connections.generation, s.opened));
        choice.remember = false;
        choice.insecure = false;
    }
    let Some(current) = current else { return };
    ui.label(i18n::fmt(
        "This sends {name} to {origin} for this connection. Layers there without a chosen connection may also use this login instead of a token in their address.",
        &[("name", &offer.name), ("origin", &offer.origin)],
    ));
    if offer.arcgis(current) {
        ui.weak(tl!("This connection will use an ArcGIS token."));
    }
    if s.database_logins.has_store() {
        ui.checkbox(&mut choice.remember, tl!("Remember on this computer"));
    } else {
        choice.remember = false;
        ui.weak(tl!("The login lasts for this session only."));
    }
    if offer.origin.starts_with("http://") {
        ui.checkbox(&mut choice.insecure, tl!("Send the login over unencrypted http://"));
    }
}

/// Called after local field validation and before any add, probe or download. The connection
/// command validates the input again. On a refusal the original address remains editable; on
/// success even a retry after a failed download has only the clean address and connection id.
pub(crate) fn prepare(app: &mut RustGisApp, params: &mut Value) -> Result<(), String> {
    let choice = &app.dialogs.move_token;
    if !choice.enabled {
        // Retry after a successful move and failed add: keep that explicit choice, even
        // if another login at this origin has become the default in the meantime.
        if matches!(app.dialogs.open, Some("addUrl" | "addTiles"))
            && let Some(id) = &app.dialogs.connection
        {
            params["connection"] = json!(id);
        }
        return Ok(());
    }
    let error = || tl!("Choose a saved connection without a login for this address.").to_string();
    let (id, generation, project) = choice.target.as_ref().ok_or_else(error)?;
    if *generation != app.session.connections.generation || *project != app.session.opened {
        return Err(error());
    }
    let url = params["url"].as_str().ok_or_else(error)?;
    let offer = token_offer(url).ok_or_else(error)?;
    if offer.origin.starts_with("http://") && !choice.insecure {
        return Err(connectionui::translated(rustgis_engine::service_logins::INSECURE));
    }
    let id = id.clone();
    let login = json!({"id":id, "moveToken":url, "allowInsecure":choice.insecure, "remember":choice.remember && app.session.database_logins.has_store()});
    let result = app.run("connection.login", login).map_err(|e| connectionui::translated(&e))?;
    if let Some(warning) = result["warning"].as_str() {
        app.session.warn(connectionui::translated(warning));
    }
    crate::connectiontree::refresh(app, Some(&id));
    app.dialogs.move_token = Choice::default();
    app.dialogs.text.clone_from(&offer.address);
    app.dialogs.connection = Some(id.clone());
    params["url"] = Value::String(offer.address);
    params["connection"] = Value::String(id);
    Ok(())
}
