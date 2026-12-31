// Les vidéos : lesquelles, où, avec quel son, qui les lance ; puis ce que montrent les écrans du plateau.
import { useEffect, useState, type ReactNode } from 'react';
import { Ban, ChevronLeft, Clapperboard, Database, Film, Folder, FolderOpen, Hand, ImageIcon, LoaderCircle, Music, Repeat, Repeat1, Search, Server, Sparkles, SquarePower, Volume2, VolumeX } from './icons';
import { api, here, report } from '../api';
import { take, useItems, type At, type Item, type Place } from '../Media';
import type { Jingle, State } from '../types';
import { short2 } from '../bits';
import { cx, Img, local, Page, Pick, Tile, useChoice, useShow, wides } from './kit';

export const Thumb = ({ j }: { j: Pick<Jingle, 'id' | 'video' | 'clip'> }) => (j.video && !j.clip ? <img className="pic" src={here(`/api/media/${j.id}/thumb`)} alt="" loading="lazy" /> : <span className="pic nov">{j.video ? <Film /> : <Music />}</span>);
const Hd = ({ j }: { j: Jingle }) => <span className="hd"><Thumb j={j} />{j.name}</span>;
const clip = (w: State, i: number) => w.show!.jingles[i];

export function Videos() {
  const { s, f, say, put } = useShow();
  const l = s.jingles.filter((j) => j.kind !== 'back');
  const { v, set, go } = useChoice<boolean>(f.said.videos ?? (l.length ? true : f.edit ? false : undefined), async (on) => (on || !l.length || (await put({ jingles: s.jingles.filter((j) => j.kind === 'back') }))) && (say('videos', on), true), false);
  return <Page t="Des vidéos à diffuser ?" s="Un reportage, un générique, une infographie." {...go} c="mid"><Pick v={v} l={[{ v: true, t: 'Oui', i: <Clapperboard /> }, { v: false, t: 'Non', i: <Ban /> }]} on={set} /></Page>;
}

