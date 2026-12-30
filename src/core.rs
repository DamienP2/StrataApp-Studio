//! Ce que Studio demande au Core, sur la machine (`STRATA_CORE_URL`) : les sources, ses sorties, les profils, l'envoi
//! de fichiers, et Graphics, au nom d'une personne (`POST /api/apps/{id}/ask`).
use serde_json::{json, Value};
use std::time::Duration;

/// L'en-tête qui nomme l'appli auprès du Core.
const APP_HEADER: &str = "X-Strata-App";

/// L'identifiant du plugin (`STRATA_APP_ID`, donné par le Core).
pub fn app_id() -> &'static str {
    static ID: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    ID.get_or_init(|| std::env::var("STRATA_APP_ID").unwrap_or_else(|_| "studio".into()))
}

/// Une source du Core.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Source {
    pub key: String,
    pub name: String,
    pub video: Option<String>,
    pub audio: Vec<String>,
    /// Reçue, ou écrite, en ce moment (`active`…).
    pub state: String,
}

/// Un refus : le code, et ce que dit le plugin.
#[derive(Clone, Debug, PartialEq)]
pub struct No(pub u16, pub String);

pub struct Core {
    base: String,
    agent: ureq::Agent,
}

/// Un texte encodé pour une adresse.
pub fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Qui appuie : la personne et son poste.
#[derive(Clone, Debug, Default)]
pub struct Hand {
    pub user: String,
    pub station: String,
}

