# Strata Studio

La réalisation automatique d'une émission de plateau : Studio écoute les micros et choisit la caméra. Un plugin du Core.

- **Allumer, éteindre** : un studio au repos ne commande rien. Allumé, il met les lumières, réveille les caméras, charge
  la configuration du mélangeur, ouvre les micros, vérifie la place ; la liste dit ce qui ne répond pas, et on peut
  continuer sans. Éteint, tout revient à son état de base. Il s'éteint seul après un temps sans préparation ni tournage.
- **Le mélangeur** (vMix, ATEM) : les coupes automatiques se font dessus. Une coupe faite dessus à la main donne la main à
  la réalisation, jusqu'à « Reprendre en automatique ». Sans mélangeur, Studio fabrique lui-même le PGM et le CLEAN.
- **Le parcours du journaliste** (pensé pour une tablette, `/studio/<nom du studio>`), en six étapes : l'émission (prévue
  dans Newsroom, déjà préparée, vide, ou « Tourner maintenant » sans rien régler) ; son nom, le nombre de personnes, sa
  durée si elle en a une, ses autres sources ; la place de chacun ; la caméra de chacun, qui en fait le gros plan, cadrée
  à la main ou par la caméra elle-même (cadrage automatique des Sony) ; l'essai de chacun ; le tournage.
  « On la refait » retrouve la question à reprendre et retire l'essai raté ; « Bon moment » garde un extrait vertical.
  À la fin, on relit, on valide : l'émission montée et ses extraits sont fabriqués.
- **L'écran de contrôle** : pendant les essais, la caméra de la personne essayée et la consigne ; pendant le tournage, le
  programme plein écran, le temps écoulé et le temps restant. Chaque studio a la sienne, une adresse publique
  (`/ecran/<nom>-<code>`, qui se change dans le Core) ou une sortie du serveur (SDI, NDI, 2110).
- **Pendant le tournage** : les autres sources de l'émission (un ordinateur, un lecteur) en grand ou à côté de la personne, les médias (voir plus bas), les invités de Call à faire entrer ou sortir, l'ambiance de lumière.
- **Le Stream Deck** du studio, branché sur le réseau : allumer, essayer, commencer, choisir une caméra, refaire, terminer.
- **Le plateau en 3D** : la table, les personnes à leur place, les caméras, les projecteurs dans l'ambiance du moment et ce
  que montrent les écrans, en direct. Le décor (un fichier GLB) et les emplacements se règlent dans le Core, onglet Plateau
  du studio. L'écran de contrôle sorti en SDI, NDI ou 2110 reste sans 3D.
- **Les médias** : vidéos, sons et images de l'émission, envoyés de l'ordinateur, pris dans le MAM ou sur un serveur du Core
  (copiés dans l'émission). Jingle et In coupent les micros, Off les laisse ouverts et baisse le son, Fond et Image n'ont
  pas de son. Ils se lancent à l'antenne ou sur un écran du plateau, une fois ou en boucle ; un écran du plateau est une
  sortie du studio, reliée dans le Routage, et revient seul à son fond.
- **Préparer** : qui est à table, sa caméra, son micro ; les invités à distance ; ce qui s'enregistre, se diffuse, et
  l'habillage. Une liste vérifie tout, et un essai fait parler chacun à son tour. Une émission se reprend d'une fois
  sur l'autre.
- **Direct** : l'antenne, le plan suivant et sa raison, les caméras, qui parle, les décisions. Automatique (rythme posé,
  normal ou vif) ou manuel ; un clic sur une caméra, une touche 1 à 9 ou Espace prend la main sur un plan, et
  l'automatique reprend.
- **Enregistrements** : PGM, CLEAN, chaque caméra, chaque micro, une version verticale, une version MP3, et un projet de
  montage pour Premiere et DaVinci où les coupes sont déjà faites. Les HyperDeck et l'enregistrement du mélangeur partent
  en même temps ; les fichiers des HyperDeck sont copiés ensuite. Tous les
  fichiers commencent et finissent à la même image : ils se superposent au montage. Lire, télécharger, envoyer vers un
  serveur du Core.
- **Habillage** : l'image de Graphics par-dessus le programme, et le nom de chacun la première fois qu'il est seul à
  l'image.

Les studios se règlent dans les réglages du plugin (Réglages › Strata Studio) : leur nom, leur numéro, leurs caméras (chacune dit si elle est fixe ou motorisée)
(Sony FR7, BRC-AM7), leur mélangeur, leurs enregistreurs, leurs lumières, ce qui les commande, leur écran de contrôle, et
ce qui se passe à l'allumage et à la fin. Chacun a ses émissions, ses enregistrements et son bloc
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