interface Voie { /** Un vMix : ses vidéos. */ film?: boolean; id: string; name: string; input: string; clips: { id: string; name: string; ms: number }[] }
type Tab = Place | `air:${string}`;
/** Où prendre une vidéo : l'émission, le MAM, un serveur, une voie de Strata Air. */
export function Finder({ on, busy, tap }: { on: (i: Item) => boolean; busy: (i: Item) => boolean; tap: (i: Item) => void }) {
  const { s } = useShow();
  const mine = s.jingles.some((j) => j.kind !== 'back');
  const [tab, setTab] = useState<Tab>(mine ? 'show' : 'mam');
  const [q, setQ] = useState('');
  const [at, setAt] = useState<At>({ server: '', dir: '' });
  const [servers, setServers] = useState<{ id: string; name: string }[]>([]);
  const [voies, setVoies] = useState<Voie[]>([]);
  useEffect(() => {
    void api<{ servers: { id: string; name: string }[] }>('GET', '/api/files').then((r) => (setServers(r.servers), r.servers.length === 1 && setAt({ server: r.servers[0].id, dir: '' })), () => {});
    void api<{ channels: Voie[] }>('GET', '/api/air').then((r) => setVoies(r.channels.filter((c) => c.input)), () => {});
  }, []);
  const air = tab.startsWith('air:') ? voies.find((v) => `air:${v.id}` === tab) : undefined;
  const place = (air ? 'show' : tab) as Place;
  const seen = useItems(s, place, q.trim(), at);
  const has = (n: string) => n.toLowerCase().includes(q.trim().toLowerCase());
  const root = place === 'files' && !at.server;
  const items: Item[] = air ? air.clips.map((c) => ({ id: `air ${air.id} ${c.id}`, name: c.name, ms: c.ms, video: true, still: false, kind: 'in', thumb: null })) : root ? [] : seen.items.filter((i) => (place === 'mam' || has(i.name)) && (place !== 'show' || i.kind !== 'back'));
  const dirs = root ? servers.map((x) => [x.name, { server: x.id, dir: '' }] as const) : seen.dirs.map((d) => [d, { server: at.server, dir: at.dir ? `${at.dir}/${d}` : d }] as const);
  const up = () => setAt(at.dir ? { ...at, dir: at.dir.split('/').slice(0, -1).join('/') } : { server: '', dir: '' });
  const tabs: [Tab, string][] = [...(mine ? [['show', 'Émission'] as [Tab, string]] : []), ['mam', 'MAM'], ['files', 'Serveurs'], ...voies.map((v) => [`air:${v.id}`, v.film ? v.name : `Strata Air, ${v.name}`] as [Tab, string])];
  const none = !air && seen.error ? seen.error : root ? (servers.length ? '' : 'Aucun serveur ouvert à Studio') : !air && seen.wait ? 'Lecture…' : !items.length && !dirs.length ? (q ? 'Rien à ce nom' : 'Rien ici') : '';
  return <><div className="sg big">{tabs.map(([k, n]) => <button key={k} type="button" className={tab === k ? 'on' : ''} onClick={() => (setTab(k), setQ(''))}>{n}</button>)}</div>
    <div className="fnd">{place === 'files' && !!at.server && (at.dir || servers.length > 1) && <button type="button" onClick={up}><ChevronLeft />{at.dir.split('/').pop() || servers.find((x) => x.id === at.server)?.name}</button>}<Search /><input value={q} placeholder="Chercher" aria-label="Chercher" onChange={(e) => setQ(e.target.value)} /></div>
    {place === 'files' && dirs.length > 0 && <div className="dirs">{dirs.filter(([n]) => has(n)).map(([n, to]) => <button key={n} type="button" onClick={() => (setAt(to), setQ(''))}>{root ? <Server /> : <Folder />}{n}</button>)}</div>}
    <div className="vids sel">{items.map((i) => <Tile key={i.id} c={cx('vd', busy(i) && 'busy')} on={on(i)} off={busy(i)} tap={() => tap(i)}><span className="im">{i.thumb ? <img className="pic" src={i.thumb} alt="" loading="lazy" /> : i.still ? <ImageIcon /> : i.video ? <Film /> : <Music />}{busy(i) && <LoaderCircle className="spin" />}</span><b>{i.name}</b><small>{i.still ? 'Image' : i.ms ? short2(i.ms) : ' '}</small></Tile>)}{none && <p className="emp">{none}</p>}</div></>;
}
export function Choose() {
  const { s, put, say } = useShow();
  const [busy, setBusy] = useState<string[]>([]);
  const l = s.jingles.filter((j) => j.kind !== 'back');
  // Ce qui a été copié ici : le retoucher le retire.
  const [had, setHad] = useState<Record<string, string>>({});
  const mine = (i: Item) => { const id = i.from || i.id.startsWith('air ') ? had[i.id] : i.id; return l.find((j) => j.id === id); };
  const tap = async (i: Item) => {
    const m = mine(i);
    if (m) return void put({ jingles: s.jingles.filter((j) => j !== m) });
    setBusy((b) => [...b, i.id]);
    try {
      const [, ch, c] = i.id.split(' ');
      const id = i.id.startsWith('air ') ? (await api<{ id: string }>('POST', `/api/shows/${s.id}/air`, { channel: ch, clip: c })).id : await take(s, i, i.kind);
      setHad((h) => ({ ...h, [i.id]: id }));
      // Elle arrive avec des réglages que personne n'a choisis.
      say(`new ${id}`, true);
    } catch (e) {
      report(e);
    }
    setBusy((b) => b.filter((x) => x !== i.id));
  };
  return <Page t="Lesquelles ?" next={l.length > 1 ? `Continuer avec ${l.length} vidéos` : 'Continuer'} off={!l.length || busy.length > 0} c="ch0"><Finder on={(i) => !!mine(i)} busy={(i) => busy.includes(i.id)} tap={(i) => void tap(i)} /></Page>;
}

