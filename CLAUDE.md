# Strata Studio

La réalisation automatique d'un plateau. Plugin du Core (contrat : `StrataCore/docs/APPLIS.md`).
Rust (axum) + React (`web/`, @strata/ui). Textes et commits en français.

- `src/director.rs` : les règles de réalisation, sans horloge ni entrées : tout s'y essaie.
- `src/voice.rs` : qui parle (par rapport au bruit et aux autres micros), et le mélange automatique.
- `src/engine.rs` : le fil qui écoute et décide ; `App::air` est ce que montre la page.
- `src/mix.rs` : le programme (`studio/pgm`, `studio/clean` ; `studio/<id>.pgm` pour les autres studios), en temps réel, 120 ms après les sources. Rien de lent ici.
- `src/key.rs` : l'incrustation de Graphics (remplissage prémultiplié et transparence, v210).
- `src/rec.rs` : un ffmpeg par fichier, nourri depuis MXL. Une image manquante est répétée et comptée : la durée est
  toujours juste. L'encodeur a une seconde de réserve.
- `src/takes.rs` : lancer, terminer, les fichiers ; `src/dress.rs` : les noms dans Graphics, au nom de qui a lancé.
- `src/dests.rs` : les sorties données par le Core ; les diffusions ne partent que pendant le tournage.
- `src/hub.rs` : les studios réglés dans le Core, un moteur (`App`) par studio ; `/s/<studio>/…` dit lequel.
- `src/ptz.rs` : les caméras Sony (VISCA over IP) ; `src/deck.rs` : les Stream Deck réseau (port 5343).
- `src/retour.rs` : l'écran de retour en vidéo, dessiné avec `src/paint.rs` ; `web/src/guide/Stage.tsx` est le même en page.
- `src/user.rs` : un droit par geste, les mêmes que dans `strata-app.toml` (un essai compare).
- `web/src` : `Direct`, `Prepare`, `Takes`, `Setup`.

## Essais

- `cargo fmt --check`, `cargo clippy --release --all-targets -- -D warnings`, `cargo test --release` (ffmpeg requis).
- Web : `cd web && npm run build`.
- Release : Actions › Release (`workflow_dispatch`, `inputs[version]`).
