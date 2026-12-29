// L'image et le son : la lumière, la caméra, le cadre et le micro de chacun, la liaison à distance, le prompteur.
import { useEffect, useRef, useState } from 'react';
import { Check, Globe, Move, Power, ScanFace, Video, Volume2, Wifi, ZoomIn, ZoomOut } from 'lucide-react';
import { api, report } from '../api';
import { placedLamps } from '../plateau/set';
import type { LookDoc } from '../plateau/set';
import type { Person, Show, Size } from '../types';
import { Band, called, cameras, cx, first, holder, Img, Meter, micKey, mics, Page, send, use, useShow, useTry, Wave } from './kit';

/* — La lumière — */
/** Le niveau d'un projecteur : celui de l'émission, sinon celui de l'ambiance (de 0 à 100). */
export const lampAt = (s: Show | null, look: LookDoc[] | undefined, id: string) => s?.levels[id] ?? look?.find((x) => x.fixture === id)?.level ?? 0;
const tone = (l: LookDoc[] | undefined) => {
  const on = (l ?? []).filter((x) => x.level > 0).slice(0, 4).map((x) => (x.color ? x.color : x.white && x.white > 4600 ? '#dfe8ff' : '#ffd9a6'));
  return on.length ? `linear-gradient(120deg, ${[...on, ...(on.length < 2 ? on : [])].join(', ')})` : '#1b1c20';
};
export function Dim({ lamp, name }: { lamp: string; name: string }) {
  const { w, s, put } = use();
  const base = w.looks[s?.lights || w.lights?.on || ''];
  const v = lampAt(s, base, lamp);
  const [mine, setMine] = useState<number>();
  const last = useRef(0);
  const due = useRef(0);
  useEffect(() => setMine(undefined), [lamp]);
  const shown = mine ?? v;
  const go = (n: number, end = false) => {
    setMine(n);
    const t = performance.now();
    if (!s || (!end && t - due.current < 120)) return;
    due.current = t;
    void put({ levels: { ...s.levels, [lamp]: n } }).then(() => end && setMine(undefined));
  };
  const at = (e: React.PointerEvent) => { const r = e.currentTarget.getBoundingClientRect(); return Math.round(Math.max(0, Math.min(1, 1 - (e.clientY - r.top) / r.height)) * 100); };
  return <div className="dim"><b>{name}</b><div className="fad" role="slider" tabIndex={0} aria-label={`Niveau, ${name}`} aria-valuenow={shown} aria-valuemin={0} aria-valuemax={100} onKeyDown={(e) => { const k = e.key === 'ArrowUp' ? 5 : e.key === 'ArrowDown' ? -5 : 0; if (k) go(Math.max(0, Math.min(100, shown + k)), true); }} onPointerDown={(e) => (e.currentTarget.setPointerCapture(e.pointerId), go(at(e)))} onPointerMove={(e) => e.buttons & 1 && go(at(e))} onPointerUp={(e) => go(at(e), true)}><i style={{ height: `${shown}%` }} /><span className={shown > 20 ? 'k' : ''}>{shown}<small>%</small></span></div>
    <button type="button" className={cx('pwr', shown > 0 && 'on')} aria-pressed={shown > 0} onClick={() => (shown > 0 ? ((last.current = shown), go(0, true)) : go(last.current || base?.find((x) => x.fixture === lamp)?.level || 70, true))}><Power />{shown > 0 ? 'Allumé' : 'Éteint'}</button></div>;
}
export function Moods({ c = 'moods' }: { c?: string }) {
  const { w, s, put, can } = use();
  const on = s?.lights || w.lights?.on;
  return <div className={c}>{w.lights?.scenes.map((x) => <button key={x.id} type="button" className={on === x.id ? 'on' : ''} disabled={!can('studio.lights')} onClick={() => (s ? void put({ lights: x.id, levels: {} }) : void send('POST', '/api/lights', { id: x.id }))}><i style={{ background: tone(w.looks[x.id]) }} /><b>{x.name}{on === x.id && s && Object.keys(s.levels).length > 0 && <small>modifiée</small>}</b></button>)}</div>;
}
export function Mood({ lamp }: { lamp: string }) {
  const { w, can } = useShow();
  const i = placedLamps(w.set).findIndex((l) => l.id === lamp);
  const each = !!w.lights?.each && i >= 0 && can('studio.lights');
  return <Page t="Quelle lumière ?" s={each ? 'Choisissez une ambiance, touchez un projecteur pour le régler.' : 'Choisissez une ambiance.'} c="mood thru">{each && <Dim lamp={lamp} name={w.set.lights.fixtures[i]?.model || `Projecteur ${i + 1}`} />}<Moods /></Page>;
}

