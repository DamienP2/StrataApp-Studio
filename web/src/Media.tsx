// Les médias : leurs genres, où on les prend (l'émission, le MAM, un serveur), et où on les envoie : l'antenne ou un
// écran du plateau.
import { useEffect, useRef, useState, type ReactNode } from 'react';
import { ChevronLeft, Database, Film, Folder, ImageIcon, MicOff, Music, Play, Repeat, Search, Server, Square, Volume1, VolumeX, X } from 'lucide-react';
import { api, here, report, said } from './api';
import type { Jingle, Kind, Right, Show, State } from './types';
import { short2 } from './bits';
import { now } from './util';

export const KIND: Record<Kind, { name: string; does: string; icon: typeof MicOff }> = {
  jingle: { name: 'Jingle', does: 'Micros coupés', icon: MicOff },
  in: { name: 'In', does: 'Micros coupés, son du sujet', icon: MicOff },
  off: { name: 'Off', does: 'Micros ouverts, son baissé', icon: Volume1 },
  back: { name: 'Fond', does: 'Sans son', icon: Repeat },
  image: { name: 'Image', does: 'Sans son', icon: ImageIcon },
};
/** Les genres qu'un média peut prendre. */
export const kinds = (m: { video: boolean; still: boolean }): Kind[] => (m.still ? ['image'] : m.video ? ['jingle', 'in', 'off', 'back'] : ['jingle', 'in', 'off']);

export type Place = 'show' | 'mam' | 'files';
export interface Item { id: string; name: string; ms: number; video: boolean; still: boolean; kind: Kind; thumb: string | null; from?: { mam?: string; server?: string; dir?: string; name?: string } }

const SOUND = /\.(wav|mp3|m4a|aac|flac|ogg|opus|aiff?)$/i;
const PICTURE = /\.(jpe?g|png|tiff?|bmp|webp)$/i;
const thumbOf = (j: Jingle) => (j.video ? here(`/api/media/${j.id}/thumb`) : null);
export const itemOf = (j: Jingle): Item => ({ ...j, thumb: thumbOf(j) });

interface Seen { items: Item[]; dirs: string[]; wait: boolean; error: string }
export interface At { server: string; dir: string }

/** Ce que contient un endroit. */
export function useItems(s: Show, place: Place, q: string, at: At): Seen {
  const [got, set] = useState<Seen & { key: string }>({ key: '', items: [], dirs: [], wait: true, error: '' });
  const key = JSON.stringify([place, place === 'mam' ? q : '', at]);
  useEffect(() => {
    if (place === 'show' || (place === 'files' && !at.server)) return;
    let on = true;
    const put = (b: Partial<Seen>) => on && set({ key, items: [], dirs: [], wait: false, error: '', ...b });
    const fail = (e: Error) => put({ error: said(e.message) });
    const t = setTimeout(() => {
      if (place === 'mam')
        void api<{ list: { id: string; name: string; group: string; ms: number; picture: boolean }[] }>('GET', `/api/mam?q=${encodeURIComponent(q)}`).then((r) => put({ items: r.list.map((o) => ({ id: `mam ${o.id}`, name: o.name, ms: o.ms, video: true, still: false, kind: 'in', thumb: o.picture ? here(`/api/mam/${encodeURIComponent(o.id)}/thumb`) : null, from: { mam: o.id } })) }), fail);
      else
        void api<{ entries: { name: string; dir: boolean }[] }>('GET', `/api/files/${encodeURIComponent(at.server)}?dir=${encodeURIComponent(at.dir)}`).then((r) => {
          const file = (n: string): Item => { const still = PICTURE.test(n); const video = still || !SOUND.test(n); return { id: `file ${at.server} ${at.dir} ${n}`, name: n, ms: 0, video, still, kind: still ? 'image' : video ? 'in' : 'jingle', thumb: null, from: { server: at.server, dir: at.dir, name: n } }; };
          put({ dirs: r.entries.filter((e) => e.dir).map((e) => e.name), items: r.entries.filter((e) => !e.dir).map((e) => file(e.name)) });
        }, fail);
    }, place === 'mam' && q ? 250 : 0);
    return () => ((on = false), clearTimeout(t));
  }, [key]);
  if (place === 'show') return { items: s.jingles.map(itemOf), dirs: [], wait: false, error: '' };
  return got.key === key ? got : { items: [], dirs: [], wait: place === 'mam' || !!at.server, error: '' };
}

