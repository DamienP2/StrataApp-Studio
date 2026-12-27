# Strata Studio

La réalisation automatique d'une émission de plateau : Studio écoute les micros et choisit la caméra. Un plugin du Core.

- **Le parcours du journaliste** (la page d'accueil, pensée pour une tablette) : choisir l'émission, dire qui est là,
  essayer chacun, tourner. « On la refait » retrouve la question à reprendre et retire l'essai raté ; « Bon moment »
  garde un extrait vertical. À la fin, on relit, on valide : l'émission montée et ses extraits sont fabriqués.
  « Tourner maintenant » part sans rien préparer, avec le plateau tel qu'il était la dernière fois. Le jour et les
  invités prévus viennent de Newsroom, s'il est là.
- **L'écran du plateau** : une adresse publique (`/e/<code>`, dans Réglages) : le décompte, le temps restant, les consignes.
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

Les caméras, les micros, Graphics et les sorties se relient dans le Routage du Core. Le programme est au format de la
première caméra. Les vidéos sont encodées avec un profil du Core.

## Développement

```
cd web && npm ci && npm run build && cd ..
cargo run            # http://127.0.0.1:8116, avec STRATA_STUDIO_DEV=1 sans Core
```