const useClip = (i: number) => {
  const x = useShow();
  const j = clip(x.w, i);
  // Ajoutée dans ce parcours, et pas encore réglée ici.
  const nil = (page: string) => !!x.f.said[`new ${j?.id}`] && !x.f.said[`${page} ${j?.id}`];
  return { ...x, j, nil, mark: (page: string) => x.say(`${page} ${j?.id}`, true), set1: (b: Partial<Jingle>) => x.put({ jingles: x.s.jingles.map((y, k) => (k === i ? { ...y, ...b } : y)) }) };
};
/** Un HyperDeck et une voie d'Air n'ont que leur entrée sur le mélangeur : le plein écran. */
export function Where({ i }: { i: number }) {
  const { w, s, j, set1, nil, mark } = useClip(i);
  const { v, set, go } = useChoice(j?.place, (k) => set1({ place: k, ...(k ? { player: '' } : {}) }), nil('ou'), () => mark('ou'));
  if (!j) return null;
  const p = local(s)[0];
  const wide = wides(w, s)[0]?.id ?? p?.cam;
  const alone = j.player.startsWith('air:');
  const L: [string, string, ReactNode, boolean][] = [['', 'Plein écran', <Thumb key="a" j={j} />, false], ...(j.video ? [['side', 'À côté de l’invité', <span key="b" className="ml"><span><Img id={p?.cam} /></span><Thumb j={j} /></span>, alone] as [string, string, ReactNode, boolean], ...w.walls.map((x) => [`wall:${x.id}`, `Sur ${x.name}`, <span key={x.id} className="wl"><Img id={wide} /><i><Thumb j={j} /></i></span>, alone] as [string, string, ReactNode, boolean])] : [])];
  return <Page t="Où la montrer ?" s={<Hd j={j} />} {...go} c="mid"><div className={cx('wh', L.length > 3 && 'q4', v !== undefined && 'has1')}>{L.map(([k, t, n, off]) => <Tile key={k} on={v === k} off={off} tap={() => set(k)}><span className="im">{n}</span><b>{t}</b>{off && <small>Strata Air ne passe qu’en plein écran</small>}</Tile>)}</div></Page>;
}
export function Sound({ i }: { i: number }) {
  const { j, set1, nil, mark, next } = useClip(i);
  const [k, setK] = useState(!j || nil('son') ? undefined : j.kind === 'off' ? 'off' : 'in');
  const [again, setAgain] = useState(!j || nil('son') ? undefined : j.repeat);
  if (!j) return null;
  // Un jingle est déjà « IN » : il le reste.
  const save = () => void set1({ kind: k === 'off' ? 'off' : j.kind === 'jingle' ? 'jingle' : 'in', repeat: !!again }).then((ok) => ok && (mark('son'), next()));
  return <Page t="Avec le son ?" s={<Hd j={j} />} off={!k || again === undefined} on={save} c="mid"><div className={cx('duo', k && 'has1')}>{([['in', 'IN', 'On écoute la vidéo, les micros se coupent', <Volume2 key="a" />], ['off', 'OFF', 'Son baissé, quelqu’un parle dessus', <VolumeX key="b" />]] as const).map(([x, t, d, ic]) => <Tile key={x} on={k === x} tap={() => setK(x)}><span className="ic">{ic}</span><b>{t}</b><small>{d}</small></Tile>)}</div><div className="sg big">{([[false, 'Une fois', <Repeat1 key="a" />], [true, 'En boucle', <Repeat key="b" />]] as const).map(([v, t, ic]) => <button key={t} type="button" className={again === v ? 'on' : ''} onClick={() => setAgain(v)}>{ic}{t}</button>)}</div></Page>;
}
export function Launch({ i }: { i: number }) {
  const { w, j, set1, nil, mark, next } = useClip(i);
  const [auto, setAuto] = useState(!j || nil('lancer') ? undefined : j.auto);
  const [on, setOn] = useState(!j || nil('lancer') ? undefined : j.player);
  if (!j) return null;
  const from: [string, string][] = j.player.startsWith('air:') ? [[j.player, 'Strata Air']] : j.place || !j.video || j.still ? [] : [['', 'Studio'], ...w.players.map((d) => [d.id, d.name] as [string, string])];
  const load = on === undefined ? undefined : w.loads?.[j.id];
  // La vidéo part tout de suite sur le lecteur choisi : elle y sera au tournage.
  const play = (k: string) => (setOn(k), k !== j.player && void set1({ player: k }));
  const save = () => void set1({ auto: !!auto }).then((ok) => ok && (mark('lancer'), next()));
  return <Page t="Qui la lance ?" s={<Hd j={j} />} off={auto === undefined || (from.length > 1 && on === undefined)} on={save} c="mid"><div className={cx('duo', auto !== undefined && 'has1')}>{([[true, 'L’IA', 'Quand quelqu’un l’annonce', <Sparkles key="a" />], [false, 'Vous', 'D’une touche, pendant le tournage', <Hand key="b" />]] as const).map(([k, t, d, ic]) => <Tile key={t} on={auto === k} tap={() => setAuto(k)}><span className="ic">{ic}</span><b>{t}</b><small>{d}</small></Tile>)}</div>{from.length > 1 && <div className="sg big">{from.map(([k, t]) => <button key={k} type="button" className={on === k ? 'on' : ''} onClick={() => play(k)}>{t}</button>)}</div>}{j.player && !!load && <p className={load === 'ok' || load === 'busy' ? 'ctr' : 'why'}>{load === 'busy' ? 'La vidéo part sur le lecteur' : load === 'ok' ? 'Prête sur le lecteur' : load}</p>}</Page>;
}

