// Les pages du contrôle, dans l'ordre : elles dépendent de l'émission, du matériel du studio et de ce qui est répondu.
import type { State } from '../types';
import { cameras, unnamed, type Flow } from './kit';

export const CHAPS = ['Studio', 'Émission', 'Invités', 'Image et son', 'Vidéos', 'Habillage', 'Enregistrement', 'Tournage'];
export type Stop = [id: string, chapter: number];
export const START: Flow = { at: 'emission', from: '', said: {}, edit: false, take: '', show: '' };

export function pages(w: State, f: Flow): Stop[] {
  const s = w.show;
  const l: Stop[] = [['tests', 0], ['confirmer', 0], ['emission', 1]];
  const known = f.from === 'plan';
  const ready = f.from === 'model';
  if (!known) l.push(['nom', 1]);
  // Une nouvelle émission n'existe qu'une fois nommée.
  if (!s || !f.from) return l;
  if (!ready) l.push(['format', 1]);
  if (!known && !ready) l.push(['duree', 1], ['combien', 2]);
  s.people.forEach((p, i) => (!known || unnamed(p.name)) && l.push([`qui-${i}`, 2]));
  if (s.people.length > 1 && !known && !ready) l.push(['anime', 2]);
  s.people.forEach((p, i) => p.remote && p.invite && l.push([`lien-${i}`, 2]));
  const here = s.people.some((p) => !p.remote);
  if (here) l.push(['places', 2]);
  if (w.lights?.scenes.length && !ready) l.push(['ambiance', 3]);
  s.people.forEach((p, i) => {
    if (p.remote) return;
    if (cameras(w).length) l.push([`camera-${i}`, 3]);
    if (w.inputs.some((x) => x.id === p.cam && x.moves)) l.push([`cadre-${i}`, 3]);
    l.push([`micro-${i}`, 3]);
  });
  s.people.forEach((p, i) => p.remote && l.push([`distance-${i}`, 3]));
  l.push(['prompteur', 3], ['videos', 4]);
  const clips = s.jingles.filter((j) => j.kind !== 'back');
  if (f.said.videos ?? clips.length > 0) {
    l.push(['choix', 4]);
    s.jingles.forEach((j, i) => {
      if (j.kind === 'back') return;
      l.push([`ou-${i}`, 4]);
      if (!j.still) l.push([`son-${i}`, 4]);
      l.push([`lancer-${i}`, 4]);
    });
  }
  w.walls.forEach((_, i) => l.push([`ecran-${i}`, 4]));
  const d = s.dress;
  if (!ready) l.push(['habillage', 5]);
  if (d.on) {
    if (!ready && w.inputs.filter((i) => i.kind === 'dress').length > 1) l.push(['style', 5]);
    if (!ready) l.push(['elements', 5]);
    if (d.names && d.item && !known) s.people.forEach((_, i) => l.push([`fonction-${i}`, 5]));
    if (d.title) l.push(['titres', 5]);
    if (!ready) l.push(['passage', 5]);
  }
  if (!ready) {
    l.push(['flux', 6]);
    if (s.record.includes('cams') && (w.cams ?? []).length) l.push(['iso', 6]);
    if (w.decks.length) l.push(['enregistreurs', 6]);
    l.push(['serveur', 6], ['realisation', 6], ['direct', 6]);
    if (f.said.live ?? w.outputs.some((o) => o.cast && s.send.includes(o.id))) l.push(['destinations', 6]);
    if (f.from === 'new') l.push(['modele', 6]);
  }
  return [...l, ['pret', 7]];
}

/** Ce qui se règle ensemble, depuis la page « Prêt ». */
export const CHAIN: Record<string, string[]> = {
  combien: ['qui', 'anime', 'lien', 'places'], qui: ['qui', 'anime', 'lien', 'places'], anime: ['lien', 'places'], lien: ['lien', 'places'],
  camera: ['cadre', 'micro'], cadre: ['micro'], micro: ['camera'], distance: ['distance'], videos: ['choix'], choix: ['ou'], ou: ['son', 'lancer'], son: ['lancer'], lancer: ['ou'],
  habillage: ['style', 'elements'], style: ['elements'], elements: ['fonction', 'titres', 'passage'], fonction: ['fonction', 'titres', 'passage'], titres: ['passage'],
  flux: ['iso', 'enregistreurs'], iso: ['enregistreurs'], direct: ['destinations'],
};
export const root = (id = '') => id.split('-')[0];

const TITLES: Record<string, string> = { tests: 'Essai du matériel', confirmer: 'Tout est bon ?', emission: 'Choix de l’émission', nom: 'Nom', format: 'Format', duree: 'Durée', combien: 'Nombre de personnes', qui: 'Qui est là', anime: 'Qui anime', lien: 'Invitation', places: 'Placement', ambiance: 'Lumière', camera: 'Caméra', cadre: 'Cadre', micro: 'Micro', distance: 'Liaison à distance', prompteur: 'Prompteur', videos: 'Vidéos', choix: 'Choix des vidéos', ou: 'Où la montrer', son: 'Son de la vidéo', lancer: 'Lancement de la vidéo', ecran: 'Écrans du plateau', habillage: 'Habillage', style: 'Choix de l’habillage', elements: 'Éléments de l’habillage', fonction: 'Fonctions', titres: 'Titres', passage: 'Habillage', flux: 'À enregistrer', iso: 'Caméras à part', enregistreurs: 'Enregistreurs', serveur: 'Serveur', realisation: 'Réalisation', direct: 'Direct', destinations: 'Destinations', modele: 'Émission habituelle', pret: 'Prêt à tourner' };
export const title = (id: string) => TITLES[root(id)] ?? '';