/** Les médias d'un endroit, en vignettes ; `now1` : ce qui passe, et ce qu'il en reste. */
export function Browse({ s, places, on, pick, live, end }: { s: Show; places: Place[]; on: string; pick: (i: Item) => void; live?: (i: Item) => string; end?: ReactNode }) {
  const [place, setPlace] = useState<Place>(places[0]);
  const [q, setQ] = useState('');
  const [find, setFind] = useState(false);
  const [at, setAt] = useState<At>({ server: '', dir: '' });
  const [servers, setServers] = useState<{ id: string; name: string }[] | null>(null);
  const seen = useItems(s, place, q.trim(), at);
  useEffect(() => {
    if (place !== 'files' || servers) return;
    void api<{ servers: { id: string; name: string }[] }>('GET', '/api/files').then((r) => (setServers(r.servers), r.servers.length === 1 && setAt({ server: r.servers[0].id, dir: '' })), (e) => (setServers([]), report(e)));
  }, [place]);
  const has = (n: string) => n.toLowerCase().includes(q.trim().toLowerCase());
  const TAB: Record<Place, [string, ReactNode]> = { show: ['Émission', <Film key="s" size={15} />], mam: ['MAM', <Database key="m" size={15} />], files: ['Serveurs', <Server key="f" size={15} />] };
  const root = place === 'files' && !at.server;
  const items = root ? [] : seen.items.filter((i) => place === 'mam' || has(i.name));
  const dirs = root ? (servers ?? []).map((x) => [x.name, { server: x.id, dir: '' }] as const) : seen.dirs.map((d) => [d, { server: at.server, dir: at.dir ? `${at.dir}/${d}` : d }] as const);
  const up = () => setAt(at.dir ? { ...at, dir: at.dir.split('/').slice(0, -1).join('/') } : { server: '', dir: '' });
  const none = seen.error || (root ? (servers?.length === 0 ? 'Aucun serveur ouvert à Studio, dans ses réglages, onglet Fichiers' : '') : seen.wait ? 'Lecture…' : !items.length && !dirs.length ? (q ? 'Rien à ce nom' : place === 'show' ? 'Aucun média dans l’émission' : place === 'mam' ? 'Aucune vidéo dans le MAM' : 'Dossier vide') : '');
  return (
    <>
      <div className="msr">
        {places.length > 1 && places.map((k) => <button key={k} type="button" className={place === k ? 'on' : ''} aria-pressed={place === k} onClick={() => (setPlace(k), setQ(''))}>{TAB[k][1]}{TAB[k][0]}</button>)}
        <span className="sp" />
        {find ? <label className="mq"><Search size={15} /><input autoFocus value={q} placeholder="Chercher" onChange={(e) => setQ(e.target.value)} /><button type="button" aria-label="Fermer la recherche" onClick={() => (setFind(false), setQ(''))}><X size={14} /></button></label> : <button type="button" className="mi" aria-label="Chercher" title="Chercher" onClick={() => setFind(true)}><Search size={16} /></button>}
        {end}
      </div>
      <div className="mgr">
        {place === 'files' && at.server && (at.dir || (servers?.length ?? 0) > 1) && <button type="button" className="mdr up" onClick={up}><ChevronLeft size={17} /><b>{at.dir.split('/').pop() || servers?.find((x) => x.id === at.server)?.name}</b></button>}
        {place === 'files' && dirs.filter(([n]) => has(n)).map(([n, to]) => <button key={n} type="button" className="mdr" onClick={() => (setAt(to), setQ(''))}>{root ? <Server size={17} /> : <Folder size={17} />}<b>{n}</b></button>)}
        {items.map((i) => { const t = live?.(i); return <button key={i.id} type="button" className={i.id === on ? 'on' : ''} title={i.name} onClick={() => pick(i)}><span>{i.thumb ? <img src={i.thumb} alt="" loading="lazy" /> : i.still ? <ImageIcon size={26} /> : i.video ? <Film size={26} /> : <Music size={26} />}{(place === 'show' || i.still) && <em>{KIND[i.kind].name}</em>}{t ? <time className="run">{t}</time> : i.ms > 0 && <time>{short2(i.ms)}</time>}</span><b>{i.name}</b></button>; })}
        {none && <p>{none}</p>}
      </div>
    </>
  );
}

/** Un média d'ailleurs, copié dans l'émission ; rend son identifiant. */
export const take = (s: Show, i: Item, kind: Kind) => (i.from ? api<{ id: string }>('POST', `/api/shows/${s.id}/media`, { ...i.from, kind }).then((r) => r.id) : Promise.resolve(i.id));

/** Ce qui passe sur une destination, et ce qu'il en reste (une boucle, une image : rien). */
export const playing = (w: State, to: string) => {
  const p = to === 'air' ? w.insert.jingle : w.walls.find((x) => x.id === to)?.on;
  return p && !p.rest ? p : null;
};
export const remains = (p: { at: number; ms: number; still: boolean; repeat: boolean }) => (p.still ? 'En place' : p.repeat ? 'En boucle' : short2(Math.min(p.ms, p.at + p.ms - now())));
export const launch = (to: string, id: string, repeat: boolean) => api('POST', to === 'air' ? '/api/jingle' : `/api/walls/${to}`, { id, repeat });
export const right = (to: string): Right => (to === 'air' ? 'studio.jingle' : 'studio.screens');