/** Ce que montre un écran du plateau au départ. */
export function Wall({ i }: { i: number }) {
  const { w, s, put, nil, did } = useShow();
  const [find, setFind] = useState(false);
  const [busy, setBusy] = useState('');
  const x = w.walls[i];
  if (!x) return null;
  const on = nil ? undefined : (s.screens[x.id] ?? '');
  const set1 = (id: string) => { did(); const { [x.id]: _, ...rest } = s.screens; return put({ screens: id ? { ...rest, [x.id]: id } : rest }); };
  const add = async (it: Item) => {
    setBusy(it.id);
    try {
      const id = it.from ? await take(s, it, it.still ? 'image' : 'back') : it.id;
      const now1 = (await api<{ state: State }>('GET', '/api/state?v=')).state.show!;
      if (await put({ screens: { ...now1.screens, [x.id]: id } })) (did(), setFind(false));
    } catch (e) {
      report(e);
    }
    setBusy('');
  };
  if (find) return <main className="pg ch0 veil"><header><h1>Que mettre sur {x.name} ?</h1></header><Finder on={(it) => it.id === on} busy={(it) => it.id === busy} tap={(it) => it.video && void add(it)} /><div className="sug"><button type="button" onClick={() => setFind(false)}>Fermer</button></div></main>;
  const l = s.jingles.filter((j) => j.video && !j.clip && (j.still || j.kind === 'back' || j.id === on)).slice(0, 5);
  return <Page t={`Que montre ${x.name} ?`} off={nil} c="wall thru"><div className={cx('wls', !nil && 'has1')}><button type="button" className={on === '' ? 'on' : ''} onClick={() => void set1('')}><span className="pic nov"><Database /></span><b>Fond du studio</b></button>{l.map((j) => <button key={j.id} type="button" className={on === j.id ? 'on' : ''} onClick={() => void set1(j.id)}><Thumb j={j} /><b>{j.name}</b></button>)}<button type="button" className={on === 'black' ? 'on' : ''} onClick={() => void set1('black')}><span className="pic nov"><SquarePower /></span><b>Éteint</b></button><button type="button" className="fo" onClick={() => setFind(true)}><span><FolderOpen /></span><b>Choisir</b></button></div></Page>;
}
