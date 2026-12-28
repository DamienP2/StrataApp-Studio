# Strata Studio

La réalisation automatique d'une émission de plateau : Studio écoute les micros et choisit la caméra. Un plugin du Core.

- **Le parcours du journaliste** (la page d'accueil, pensée pour une tablette) : choisir l'émission, dire qui est là,
  essayer chacun, tourner. « On la refait » retrouve la question à reprendre et retire l'essai raté ; « Bon moment »
  garde un extrait vertical. À la fin, on relit, on valide : l'émission montée et ses extraits sont fabriqués.
  « Tourner maintenant » part sans rien préparer, avec le plateau tel qu'il était la dernière fois. Le jour et les
  invités prévus viennent de Newsroom, s'il est là.
- **L'écran de retour** : pendant les essais, la personne et la consigne ; pendant le tournage, le programme plein écran,
  le temps écoulé et le temps restant. Une adresse publique (`/e/<code>`) ou une sortie du serveur (SDI, NDI, 2110).
- **Le Stream Deck** du studio, branché sur le réseau : essayer, commencer, choisir une caméra, refaire, terminer.
- **Préparer** : qui est à table, sa caméra, son micro ; les invités à distance ; ce qui s'enregistre, se diffuse, et
  l'habillage. Une liste vérifie tout, et un essai fait parler chacun à son tour. Une émission se reprend d'une fois
  sur l'autre.
- **Direct** : l'antenne, le plan suivant et sa raison, les caméras, qui parle, les décisions. Automatique (rythme posé,
  normal ou vif) ou manuel ; un clic sur une caméra, une touche 1 à 9 ou Espace prend la main sur un plan, et
  l'automatique reprend.
- **Enregistrements** : l'émission finie, sans habillage, chaque caméra, chaque micro, une version verticale. Tous les
  fichiers commencent et finissent à la même image : ils se superposent au montage. Lire, télécharger, envoyer vers un
  serveur du Core.
- **Habillage** : l'image de Graphics par-dessus le programme, et le nom de chacun la première fois qu'il est seul à
  l'image.

Les studios se règlent dans les réglages du plugin (Réglages › Strata Studio) : leur nom, leur numéro, leurs caméras fixes ou motorisées
(Sony FR7, BRC-AM7), ce qui les commande, leur écran de retour. Chacun a ses émissions, ses enregistrements et son bloc
dans le Routage. Une caméra motorisée se cadre au doigt pendant l'essai ; le cadre se garde avec la place. Dans la
caméra, VISCA over IP doit être allumé.

Les caméras, les micros, Graphics et les sorties se relient dans le Routage du Core. Le programme est au format de la
première caméra. Les vidéos sont encodées avec un profil du Core.

## Développement

```
cd web && npm ci && npm run build && cd ..
cargo run            # http://127.0.0.1:8116, avec STRATA_STUDIO_DEV=1 sans Core
```