impl Core {
    pub fn new(base: &str) -> Core {
        // Jamais par un mandataire : tout est sur la machine.
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(8)))
            .http_status_as_error(false)
            .proxy(None)
            .build()
            .into();
        Core { base: base.trim_end_matches('/').to_string(), agent }
    }

    pub fn get(&self, path: &str) -> Result<Value, String> {
        let mut r = self
            .agent
            .get(format!("{}{path}", self.base))
            .header(APP_HEADER, app_id())
            .call()
            .map_err(|e| e.to_string())?;
        if !r.status().is_success() {
            return Err(format!("Core {path}: {}", r.status()));
        }
        r.body_mut().read_json().map_err(|e| e.to_string())
    }

    /// Une réponse lente : un dossier d'un serveur lointain.
    pub fn slow(&self, path: &str) -> Result<Value, String> {
        serde_json::from_slice(&self.raw(path, 16 << 20)?).map_err(|e| e.to_string())
    }

    /// Un fichier du Core.
    pub fn raw(&self, path: &str, most: u64) -> Result<Vec<u8>, String> {
        let r = self.agent.get(format!("{}{path}", self.base)).header(APP_HEADER, app_id());
        let r = r.config().timeout_global(Some(Duration::from_secs(60))).build().call();
        let mut r = r.map_err(|_| "the server does not answer".to_string())?;
        let b = r.body_mut().with_config().limit(most).read_to_vec().map_err(|e| e.to_string())?;
        if r.status().is_success() {
            return Ok(b);
        }
        let v: Value = serde_json::from_slice(&b).unwrap_or_default();
        Err(v["error"].as_str().map_or_else(|| r.status().to_string(), str::to_string))
    }

    pub fn sources(&self) -> Result<(Vec<Source>, Option<String>), String> {
        let v = self.get("/api/sources")?;
        let l = v["sources"].as_array().map(|l| l.iter().filter_map(source).collect()).unwrap_or_default();
        Ok((l, v["mxl"].as_str().filter(|d| !d.is_empty()).map(str::to_string)))
    }

    pub fn delete(&self, path: &str) -> Result<(), String> {
        let r = self.agent.delete(format!("{}{path}", self.base)).header(APP_HEADER, app_id()).call();
        r.map(|_| ()).map_err(|e| e.to_string())
    }

    pub fn post(&self, path: &str, body: &Value) -> Result<Value, String> {
        let mut r = self
            .agent
            .post(format!("{}{path}", self.base))
            .header(APP_HEADER, app_id())
            .send_json(body)
            .map_err(|_| "the server does not answer".to_string())?;
        let ok = r.status().is_success();
        let text = r.body_mut().read_to_string().unwrap_or_default();
        let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        if ok {
            return Ok(v);
        }
        Err(v["error"].as_str().map_or(text, str::to_string).trim().chars().take(200).collect())
    }

    pub fn runtime(&self) -> Result<Value, String> {
        self.get(&format!("/api/apps/{}/runtime", app_id()))
    }

    /// Ses sorties : celles que le Routage a données à ses canaux.
    pub fn destinations(&self) -> Result<Vec<Value>, String> {
        let v = self.get(&format!("/api/apps/{}/destinations", app_id()))?;
        Ok(v["destinations"].as_array().cloned().unwrap_or_default())
    }

    pub fn start(&self, dest: &str, flow: &str) -> Result<(), String> {
        let path = format!("/api/apps/{}/destinations/{}/start", app_id(), enc(dest));
        self.post(&path, &json!({ "source": flow })).map(|_| ())
    }

    pub fn stop(&self, dest: &str) -> Result<(), String> {
        self.post(&format!("/api/apps/{}/destinations/{}/stop", app_id(), enc(dest)), &json!({})).map(|_| ())
    }

    /// Le serveur est-il trop chargé pour lancer quelque chose de lourd ?
    pub fn busy(&self) -> bool {
        self.get("/api/guard").is_ok_and(|g| g["ok"] == false)
    }

    pub fn timezone(&self) -> Option<String> {
        self.get("/api/hardware/shared").ok()?["clock"]["timezone"].as_str().map(str::to_string)
    }

    /// Une demande à un plugin : au nom de quelqu'un, avec ses droits et son poste ; sans personne, une lecture.
    pub fn ask(
        &self,
        app: &str,
        method: &str,
        path: &str,
        body: Option<&Value>,
        by: Option<&Hand>,
    ) -> Result<Value, No> {
        let by = by.cloned().unwrap_or_default();
        let b = json!({ "method": method, "path": path, "body": body, "user": by.user, "station": by.station });
        let mut r = self
            .agent
            .post(format!("{}/api/apps/{app}/ask", self.base))
            .header(APP_HEADER, app_id())
            .send_json(&b)
            .map_err(|_| No(502, "the server does not answer".into()))?;
        let status = r.status();
        let text = r.body_mut().with_config().limit(16 << 20).read_to_string().unwrap_or_default();
        let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        if status.is_success() {
            return Ok(v);
        }
        let said = v["error"].as_str().or(v["message"].as_str()).map_or(text, str::to_string);
        Err(No(status.as_u16(), said.trim().chars().take(200).collect()))
    }

    pub fn read(&self, app: &str, path: &str) -> Result<Value, No> {
        self.ask(app, "GET", path, None, None)
    }

    /// Une image d'un plugin.
    pub fn bytes(&self, app: &str, path: &str) -> Option<Vec<u8>> {
        let r = self
            .agent
            .post(format!("{}/api/apps/{app}/ask", self.base))
            .header(APP_HEADER, app_id())
            .send_json(json!({ "method": "GET", "path": path }));
        let mut r = r.ok().filter(|r| r.status().is_success())?;
        r.body_mut().with_config().limit(4 << 20).read_to_vec().ok()
    }
}

fn source(v: &Value) -> Option<Source> {
    let s = |k: &str| v[k].as_str().filter(|s| !s.is_empty()).map(str::to_string);
    let short = |n: String| n.strip_prefix("Strata ").map(str::to_string).unwrap_or(n);
    // « Air · Player A » pour un plugin, le nom donné dans le Core pour les autres.
    let name = if s("app").is_some() { s("label").or(s("name")).map(short) } else { s("name").or(s("label")) };
    let audio = v["audio"].as_array().map(|l| l.iter().filter_map(|a| a.as_str().map(str::to_string)).collect());
    Some(Source {
        key: s("key")?,
        name: name.unwrap_or_default(),
        video: s("video"),
        audio: audio.unwrap_or_default(),
        state: s("state").unwrap_or_default(),
    })
}
