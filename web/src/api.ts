// Le client de l'API : JSON, erreurs en français. Le Core relaie Studio et ajoute l'identité ; une session
// expirée (401) recharge la page, que le Core envoie à la connexion.
import { toast } from '@strata/ui';
import type { Me, State } from './types';
import { setClock } from './util';

/** Le studio de la page : celui de son adresse (`/<studio>/control`, `/regie`, `/retour`), sinon celui que donne le serveur (son poste). */
const named = location.pathname.match(/^\/([\w-]+)\/(?:control|regie|retour)\/?$/)?.[1];
let room = named ? `~${named}` : (location.pathname.match(/^\/s\/([\w-]+)\/?/)?.[1] ?? '');
export const setRoom = (id: string) => void (room ||= id);
/** La régie ouverte sans son nom (depuis le cockpit) le prend dans son adresse. */
export const nameRoom = (me: Me) => {
  const slug = me.studios.find((s) => s.id === me.studio)?.slug;
  if (slug && !named) history.replaceState(null, '', `/${slug}/regie${location.hash}`);
};
/** L'adresse d'une demande, dans ce studio. */
export const here = (path: string) => (room ? `/s/${room}${path}` : path);

/** Pourquoi la page n'a rien à montrer. */
export const whyNot = (said: string) => (/does not belong/.test(said) ? 'Ce poste n’est pas rangé dans ce studio' : /there is no studio/.test(said) ? 'Ce studio n’existe plus' : 'Studio ne répond pas');

export async function api<T = unknown>(method: string, path: string, body?: unknown, signal?: AbortSignal): Promise<T> {
  let res: Response;
  try {
    res = await fetch(here(path), { method, signal, credentials: 'same-origin', headers: body === undefined ? {} : { 'Content-Type': 'application/json' }, body: body === undefined ? undefined : JSON.stringify(body) });
  } catch {
    throw new Error('the server does not answer');
  }
  if (res.status === 401) location.reload();
  const text = await res.text();
  if (!res.ok) throw new Error(text || res.statusText);
  return (text ? JSON.parse(text) : undefined) as T;
}

/** Attend chaque changement ; rend de quoi arrêter. */
export function follow(on: (s: State) => void, up: (ok: boolean) => void, desk = false): () => void {
  const stop = new AbortController();
  let v = '';
  const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
  void (async () => {
    while (!stop.signal.aborted) {
      const cut = new AbortController();
      const end = () => cut.abort();
      const late = setTimeout(end, 30000);
      stop.signal.addEventListener('abort', end);
      try {
        const r = await api<{ v: string; now: number; state: State | null }>('GET', `/api/state?v=${v}${desk ? '&desk=true' : ''}`, undefined, cut.signal);
        if (stop.signal.aborted) return;
        v = r.v;
        setClock(r.now, r.state?.zone);
        if (r.state) on(r.state);
        up(true);
      } catch {
        if (stop.signal.aborted) return;
        up(false);
        await wait(1500);
      } finally {
        clearTimeout(late);
        stop.signal.removeEventListener('abort', end);
      }
    }
  })();
  return () => stop.abort();
}

/** Envoie un fichier tel quel ; `on` : où il en est, en pour cent. */
export const upload = (path: string, f: File, on: (n: number) => void) =>
  new Promise<void>((ok, no) => {
    const x = new XMLHttpRequest();
    x.open('POST', here(path));
    x.upload.onprogress = (e) => e.lengthComputable && on(Math.round((e.loaded / e.total) * 100));
    x.onload = () => (x.status < 300 ? ok() : no(new Error(x.responseText || String(x.status))));
    x.onerror = () => no(new Error('the server does not answer'));
    x.send(f);
  });