/* — La caméra — */
/** Donner une caméra à quelqu'un : celui qui l'avait prend l'autre. */
export const giveCam = (s: Show, p: Person, cam: string): Partial<Show> => {
  const had = holder(s, cam);
  const bare = { frame: '', auto: false, size: '' as const };
  return { people: s.people.map((x) => (x.id === p.id ? { ...x, cam, ...bare } : x === had ? { ...x, cam: p.cam, ...bare } : x)), off: s.off.filter((c) => c !== cam), free: s.free.map((f) => (f.cam === cam ? { ...f, cam: '' } : f)) };
};
export function CamOf({ i }: { i: number }) {
  const { w, s, put } = useShow();
  const p = s.people[i];
  useTry(p, 'camera');
  if (!p) return null;
  return <Page t={`Qui filme ${first(p, i)} ?`} off={!p.cam} c="cam"><div className="big"><Img key={p.cam} id={p.cam} big />{s.tall && <Band />}{p.cam && <span className="tag"><Video />{called(w, p.cam)}</span>}</div><div className="side four">{cameras(w).map((c) => { const o = holder(s, c.id); return <button key={c.id} type="button" className={p.cam === c.id ? 'on' : ''} onClick={() => p.cam !== c.id && void put(giveCam(s, p, c.id))}><span><Img id={c.id} /></span><b>{called(w, c.id)}</b><small>{o ? first(o, s.people.indexOf(o)) : c.ok ? 'Libre' : 'Sans image'}</small></button>; })}</div></Page>;
}

