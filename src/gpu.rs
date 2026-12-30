//! La carte graphique, demandée au Core pour encoder un fichier en direct (`/api/hardware/gpus/leases`). Sans carte, ou si
//! elle ne sait pas, le processeur.
use std::{
    collections::HashMap,
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

use serde_json::{json, Value};

use crate::App;

const LEASES: &str = "/api/hardware/gpus/leases";

/// Une carte prêtée ; rendue quand ceci est lâché.
pub struct Lease {
    pub card: u64,
    over: Arc<AtomicBool>,
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.over.store(true, Ordering::SeqCst);
    }
}

/// Cette carte encode-t-elle vraiment, avec ce ffmpeg ? Essayé une fois.
fn works(card: u64) -> bool {
    static KNOWN: Mutex<Option<HashMap<u64, bool>>> = Mutex::new(None);
    let mut k = KNOWN.lock().unwrap();
    *k.get_or_insert_default().entry(card).or_insert_with(|| {
        let mut c = Command::new("ffmpeg");
        c.args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "color=s=1920x1080:r=25"]);
        c.args(["-frames:v", "5", "-pix_fmt", "yuv420p", "-c:v", "h264_nvenc", "-gpu", &card.to_string()]);
        c.env("CUDA_DEVICE_ORDER", "PCI_BUS_ID").args(["-f", "null", "-"]);
        let ok = c.stdin(Stdio::null()).output().is_ok_and(|o| o.status.success());
        tracing::info!("GPU {card}: {}", if ok { "records" } else { "cannot encode here, the processors will" });
        ok
    })
}

fn card(v: &Value) -> Option<u64> {
    let g = &v["gpu"];
    (v["state"] == "running" && g["api"] == "nvenc").then(|| g["index"].as_u64().unwrap_or(0))
}

/// Une carte pour encoder ce fichier en H.264, tout de suite ; None : le processeur.
pub fn ask(app: &Arc<App>, name: &str) -> Option<Lease> {
    let body = json!({ "name": format!("Studio · {name}"), "task": "Enregistrement → H.264", "work": "encode",
        "codec": "h264", "api": "nvenc", "realtime": true, "pids": [] });
    let r = app.core.post(LEASES, &body).ok()?;
    let id = r["id"].as_str().filter(|i| !i.is_empty())?.to_string();
    let over = Arc::new(AtomicBool::new(false));
    let lease = card(&r).map(|card| Lease { card, over: over.clone() }).filter(|l| works(l.card));
    if lease.is_none() {
        over.store(true, Ordering::SeqCst);
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let path = format!("{LEASES}/{id}");
        let mut n = 0u32;
        while !over.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(250));
            n += 1;
            if n.is_multiple_of(8) {
                let _ = app.core.post(&path, &json!({}));
            }
        }
        let _ = app.core.delete(&path);
    });
    lease
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_core_lends() {
        assert_eq!(card(&json!({ "state": "running", "gpu": { "api": "nvenc", "index": 1 } })), Some(1));
        assert_eq!(card(&json!({ "state": "running", "gpu": null })), None);
        assert_eq!(
            card(&json!({ "state": "running", "gpu": { "api": "vaapi", "node": "/dev/dri/renderD128" } })),
            None
        );
    }
}