const FR: Record<string, string> = {
  'the server does not answer': 'Le serveur ne répond pas',
  'you are not allowed to do this': 'Pas permis',
  'this station is not on air': 'Ce poste n’a pas la main sur l’antenne',
  'a name is needed': 'Nom à donner',
  'this is no longer here': 'Supprimé entre-temps',
  'this is too many': 'Trop nombreux',
  'this setting is not valid': 'Réglage refusé',
  'not while it is running': 'Impossible pendant le tournage',
  'this is turned off in the settings of the studio': 'Désactivé dans les réglages du studio',
  'it is already working': 'L’IA y travaille déjà',
  'the picture of this player does not reach the studio': 'L’image de ce player n’arrive pas au studio',
  'this camera does not answer': 'La caméra ne répond pas',
  'there is no studio': 'Ce studio n’est plus dans le Core',
  'this camera has no picture': 'Cette caméra n’a pas d’image',
  'no show is open': 'Aucune émission ouverte',
  'no camera has a picture': 'Aucune caméra n’a d’image',
  'it is already running': 'Le tournage est déjà lancé',
  'nothing is running': 'Aucun tournage en cours',
  'the storage is full': 'Disque plein : rien ne peut s’enregistrer',
  'no encoding profile of the Core fits': 'Aucun profil d’encodage du Core ne convient',
  'this is still being recorded': 'Encore en cours d’enregistrement',
  'the folder is not valid': 'Dossier refusé',
  'this server is not here': 'Ce serveur n’est plus dans le Core',
  'no network output is linked': 'Aucune sortie réseau reliée au programme dans le Routage',
  'nothing is being recorded': 'Rien n’est enregistré',
  'it is already being done again': 'La reprise est déjà lancée',
  'nobody has spoken yet': 'Personne n’a encore parlé',
  'no call channel is free': 'Aucun canal de Call libre : à relier à Studio dans le Routage',
  'the recording is not closed yet': 'L’enregistrement se ferme, encore un instant',
  'the recording cannot be read': 'L’enregistrement ne se lit pas',
  'the show is already being made': 'L’émission est en cours de fabrication',
  'nothing is left of the show': 'Il ne reste rien de l’émission : remettez un passage',
  'the film could not be made': 'La fabrication a échoué',
  'this is not a PNG or a JPEG picture': 'Choisissez une image PNG ou JPEG',
  'this source is not in the show': 'Cette source n’est pas dans l’émission',
  'this source has no picture': 'Cette source n’a pas d’image',
  'no lights are set': 'Aucune ambiance réglée dans ce studio',
  'a media lasts ten minutes at most': 'Dix minutes au plus pour un média',
  'this is not a video, a sound or a picture': 'Choisissez une vidéo, un son ou une image',
  'this media has no picture': 'Un son seul ne va qu’à l’antenne',
  'this media has no file': 'Ce média n’a pas de fichier',
  'the plugin of this media does not answer': 'L’application qui garde ce média ne répond pas',
  'the MOS of the Core is off': 'Le MOS du Core est éteint',
  'this screen does not exist': 'Cet écran n’existe plus',
  'the file is empty': 'Fichier vide',
  'the file did not arrive whole': 'Le fichier n’est pas arrivé en entier',
  'the copy takes too long': 'La copie est trop longue',
  'the copy failed': 'La copie a échoué',
  'this file is too big': 'Fichier trop gros',
  'this station does not belong to this studio': 'Ce poste n’est pas celui de ce studio',
  'this channel of Air is not connected to the studio': 'Cette voie d’Air n’est pas reliée à Studio dans le Routage',
  'the disk is full': 'Disque plein',
  'the server is busy': 'Le serveur est très chargé',
  'this player does not answer': 'Ce lecteur ne répond pas',
  'this player is recording': 'Ce lecteur enregistre',
  'this video is not on the player yet': 'La vidéo n’est pas encore arrivée sur ce lecteur',
  stopped: 'Studio s’est arrêté pendant la fabrication',
  'the settings cannot be written': 'Réglages non enregistrés',
};
export const said = (m: string) => FR[m] ?? m.replace(/^.*(missing right|not allowed|forbidden|administrators).*$/i, 'Pas permis');
export const report = (e: unknown) => void toast(said((e as Error)?.message ?? String(e)), 'error');