/** Le doigt sur le rond mène la caméra ; tant qu'il est posé, l'ordre est redit. */
function Joy({ who, cam }: { who: string; cam: string }) {
  const pad = useRef<HTMLSpanElement>(null);
  const want = useRef({ x: 0, y: 0, zoom: 0 });
  const beat = useRef(0);
  const tell = () => void api('POST', '/api/guide/frame', { who, cam, ...want.current }).catch((e) => (clearInterval(beat.current), (beat.current = 0), report(e)));
  const go = (v: Partial<typeof want.current>) => {
    want.current = { ...want.current, ...v };
    const { x, y, zoom } = want.current;
    if (!x && !y && !zoom) (clearInterval(beat.current), (beat.current = 0), tell());
    else if (!beat.current) (tell(), (beat.current = window.setInterval(tell, 100)));
  };
  useEffect(() => () => void (beat.current && go({ x: 0, y: 0, zoom: 0 })), []);
  const mv = (e: React.PointerEvent) => {
    if (!(e.buttons & 1)) return;
    const r = e.currentTarget.getBoundingClientRect();
    const k = (a: number, b: number, n: number) => Math.max(-1, Math.min(1, ((a - b) / n) * 2 - 1));
    const [x, y] = [k(e.clientX, r.left, r.width), k(e.clientY, r.top, r.height)];
    pad.current!.style.transform = `translate(${x * 60}%, ${y * 60}%)`;
    const dead = (a: number) => (Math.abs(a) < 0.12 ? 0 : a);
    go({ x: dead(x), y: -dead(y) });
  };
  const up = () => ((pad.current!.style.transform = ''), go({ x: 0, y: 0 }));
  const near = (z: number) => ({ onPointerDown: (e: React.PointerEvent) => (e.currentTarget.setPointerCapture(e.pointerId), go({ zoom: z })), onPointerUp: () => go({ zoom: 0 }), onPointerCancel: () => go({ zoom: 0 }), onContextMenu: (e: React.MouseEvent) => e.preventDefault() });
  return <div className="hand"><div className="joy" role="application" aria-label="Cadrer la caméra" onPointerDown={(e) => (e.currentTarget.setPointerCapture(e.pointerId), mv(e))} onPointerMove={mv} onPointerUp={up} onPointerCancel={up}><span ref={pad} /></div><div className="zm"><button type="button" aria-label="Plus serré" {...near(1)}><ZoomIn /></button><button type="button" aria-label="Plus large" {...near(-1)}><ZoomOut /></button></div></div>;
}
const SIZES: [Size, string, number, number][] = [['tight', 'Serré', 24, 1.5], ['mid', 'Moyen', 22, 1], ['loose', 'Large', 21, 0.66]];
export function Frame({ i }: { i: number }) {
  const { w, s } = useShow();
  const p = s.people[i];
  useTry(p, 'cadre');
  if (!p) return null;
  const c = w.inputs.find((x) => x.id === p.cam);
  const auto = !!p.auto && !!c?.follows;
  const set = (a: boolean, size: Size) => void send('POST', '/api/guide/framing', { who: p.id, auto: a, size });
  return <Page t={`Le cadre de ${first(p, i)}`} c="cam"><div className="big"><Img key={p.cam} id={p.cam} big />{auto && <i className="face" data-z={SIZES.findIndex((x) => x[0] === (p.size || 'mid'))} />}{s.tall && <Band />}<span className="tag"><Video />{called(w, p.cam)}</span></div>
    <div className="side fr"><div className="sg col">{([[true, 'Suivi automatique', <ScanFace key="a" />], [false, 'Réglage à la main', <Move key="b" />]] as const).map(([v, t, ic]) => <button key={t} type="button" className={auto === v ? 'on' : ''} disabled={v && !c?.follows} title={v && !c?.follows ? 'Cette caméra ne sait pas suivre' : undefined} onClick={() => auto !== v && set(v, p.size || 'mid')}>{ic}{t}</button>)}</div>
      {auto ? <div className="sz">{SIZES.map(([k, t, y, z]) => <button key={k} type="button" className={(p.size || 'mid') === k ? 'on' : ''} onClick={() => set(true, k)}><svg viewBox="0 0 64 40"><g transform={`translate(32 ${y}) scale(${z})`}><circle cy="-4" r="7" /><path d="M-15 19a15 13 0 0 1 30 0z" /></g></svg>{t}</button>)}</div> : <Joy key={p.cam} who={p.id} cam={p.cam} />}</div></Page>;
}

