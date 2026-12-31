# Strata Studio

La réalisation automatique d'une émission de plateau : Studio écoute les micros et choisit la caméra. Un plugin du Core.

- **Allumer, éteindre** : un studio au repos ne commande rien. Allumé, il met les lumières, réveille les caméras, charge
  la configuration du mélangeur, ouvre les micros, vérifie la place ; la liste dit ce qui ne répond pas, et on peut
  continuer sans. Éteint, tout revient à son état de base. Il s'éteint seul après un temps sans préparation ni tournage.
- **Le mélangeur** (vMix, ATEM) : les coupes automatiques se font dessus. Une coupe faite dessus à la main donne la main à
  la réalisation, jusqu'à « Reprendre en automatique ». Sans mélangeur, Studio fabrique lui-même le PGM et le CLEAN.
- **Trois pages par studio**, ouvertes sans connexion aux postes rangés dans ce studio (Core › Postes) :
  - **Le contrôle** (`/<nom du studio>/control`), pour un journaliste seul, au doigt : une page par question. Allumer et
    essayer le studio ; quelle émission (prévue dans Newsroom, habituelle, nouvelle, ou « Tourner maintenant ») ; son nom,
    son format (16:9 ou 9:16 d'abord), sa durée ; qui est là, sur place ou à distance (lien Call copié ou envoyé) ; les
    places et la lumière, projecteur par projecteur sur un node DMX ; la caméra, le cadre et le micro de chacun ;
    les vidéos, ce que montrent les écrans ; l'habillage ; les flux à enregistrer, chacun sur un ou plusieurs
    enregistreurs, et le serveur où ils partent ; la réalisation, le direct ; garder l'émission en modèle. Puis le
    décompte, l'antenne, la fin, les fichiers. Depuis « Tout est prêt », chaque réponse se change.
  - **La régie** (`/<nom du studio>/regie`) : le programme, les caméras, ce que l'IA décide et pourquoi, et tous les
    réglages de l'émission, sur une seule page, avant et pendant le tournage ; « Enregistrements » est à côté.
  - **L'écran de retour** (`/<nom du studio>/retour`) : la personne qu'on essaie et la consigne, le décompte, le programme,
    le temps restant. Il sort aussi en vidéo (SDI, NDI, 2110), ou à une adresse publique (`/<nom>/retour/<code>`, qui se
    change dans le Core).
- **Pendant le tournage** : les autres sources en grand ou à côté de la personne, les médias, les invités à distance, la
  lumière, l'habillage.
- **Après le tournage**, tout part ensemble sur un serveur du Core, dans `<émission>/<jour et heure>` : le PGM, le CLEAN,
  chaque caméra, chaque micro, le MP3 et le projet de montage (Premiere, DaVinci) qui les relie, puis ce que les HyperDeck
  ont gardé. C'est le serveur du studio, ou celui choisi pour l'émission.
- **Les retours de son** : l'oreillette de l'animateur et, pour chaque invité à distance, le programme sans sa voix. Ce
  sont des sorties du studio, à relier dans le Routage.
- **Le Stream Deck** du studio, branché sur le réseau : allumer, essayer, commencer, choisir une caméra, terminer.
- **Le plateau en 3D** : la table, les personnes à leur place, les caméras, les projecteurs dans l'ambiance du moment et ce
  que montrent les écrans, en direct. Le décor (un fichier GLB) et les emplacements se règlent dans le Core, onglet Plateau
  du studio. L'écran de retour sorti en SDI, NDI ou 2110 reste sans 3D.
- **Les médias** : vidéos, sons et images de l'émission, envoyés de l'ordinateur, pris dans le MAM ou sur un serveur du Core
  (copiés dans l'émission). Jingle et In coupent les micros, Off les laisse ouverts et baisse le son, Fond et Image n'ont
  pas de son. Ils se lancent à l'antenne ou sur un écran du plateau, une fois ou en boucle ; un écran du plateau est une
  sortie du studio, reliée dans le Routage, et revient seul à son fond.
- **Les réglages d'une émission** : qui est à table, sa caméra, son micro ; les invités à distance ; ce qui s'enregistre, se diffuse, et
  l'habillage. Une liste vérifie tout, et un essai fait parler chacun à son tour. Une émission se reprend d'une fois
  sur l'autre.
- **La réalisation** : automatique (rythme posé, normal ou vif) ou manuelle ; prendre la main sur le mélangeur ou dans la
  régie suffit, à tout moment, et l'automatique se reprend d'une touche.
- **Enregistrements** : PGM, CLEAN, chaque caméra, chaque micro, une version verticale, une version MP3, et un projet de
  montage pour Premiere et DaVinci où les coupes sont déjà faites. Les HyperDeck et l'enregistrement du mélangeur partent
  en même temps ; les fichiers des HyperDeck sont copiés ensuite. Tous les
  fichiers commencent et finissent à la même image : ils se superposent au montage. Lire, télécharger, envoyer vers un
  serveur du Core.
- **Players** : une voie de Strata Air, un HyperDeck ou un vMix, que Studio lance et arrête ; leur image arrive par une
  entrée du studio ou par le mélangeur.
- **Les écrans** du plateau et l'écran de retour branchés sur le réseau (Samsung, LG, Sony Bravia, PJLink) s'allument,
  s'éteignent et changent d'entrée avec le studio.
- **L'IA** (à activer dans le Core, onglet IA du studio) : la réalisation, la question à reprendre, et avec un modèle de
  langage les questions à préparer et les titres et chapitres. Elle se sert des connecteurs MCP choisis ; un assistant de
  l'extérieur peut lire un studio, sans rien commander, à `/<nom du studio>/mcp`.
- **Habillage** : l'image de Graphics par-dessus le programme, et le nom de chacun la première fois qu'il est seul à
  l'image.

Les studios se règlent dans les réglages du plugin (Réglages › Strata Studio), avec un onglet par famille d'équipement :
leurs caméras (fixes, ou motorisées : Sony FR7, BRC-AM7), leurs Calls, leurs canaux Graphics, leurs players, leurs
enregistreurs, leur son, leur mélangeur, leurs écrans, leurs lumières, leur stockage, leur IA, ce qui les commande, et
ce qui se passe à l'allumage et à la fin. Chaque appareil s'y essaie. Chacun a ses émissions, ses enregistrements et son bloc
dans le Routage. Une caméra motorisée se cadre au doigt pendant l'essai ; le cadre se garde avec la place. Dans la
caméra, VISCA over IP doit être allumé.

Les lumières (onglet Lumières de chaque studio) : une ambiance déjà faite dans grandMA3 onPC ou CueCore 2 et 3, ou un
node DMX que Studio pilote lui-même, en sACN ou en Art-Net, avec son plan d'adressage et ses ambiances. Un node
grandMA3 doit d'abord passer en mode grandMA2. Studio éteint n'envoie plus rien : une console reprend le plateau.

Les caméras, les micros, Graphics et les sorties se relient dans le Routage du Core. Le programme est au format de la
première caméra. Les vidéos sont encodées avec un profil du Core.

## Développement

```
cd web && npm ci && npm run build && cd ..
cargo run            # http://127.0.0.1:8116, avec STRATA_STUDIO_DEV=1 sans Core
```
