//! Qui fait la requête : le Core l'a vérifié et le dit par ses en-têtes (`X-Strata-*`) ; Studio
//! n'a ni page de connexion ni comptes. Sans ces en-têtes (lancé à part, en développement avec
//! `STRATA_STUDIO_DEV=1`), un administrateur local.
use axum::{
    extract::FromRequestParts,
    http::{request::Parts, HeaderMap, StatusCode},
};
use serde::Serialize;

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct User {
    pub id: String,
    /// Le nom d'utilisateur.
    pub name: String,
    /// Le nom affiché.
    pub display: String,
    /// Administrateur des serveurs.
    pub admin: bool,
    pub theme: String,
    #[serde(skip)]
    pub rights: Vec<String>,
    /// Le poste (ses commandes partent de là), et les canaux qu'il met à l'antenne (None : pas de limite).
    #[serde(skip)]
    pub station: String,
    #[serde(skip)]
    pub air: Option<Vec<String>>,
}

/// Un en-tête encodé en pourcentage.
fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%' && i + 2 < b.len())
            .then(|| std::str::from_utf8(&b[i + 1..i + 3]).ok())
            .flatten()
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Les droits de Studio (`[[rights]]` de la fiche), donnés groupe par groupe dans le Core.
pub const RUN: &str = "studio.run";
pub const CUT: &str = "studio.cut";
pub const PACE: &str = "studio.pace";
pub const LISTEN: &str = "studio.listen";
pub const REDO: &str = "studio.redo";
pub const HOLD: &str = "studio.hold";
pub const PEOPLE: &str = "studio.people";
pub const INVITE: &str = "studio.invite";
pub const RECORD: &str = "studio.record";
pub const SEND: &str = "studio.broadcast";
pub const DRESS: &str = "studio.dress";
pub const SHOWS: &str = "studio.shows";
pub const DROP: &str = "studio.shows.remove";
pub const FILES: &str = "studio.files";
pub const FINISH: &str = "studio.files.finish";
pub const DOWNLOAD: &str = "studio.files.download";
pub const EXPORT: &str = "studio.files.send";
pub const REMOVE: &str = "studio.files.remove";
pub const SETUP: &str = "studio.setup";
/// Allumer, éteindre ; montrer une autre source ; lancer un média ; les invités de Call ; l'ambiance ; ajouter des médias.
pub const POWER: &str = "studio.power";
pub const SOURCES: &str = "studio.computer";
pub const JINGLE: &str = "studio.jingle";
pub const GUESTS: &str = "studio.guests";
pub const LIGHTS: &str = "studio.lights";
pub const JINGLES: &str = "studio.jingles";
/// Envoyer un média sur un écran du plateau.
pub const SCREENS: &str = "studio.screens";
pub const RIGHTS: [&str; 26] = [
    POWER, RUN, REDO, HOLD, CUT, SOURCES, JINGLE, SCREENS, GUESTS, LIGHTS, PACE, LISTEN, PEOPLE, INVITE, RECORD, SEND,
    DRESS, JINGLES, SHOWS, DROP, FILES, FINISH, DOWNLOAD, EXPORT, REMOVE, SETUP,
];

impl User {
    pub fn from_headers(h: &HeaderMap) -> Option<User> {
        let get = |k: &str| h.get(k).and_then(|v| v.to_str().ok()).unwrap_or_default();
        let id = get("x-strata-user-id");
        let list = |k: &str| get(k).split(',').map(|r| r.trim().to_string()).filter(|r| !r.is_empty()).collect();
        (!id.is_empty()).then(|| User {
            id: id.to_string(),
            name: decode(get("x-strata-user")),
            display: decode(get("x-strata-user-name")),
            admin: get("x-strata-admin") == "1",
            theme: get("x-strata-theme").to_string(),
            rights: list("x-strata-rights"),
            station: get("x-strata-station").to_string(),
            air: h.contains_key("x-strata-station-outputs").then(|| list("x-strata-station-outputs")),
        })
    }

    /// Ce droit, sinon un refus qui le nomme.
    pub fn need(&self, right: &str) -> crate::ApiResult<()> {
        self.can(right).then_some(()).ok_or_else(|| (StatusCode::FORBIDDEN, format!("missing right: {right}")))
    }

    /// Son poste met-il le programme de ce studio à l'antenne ? Un administrateur, de partout.
    pub fn airs(&self, app: &crate::App) -> bool {
        self.on(&app.channel("pgm"))
    }

    fn on(&self, channel: &str) -> bool {
        self.admin
            || self
                .air
                .as_ref()
                .map_or(!self.id.starts_with("station:"), |l| l.iter().any(|x| x == "*" || x == channel))
    }

    /// Ce droit, d'un poste qui a l'antenne.
    pub fn need_air(&self, app: &crate::App, right: &str) -> crate::ApiResult<()> {
        self.need(right)?;
        self.airs(app).then_some(()).ok_or((StatusCode::FORBIDDEN, "this station is not on air".into()))
    }

    /// A-t-il ce droit ? Un administrateur les a tous.
    pub fn can(&self, right: &str) -> bool {
        self.admin || self.rights.iter().any(|r| r == right)
    }
}

/// Studio lancé à part, pour l'essayer.
pub fn dev() -> bool {
    std::env::var("STRATA_STUDIO_DEV").is_ok_and(|v| v == "1")
}

impl<S: Send + Sync> FromRequestParts<S> for User {
    type Rejection = (StatusCode, String);

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        if let Some(u) = User::from_headers(&parts.headers) {
            return Ok(u);
        }
        if dev() {
            return Ok(User {
                id: "dev".into(),
                name: "dev".into(),
                display: "Développement".into(),
                admin: true,
                ..User::default()
            });
        }
        Err((StatusCode::UNAUTHORIZED, "open Studio from Strata Core".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers() {
        let mut h = HeaderMap::new();
        assert!(User::from_headers(&h).is_none());
        h.insert("x-strata-user-id", "u1".parse().unwrap());
        h.insert("x-strata-user-name", "Ann%20L%C3%A9vy".parse().unwrap());
        let u = User::from_headers(&h).unwrap();
        assert_eq!((u.display.as_str(), u.can(RUN), u.can(FILES)), ("Ann Lévy", false, false));
        h.insert("x-strata-rights", "studio.access,studio.run".parse().unwrap());
        let u = User::from_headers(&h).unwrap();
        assert!(u.can(RUN) && !u.can(FILES) && u.need(FILES).is_err() && u.on("pgm"));
        // Un ordinateur qui n'est pas un poste prépare, il ne met pas à l'antenne.
        h.insert("x-strata-station-outputs", "".parse().unwrap());
        let u = User::from_headers(&h).unwrap();
        assert!(u.need(RUN).is_ok() && !u.on("pgm"));
        h.insert("x-strata-station-outputs", "clean,pgm".parse().unwrap());
        let u = User::from_headers(&h).unwrap();
        // Le programme d'un autre studio n'est pas le sien.
        assert!(u.on("pgm") && !u.on("s-1.pgm"));
        assert_eq!(decode("100%é%"), "100%é%");
    }
    /// Les droits vérifiés ici sont ceux de la fiche, ni plus ni moins.
    #[test]
    fn the_rights_of_the_manifest() {
        let ids: Vec<&str> = include_str!("../strata-app.toml")
            .split("[[rights]]")
            .skip(1)
            .filter_map(|b| b.split("id = \"").nth(1)?.split('"').next())
            .filter(|id| *id != "studio.access")
            .collect();
        assert_eq!(ids, RIGHTS);
    }
}