/* — Le micro — */
const SAYS: Record<string, string> = { ok: 'Niveau bon', low: 'Trop faible', loud: 'Trop fort', mute: 'Aucun son', dark: 'Aucune image' };
export function MicOf({ i }: { i: number }) {
  const { w, s, put } = useShow();
  const p = s.people[i];
  const [db, setDb] = useState(-60);
  useTry(p, 'micro');
  if (!p) return null;
  const t = w.guide.tests[p.id];
  const ok = t?.state === 'ok' || t?.state === 'dark';
  const n = first(p, i);
  const o = t?.state === 'other' ? s.people.find((x) => x.id === t.other) : undefined;
  const take = (mic: string, channel: number) => {
    const had = s.people.find((x) => x !== p && !x.remote && x.mic === mic && x.channel === channel);
    void put({ people: s.people.map((x) => (x === p ? { ...x, mic, channel } : x === had ? { ...x, mic: p.mic, channel: p.channel } : x)), free: s.free.map((f) => (f.mic === mic && f.channel === channel ? { ...f, mic: '', channel: 0 } : f)) });
  };
  return <Page t={ok ? `On entend bien ${n}` : `${n}, dites quelques mots`} c="mic mid"><div className={cx('ear', ok && 'ok')}><Wave id={`~${p.id}`} say={setDb} /><span className={!ok && t && t.state !== 'wait' ? 'warn' : ''}>{ok ? <><Check />Niveau bon</> : o ? `C’est le micro de ${first(o, s.people.indexOf(o))}` : (t && SAYS[t.state]) || (p.mic ? 'À l’écoute' : 'Aucun micro choisi')}</span><b>{db <= -60 ? '−60' : `−${Math.abs(Math.round(db))}`}<small>dB</small></b></div>
    <div className="sug">{mics(w).map((m) => { const x = s.people.find((y) => y !== p && !y.remote && micKey(y) === m.key); return <button key={m.key} type="button" className={micKey(p) === m.key ? 'on' : ''} onClick={() => take(m.mic, m.channel)}>{m.name}{x && <small>{first(x, s.people.indexOf(x))}</small>}</button>; })}</div></Page>;
}

/* — À distance — */
export function Far({ i }: { i: number }) {
  const { w, s } = useShow();
  const p = s.people[i];
  useTry(p, 'distance');
  if (!p) return null;
  const g = w.guests.list.find((x) => x.person === p.id);
  const t = w.guide.tests[p.id];
  const sound = t?.state === 'ok';
  const nm = first(p, i);
  const L = [
    ['Image', !g ? '' : !g.cam ? 'Caméra coupée' : 'Nette', !!g?.cam, <Video key="a" />],
    ['Son', !g ? '' : !g.mic ? 'Micro coupé' : sound ? 'On l’entend bien' : (t && SAYS[t.state]) || 'À l’écoute', sound, <Volume2 key="b" />],
    ['Connexion', g ? 'En ligne' : '', !!g, <Wifi key="c" />],
  ] as const;
  return <Page t={g ? `${nm} est en ligne` : `On attend ${nm}`} next={g ? 'Continuer' : 'Continuer sans attendre'} c="cam"><div className={cx('big', !g && 'wait')}>{g ? <Img key={p.cam} id={p.cam} big /> : <span className="pulse"><Globe strokeWidth={1.4} /></span>}<span className="tag"><Globe />À distance</span></div><div className="side ch">{L.map(([n, x, ok, ic]) => <div key={n} className={ok ? 'ok' : x ? 'now' : ''}>{ic}<span><b>{n}</b><small>{x || 'En attente'}</small></span><em><Check strokeWidth={3} /></em></div>)}<Meter id={`~${p.id}`} n={22} /></div></Page>;
}

/* — Le prompteur — */
/** Un texte à lire pendant le tournage : sur l'écran de retour, à la vitesse choisie. */
export function Prompter() {
  const { w, s, can, next, put } = useShow();
  const [v, setV] = useState(s.script);
  const words = v.trim() ? v.trim().split(/\s+/).length : 0;
  const sec = Math.round((words / Math.max(60, w.prompt.wpm || 150)) * 60);
  const save = () => (v === s.script ? next() : void put({ script: v }).then((ok) => ok && next()));
  return <Page t="Un texte à lire ?" s="Il défile sur l’écran de retour pendant le tournage." next={words ? 'Continuer' : 'Sans prompteur'} on={save} c="prt"><textarea className="script" value={v} maxLength={40000} readOnly={!can('studio.people')} placeholder="Collez ou tapez votre texte" aria-label="Texte du prompteur" onChange={(e) => setV(e.target.value)} /><p className="ctr">{words ? `${words} ${words > 1 ? 'mots' : 'mot'}, environ ${Math.floor(sec / 60)} min ${String(sec % 60).padStart(2, '0')}` : ' '}</p></Page>;
}
