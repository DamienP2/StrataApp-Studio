# Strata Studio

La réalisation automatique d'un plateau. Plugin du Core (contrat : `StrataCore/docs/APPLIS.md`).
Rust (axum) + React (`web/`, @strata/ui). Textes et commits en français.

- `src/director.rs` : les règles de réalisation, sans horloge ni entrées : tout s'y essaie.
- `src/voice.rs` : qui parle (par rapport au bruit et aux autres micros), et le mélange automatique.
- `src/engine.rs` : le fil qui écoute et décide ; `App::air` est ce que montre la page.
- `src/mix.rs` : le programme (`studio/pgm`, `studio/clean` ; `studio/<id>.pgm` pour les autres studios), en temps réel, 120 ms après les sources. Rien de lent ici.
- `src/key.rs` : l'incrustation de Graphics (remplissage prémultiplié et transparence, v210).
- `src/rec.rs` : un ffmpeg par fichier, nourri depuis MXL. Une image manquante est répétée et comptée : la durée est
  toujours juste. `src/spool.rs` : ce que l'encodeur n'a pas encore pris attend en mémoire, puis sur le disque s'il suit. `src/load.rs` : les cœurs libres avant le tournage, dont dépend la vitesse des encodeurs.
  `src/gpu.rs` : la carte graphique, demandée au Core ; sans elle, le processeur, d'autant plus vite qu'il y a de fichiers.
- `src/takes.rs` : lancer, terminer, les fichiers ; `src/dress.rs` : les noms dans Graphics, au nom de qui a lancé.
- `src/dests.rs` : les sorties données par le Core ; les diffusions ne partent que pendant le tournage.
- `src/hub.rs` : les studios réglés dans le Core, un moteur (`App`) par studio ; `/s/<studio>/…` dit lequel.
- `src/power.rs` : allumer, éteindre, l'extinction seule. Au repos, rien n'est commandé.
- `src/gear/` : vMix, ATEM, HyperDeck (et son FTP), les voies de Strata Air (`air.rs`), les écrans sur le réseau (`panel.rs`), les lumières (grandMA3 et CueCore dans `lights.rs`, un node DMX piloté en direct dans `dmx.rs`) ; `src/lead.rs` : qui réalise, l'automatique ou
  quelqu'un sur le mélangeur ; `src/rig.rs` : le studio tel que le Core le règle.
- `src/insert.rs` : les autres sources et les médias à l'antenne (ouverts d'avance, pour partir aussitôt) ; `src/walls.rs` : ceux des
  écrans du plateau ; `src/media.rs`, `src/mam.rs` : d'où ils viennent (page, serveurs, MOS du Core) ; `src/calls.rs` : les invités de Call.
- `src/player.rs` : les players du studio ; `src/trial.rs` : les boutons « Tester » de sa page dans le Core.
- `src/brain.rs` : le modèle de langage du Core et les connecteurs MCP (questions, chapitres) ; `src/mcp.rs` : le studio lu par un
  assistant (`/<studio>/mcp`, lecture seule).
- `src/finish.rs`, `src/project.rs` : le MP3, le projet de montage ; `takes::depot` : où tout part.
- Verrous : ne jamais appeler `power::view`, `calls::view`… en tenant `guide`, `air` ou `power` : ils les prennent aussi.
- `src/ptz.rs`, `src/sony.rs` : les caméras Sony (VISCA over IP, et leur page) ; `src/deck.rs` : les Stream Deck réseau (port 5343).
- `src/retour.rs` : l'écran de retour en vidéo, dessiné avec `src/paint.rs` ; `web/src/Screens.tsx` est le même en page.
- `src/user.rs` : un droit par geste, les mêmes que dans `strata-app.toml` (un essai compare).
- `web/src/plateau/` : le plateau en 3D, copie de `web/src/settings/studios/plateau/` du Core (à changer là-bas d'abord) ;
  `web/src/Room.tsx` le remplit.
- `web/src/main.tsx` choisit la page par l'adresse (`/<studio>/control`, `/regie`, `/retour`). `touch/` : le contrôle (`Control.tsx` enchaîne les pages ; `begin`,
  `image`, `videos`, `dress`, `shoot` les dessinent, avec `kit.tsx`). Rien n'y est choisi d'avance (`nil`, `useChoice`) et
  rien n'avance seul : « Continuer » attend une réponse. `Desk.tsx` : la régie, avec les styles de @strata/ui (`Regie.tsx`, une
  seule page, ses fenêtres dans `Dialogs.tsx` ; `Takes`, `Setup`). Les images y restent entières, sans coins arrondis.

## Essais

- `cargo fmt --check`, `cargo clippy --release --all-targets -- -D warnings`, `cargo test --release` (ffmpeg requis).
- Web : `cd web && npm run build`.
- Release : Actions › Release (`workflow_dispatch`, `inputs[version]`).