/** Une horloge pour ce qui passe. */
export function useBeat(on: boolean) {
  const [, tick] = useState(0);
  useEffect(() => {
    if (!on) return;
    const t = setInterval(() => tick((n) => n + 1), 200);
    return () => clearInterval(t);
  }, [on]);
}

/** Le panneau du tournage : à quoi, puis quoi, puis comment. */
export function MediaPanel({ w, s, can, airs, to, setTo, close }: { w: State; s: Show; can: (r: Right) => boolean; airs: boolean; to: string; setTo: (k: string) => void; close: () => void }) {
  const [on, setOn] = useState<Item | null>(() => { const j = s.jingles.find((x) => x.kind !== 'back' && (to === 'air' || x.video)); return j ? itemOf(j) : null; });
  const [loop, setLoop] = useState(false);
  const [kind, setKind] = useState<Kind>(on?.kind ?? 'in');
  const [busy, setBusy] = useState(false);
  /** Ce qu'on vient de copier : relancé, il ne se copie pas deux fois. */
  const had = useRef(new Map<string, string>());
  const pick = (i: Item) => (setOn(i), setKind(i.kind), setLoop(i.kind === 'back'));
  const run = playing(w, to);
  useBeat(!!run);
  const screen = w.walls.find((x) => x.id === to);
  const may = airs && can(right(to));
  // Retiré entre-temps.
  const item = on && (on.from || s.jingles.some((j) => j.id === on.id)) ? on : null;
  const fits = item && (to === 'air' || item.video);
  const how = item && KIND[kind];
  const I = to !== 'air' && !item?.video ? VolumeX : (how?.icon ?? MicOff);
  const go = async () => {
    if (!item) return;
    setBusy(true);
    try {
      const key = `${item.id} ${kind}`;
      const old = had.current.get(key);
      const id = old && s.jingles.some((j) => j.id === old) ? old : await take(s, item, kind);
      if (item.from) had.current.set(key, id);
      await launch(to, id, loop && !item.still);
      if (item.from) setOn({ ...item, id, from: undefined, kind, thumb: item.video ? here(`/api/media/${id}/thumb`) : null });
    } catch (e) {
      report(e);
    }
    setBusy(false);
  };
  const set = (k: Kind) => (setKind(k), setLoop(k === 'back'));
  return (
    <aside className="med">
      <header>
        <div className="dst">{[{ id: 'air', name: 'Antenne' }, ...w.walls].map((x) => <button key={x.id} type="button" className={to === x.id ? 'on' : ''} aria-pressed={to === x.id} onClick={() => setTo(x.id)}>{x.id === 'air' && <i />}<span>{x.name}</span></button>)}</div>
        <button type="button" className="ic" aria-label="Fermer" onClick={close}><X size={18} /></button>
      </header>
      <Browse s={s} places={can('studio.jingles') ? ['show', 'mam', 'files'] : ['show']} on={item?.id ?? ''} pick={pick} live={(i) => (run?.id === i.id ? remains(run) : '')} />
      <footer>
        <div className="mop">
          {item?.from && !item.still && item.video ? <div className="lp">{(['in', 'off', 'back'] as Kind[]).map((k) => <button key={k} type="button" className={kind === k ? 'on' : ''} title={KIND[k].does} onClick={() => set(k)}>{KIND[k].name}</button>)}</div> : <span>{how && <><I size={15} />{fits ? how.does : 'Un son seul ne va qu’à l’antenne'}</>}</span>}
          {item && !item.still && <div className="lp"><button type="button" className={loop ? '' : 'on'} onClick={() => setLoop(false)}>Une fois</button><button type="button" className={loop ? 'on' : ''} onClick={() => setLoop(true)}><Repeat size={14} />En boucle</button></div>}
        </div>
        <div className="mgo">
          <button type="button" className="bt soft" disabled={!may || !run} onClick={() => void launch(to, '', false).catch(report)}>{to === 'air' ? <><Square size={13} fill="currentColor" />Arrêter</> : 'Revenir au fond'}</button>
          <button type="button" className={`bt ${to === 'air' ? 'rouge' : 'main'}`} disabled={!may || !fits || busy} title={may ? undefined : 'Pas permis ici'} onClick={() => void go()}><Play size={16} fill="currentColor" /><span>{busy && item?.from ? 'Copie en cours' : to === 'air' ? 'Lancer à l’antenne' : `Envoyer sur ${screen?.name ?? ''}`}</span></button>
        </div>
      </footer>
    </aside>
  );
}
