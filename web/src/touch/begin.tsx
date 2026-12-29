// De l'allumage au placement : le studio, l'émission, les invités.
import { useEffect, useState, type ReactNode } from 'react';
import { CalendarClock, Check, CheckCheck, Copy, FilePlus2, Globe, HardDrive, Infinity as Inf, Lightbulb, Mail, MapPin, Mic, Minus, Monitor, Plus, Power, Ratio, RectangleVertical, Send, SquareSplitHorizontal, Star, TriangleAlert, Video, Zap } from 'lucide-react';
import { api, report } from '../api';
import { named } from '../bits';
import { minutes } from '../guide/parts';
import { useView } from '../live';
import { placedLamps } from '../plateau/set';
import type { Plan, State } from '../types';
import { hm, now, useNow } from '../util';
import { Av, called, cameras, cx, first, Img, local, mics, Page, Pick, send, Tile, unnamed, use, useShow, Wave, lampName } from './kit';

const act = (what: 'on' | 'again' | 'skip' | 'off' | 'stay') => void send('POST', '/api/power', { what });
export { act };

/* — Studio — */
export function Home() {
  const { w, airs, can, place } = use();
  const t = useNow();
  const x = w.day.find((p) => p.end > t);
  const may = airs && can('studio.power');
  return <main className="pg home"><div><p className="hello">Bonjour</p><h1>{place}</h1>{x && <p className="nx"><CalendarClock />{hm(x.start)}, {x.name}</p>}{!may && <p className="nx">{airs ? 'Vous ne pouvez pas allumer ce studio' : 'Ce poste n’a pas la main sur l’antenne'}</p>}</div><button type="button" className="pow" disabled={!may} onClick={() => act('on')}><span><Power strokeWidth={2.2} /></span><b>Allumer le studio</b></button></main>;
}
export function Boot({ end }: { end?: boolean }) {
  const { w, airs, can } = use();
  const { rows } = w.power;
  const bad = rows.filter((r) => r.state === 'warn');
  const may = airs && can('studio.power');
  return <main className="pg boot"><h1>{end ? 'Le studio se remet en état' : bad.length ? 'Presque prêt' : 'Le studio s’allume'}</h1>{bad.length > 0 && <p className="warn">{bad.map((r) => `${r.name} : ${r.text.charAt(0).toLowerCase()}${r.text.slice(1)}`).join('. ')}</p>}
    <div className="bt-l" style={{ gridTemplateColumns: `repeat(${Math.max(1, Math.min(8, rows.length))}, 1fr)` }}>{rows.map((r) => <span key={r.id} className={cx(r.state === 'ok' && 'on', r.state === 'warn' && 'warn')}><i />{r.name}</span>)}</div>
    {!end && bad.length > 0 && may && <div className="sug"><button type="button" onClick={() => act('again')}>Réessayer</button><button type="button" className="on" onClick={() => act('skip')}>Continuer sans</button></div>}</main>;
}

type Gear = 'lights' | 'cams' | 'mics' | 'mixer' | 'decks' | 'walls';
const SIGN: Record<Gear, typeof Mic> = { lights: Lightbulb, cams: Video, mics: Mic, mixer: SquareSplitHorizontal, decks: HardDrive, walls: Monitor };
interface Look { k: Gear; name: string; says: string; ok: boolean; view: ReactNode }
const count = (n: number, one: string, many = `${one}s`) => `${n} ${n > 1 ? many : one}`;

function MicLine({ id, name }: { id: string; name: string }) {
  const [db, set] = useState(-60);
  return <div className="iml"><b>{name}</b><Wave id={id} step={4} say={set} /><span>{Math.round(db) <= -60 ? '−60' : `−${Math.abs(Math.round(db))}`}<small>dB</small></span></div>;
}
/** Le matériel de ce studio, et ce qu'il dit à cet instant. */
function gear(w: State): Look[] {
  const l: Look[] = [];
  const cams = cameras(w);
  const m = [...new Map(mics(w).map((x) => [x.mic, x])).values()].slice(0, 8);
  if (w.lights) {
    const lamps = w.set.lights.fixtures;
    const on = w.looks[w.lights.on] ?? [];
    const names = placedLamps(w.set).map((p, i) => ({ id: p.id, name: lampName(w, i), v: (on.find((x) => x.fixture === p.id)?.level ?? 0) / 100 })).slice(0, 9);
    l.push({ k: 'lights', name: 'Lumières', ok: !w.lights.error, says: w.lights.error ? 'Pas de réponse' : lamps.length ? count(lamps.length, 'projecteur') : 'Reliées', view: names.length ? <div className="ilt" style={{ gridTemplateColumns: `repeat(${names.length}, 1fr)` }}>{names.map((x, i) => <div key={x.id} style={{ '--d': `${i * 0.13}s`, '--v': x.v } as never}><span><i /></span><b>{x.name}</b></div>)}</div> : <p className="emp">Ambiances de la console</p> });
  }
  if (cams.length) {
    const n = cams.filter((c) => c.ok).length;
    l.push({ k: 'cams', name: 'Caméras', ok: n === cams.length, says: n === cams.length ? count(n, 'image') : `${count(cams.length - n, 'caméra')} sans image`, view: <div className="icm" style={cams.length > 4 ? { gridTemplate: 'repeat(3, 1fr) / repeat(3, 1fr)' } : undefined}>{cams.slice(0, 9).map((c, i) => <span key={c.id} style={{ animationDelay: `${i * 0.12}s` }}><Img id={c.id} /><b>{called(w, c.id)}{c.moves && <small>Motorisée</small>}</b></span>)}</div> });
  }
  if (m.length) {
    const n = m.filter((x) => w.inputs.find((i) => i.id === x.mic)?.ok).length;
    l.push({ k: 'mics', name: 'Micros', ok: n === m.length, says: n === m.length ? count(n, 'micro') : `${count(m.length - n, 'micro')} sans son`, view: <div className="imc" style={{ gridTemplateRows: `repeat(${Math.max(4, m.length)}, 1fr)` }}>{m.map((x) => <MicLine key={x.key} id={x.mic} name={named(w, x.mic)} />)}</div> });
  }
  if (w.mixer) {
    const x = w.mixer;
    const ins = [...cams.map((c) => c.id), ...w.inputs.filter((i) => i.kind === 'source').map((i) => i.id)].slice(0, 8);
    l.push({ k: 'mixer', name: 'Mélangeur', ok: x.online, says: x.online ? (x.kind === 'atem' ? 'ATEM relié' : 'vMix relié') : 'Pas de réponse', view: <div className="ibs">{(['PGM', 'Aperçu'] as const).map((t) => <div key={t}><b>{t}</b>{ins.map((id, k) => <i key={id} className={cx(t === 'PGM' ? id === w.air.cam && 'r' : id === w.air.next?.cam && 'p')}>{k + 1}</i>)}</div>)}<small>{x.online ? x.name || 'Commandes acceptées' : x.error || 'Vérifiez qu’il est allumé'}</small></div> });
  }
  const free = w.disk.hours;
  const decks = w.decks.filter((d) => d.kind !== 'mixer');
  const down = decks.filter((d) => !d.online).length;
  const left = (s: number | null) => (s === null ? '' : `${Math.floor(s / 3600)} h ${String(Math.floor((s % 3600) / 60)).padStart(2, '0')} libres`);
  l.push({ k: 'decks', name: 'Enregistreurs', ok: !down && !w.disk.full, says: w.disk.full ? 'Disque plein' : down ? `${down} sans réponse` : free === null ? 'Prêts' : `${Math.floor(free)} h libres`, view: <div className="irc" style={{ gridTemplateRows: `repeat(${Math.max(3, decks.length + 1)}, 1fr)` }}>{[...decks.map((d) => [d.name, d.online ? left(d.left) || 'Prêt' : d.error || 'Pas de réponse', d.online] as const), ['Serveur Strata', w.disk.full ? 'Disque plein' : free === null ? 'Prêt' : `${Math.floor(free)} h libres`, !w.disk.full] as const].map(([n, t, ok]) => <div key={n}><b>{n}</b><small className={ok ? '' : 'warn'}>{t}</small></div>)}</div> });
  if (w.walls.length) l.push({ k: 'walls', name: 'Écrans', ok: true, says: count(w.walls.length, 'écran'), view: <div className="iec">{w.walls.slice(0, 3).map((x) => <span key={x.id} className={x.tall ? 't' : ''}><i><WallView id={x.id} /></i><b>{x.name}</b></span>)}</div> });
  return l;
}
/** Ce que montre un écran du plateau. */
export function WallView({ id }: { id: string }) {
  const r = useView(`set-${id}`);
  return <canvas ref={r} className="pic" />;
}

/** L'essai : la liste avance seule, le relevé de l'appareil à côté. */
export function Tests() {
  const { w } = use();
  const l = gear(w);
  const [n, set] = useState(0);
  const [look, setLook] = useState<number>();
  const end = n >= l.length;
  useEffect(() => {
    if (end) return;
    const t = setTimeout(() => set(n + 1), 1900);
    return () => clearTimeout(t);
  }, [n, end]);
  const at = Math.min(look ?? n, l.length - 1);
  const bad = l.filter((x) => !x.ok);
  return <Page t={!end ? 'On vérifie le matériel' : bad.length ? `À vérifier : ${bad.map((x) => x.name.toLowerCase()).join(', ')}` : 'Tout fonctionne'} off={!end} c="tst"><div className="tsb"><ol style={{ gridTemplateRows: `repeat(${Math.max(5, l.length)}, 1fr)` }}>{l.map((x, i) => { const I = SIGN[x.k]; return <li key={x.k}><button type="button" className={cx(i === at && 'see', i < n && 'ok', i === n && 'now')} disabled={i >= n} onClick={() => setLook(i)}><I className="gic" /><b>{x.name}</b><small className={i < n && !x.ok ? 'warn' : ''}>{i < n ? x.says : i === n ? 'Essai' : ''}</small>{i < n && (x.ok ? <Check /> : <TriangleAlert className="warn" />)}<i /></button></li>; })}</ol><section key={l[at].k}>{l[at].view}</section></div></Page>;
}
export function Sure() {
  const { w, next, go, airs, can } = use();
  const [bad, set] = useState<string[]>();
  if (!bad) return <Page t="Tout est bon pour vous ?" s={`Regardez autour de vous${w.walls.length ? ' : lumières allumées, écrans allumés.' : '.'}`} none c="mid veil"><Pick l={[{ v: true, t: 'Oui, tout est bon', i: <CheckCheck /> }, { v: false, t: 'Il y a un problème', i: <TriangleAlert /> }]} on={(v) => (v ? next() : set([]))} /></Page>;
  // Le studio se rallume (ce qui répond déjà ne bouge pas), puis on revérifie.
  const again = () => void ((airs && can('studio.power') ? send('POST', '/api/power', { what: 'again' }) : Promise.resolve(true)).then(() => go('tests')));
  return <Page t="Qu’est-ce qui ne va pas ?" next="Refaire l’essai" off={!bad.length} on={again} c="veil"><div className="g3">{gear(w).map((x) => { const I = SIGN[x.k]; return <Tile key={x.k} on={bad.includes(x.k)} c="gt" tap={() => set(bad.includes(x.k) ? bad.filter((y) => y !== x.k) : [...bad, x.k])}><I className="gic" /><b>{x.name}</b></Tile>; })}</div></Page>;
}

/* — Émission — */
const same = (a: string, b: string) => a.trim().toLowerCase() === b.trim().toLowerCase();
export function Show() {
  const { w, set, can, go, next } = use();
  const t = now();
  const ready = w.shows.filter((s) => !s.quick && !w.day.some((p) => same(p.name, s.name))).sort((a, b) => b.last - a.last);
  const plans = w.day.filter((p) => p.end > t);
  const [tab, setTab] = useState(plans.length || !ready.length ? 0 : 1);
  const [busy, setBusy] = useState('');
  const may = can('studio.run') && !busy;
  const start = (key: string, from: 'plan' | 'model', b: object) => {
    setBusy(key);
    void api('POST', '/api/guide/show', b).then(() => (set({ from, said: {}, edit: false }), next()), report).finally(() => setBusy(''));
  };
  const plan = (p: Plan) => start(p.id, 'plan', { plan: p.id, name: p.name, people: Math.max(1, p.people.length), minutes: Math.max(0, Math.round((p.end - p.start) / 60000)) });
  const now1 = () => void send('POST', '/api/guide/now').then((ok) => ok && (set({ from: 'model', said: {}, edit: false }), go('pret')));
  const day = (ms: number) => (new Date(ms).toDateString() === new Date(t).toDateString() ? 'Aujourd’hui' : 'Demain');
  return <Page t="Quelle émission ?" none c="show"><div className="sg big">{['Prévues', 'Habituelles'].map((n, i) => <button key={n} type="button" className={tab === i ? 'on' : ''} onClick={() => setTab(i)}>{n}</button>)}</div>
    <div className="cards">{tab === 0 ? plans.map((p) => <Tile key={p.id} c={cx('sh', busy === p.id && 'busy')} off={!may} tap={() => plan(p)}><time>{hm(p.start)}</time><small>{day(p.start)}</small><b>{p.name}</b><span className="ps">{p.people.slice(0, 5).map((x, i) => <Av key={i} n={x.name} i={i} />)}</span></Tile>)
      : ready.map((s) => <Tile key={s.id} c="sh md" off={!may} tap={() => start(s.id, 'model', { like: s.id, name: s.name, people: Math.max(1, s.people.length), minutes: s.minutes })}><span className="im"><Img id={s.cam} /></span><b>{s.name}</b><small>{minutes(s.minutes)}, {count(Math.max(1, s.people.length), 'personne')}</small></Tile>)}
      <Tile c="sh nw" off={!may} tap={() => (set({ from: '', said: {}, edit: false }), go('nom'))}><span className="ic"><FilePlus2 /></span><b>Nouvelle émission</b></Tile>
      <Tile c="sh nw" off={!may || !w.inputs.length} tap={now1}><span className="ic"><Zap /></span><b>Tourner maintenant</b><small>Sans rien régler</small></Tile></div></Page>;
}
export function Name() {
  const { w, f, s, set, put, next } = use();
  const [v, setV] = useState(f.from && s ? s.name : '');
  const [busy, setBusy] = useState(false);
  const save = async () => {
    const name = v.trim();
    if (!name || busy) return;
    setBusy(true);
    if (f.from) {
      if (name === s?.name || (await put({ name }))) next();
    } else {
      const r = await api('POST', '/api/guide/show', { name, people: Math.min(2, w.seats), minutes: 26 }).then(() => true, (e) => (report(e), false));
      if (r) (set({ from: 'new', said: {} }), next());
    }
    setBusy(false);
  };
  const past = [...new Set(w.shows.filter((x) => !x.quick).sort((a, b) => b.last - a.last).map((x) => x.name))].slice(0, 6);
  return <Page t="Comment s’appelle l’émission ?" off={!v.trim() || busy} on={() => void save()} c="ask"><input className="inp" autoFocus maxLength={60} value={v} placeholder="Nom de l’émission" aria-label="Nom de l’émission" onChange={(e) => setV(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && void save()} /><div className="sug">{past.map((n) => <button key={n} type="button" className={v === n ? 'on' : ''} onClick={() => setV(n)}>{n}</button>)}</div></Page>;
}
export function Format() {
  const { s, f, put, say, next } = useShow();
  const cam = local(s)[0]?.cam;
  const v = f.said.tall;
  return <Page t="Privilégier le 9:16 ?" s="Pour les réseaux et les téléphones." none c="mid"><div className="duo fmt">{([[true, 'Oui', 'Les cadres sont pensés pour le vertical, le 16:9 reste enregistré'], [false, 'Non', 'Tout est pensé pour le 16:9']] as const).map(([k, t, d]) => <Tile key={t} on={v !== undefined ? s.tall === k : k && s.tall} tap={() => void put({ tall: k }).then((ok) => ok && (say('tall', k), next()))}>{cam ? <span className={cx('fr2', k && 'v')}><Img id={cam} /></span> : <span className="ic">{k ? <RectangleVertical /> : <Ratio />}</span>}<b>{t}</b><small>{d}</small></Tile>)}</div></Page>;
}
export function Long() {
  const { s, put, next } = useShow();
  const [n, setN] = useState(s.minutes);
  return <Page t="Combien de temps ?" s="Un compte à rebours s’affiche pendant le tournage." on={() => void (n === s.minutes ? next() : put({ minutes: n }).then((ok) => ok && next()))} c="mid"><div className="num"><button type="button" aria-label="Moins" disabled={!n} onClick={() => setN(Math.max(1, n - 1))}><Minus /></button><b>{n ? <>{n}<small>min</small></> : <Inf />}</b><button type="button" aria-label="Plus" onClick={() => setN(Math.min(600, n + 1))}><Plus /></button></div><div className="sug">{[5, 13, 26, 45, 60, 90].map((k) => <button key={k} type="button" className={n === k ? 'on' : ''} onClick={() => setN(k)}>{minutes(k)}</button>)}<button type="button" className={n ? '' : 'on'} onClick={() => setN(0)}>Durée libre</button></div></Page>;
}

/* — Invités — */
export function Many() {
  const { w, s, next } = useShow();
  const [n, setN] = useState(s.people.length);
  const [busy, setBusy] = useState(false);
  const away = s.people.filter((p) => p.remote).length;
  const most = Math.max(1, Math.min(8, w.seats + w.guests.linked));
  const save = () => {
    if (n === s.people.length) return next();
    setBusy(true);
    void send('POST', '/api/guide/show', { id: s.id, name: s.name, people: Math.max(1, n - away), minutes: s.minutes, sources: s.sources }).then((ok) => (setBusy(false), ok && next()));
  };
  return <Page t="Combien de personnes ?" s="Vous compris, sur place et à distance." off={busy} on={save} c="mid"><div className="five">{Array.from({ length: most }, (_, i) => i + 1).map((k) => <button key={k} type="button" disabled={k <= away} className={n === k ? 'on' : ''} onClick={() => setN(k)}><b>{k}</b><small>{k > 1 ? 'personnes' : 'personne'}</small></button>)}</div></Page>;
}
export function Who({ i }: { i: number }) {
  const { w, s, who, can, next, put } = useShow();
  const p = s.people[i];
  const [v, setV] = useState(p && !unnamed(p.name) ? p.name : '');
  const [far, setFar] = useState(!!p?.remote);
  const [busy, setBusy] = useState(false);
  if (!p) return null;
  const typed = v.trim().toLowerCase();
  const known = w.known.filter((k) => !s.people.some((x) => x !== p && same(x.name, k.name)) && (!typed || k.name.toLowerCase().includes(typed))).slice(0, 7);
  const save = async () => {
    const name = v.trim();
    if (!name || busy) return;
    setBusy(true);
    const role = p.role || w.known.find((k) => same(k.name, name))?.role || '';
    try {
      if (far === p.remote) {
        if (name === p.name || (await who(p.id, { name, role }))) next();
      } else if (far) {
        // Un canal de Call prend sa place dans l'émission, au même rang.
        const r = await api<{ person: string }>('POST', `/api/shows/${s.id}/invites`, { name, role });
        const l = (await api<{ state: State }>('GET', '/api/state?v=')).state.show!.people;
        const rest = l.filter((x) => x.id !== p.id && x.id !== r.person);
        rest.splice(i, 0, { ...l.find((x) => x.id === r.person)!, host: p.host });
        if (await put({ people: rest })) next();
      } else {
        await api('DELETE', `/api/shows/${s.id}/invites/${p.id}`);
        const l = (await api<{ state: State }>('GET', '/api/state?v=')).state.show!.people.filter((x) => x.id !== p.id);
        l.splice(i, 0, { id: '', name, role, host: p.host, remote: false, cam: '', mic: '', channel: 0, invite: '' });
        if (await put({ people: l })) next();
      }
    } catch (e) {
      report(e);
    }
    setBusy(false);
  };
  const call = w.guests.linked > 0 && can('studio.invite');
  return <Page t={i ? 'Et avec vous ?' : 'Qui est là ?'} s={`Personne ${i + 1} sur ${s.people.length}`} off={!v.trim() || busy} on={() => void save()} c="ask who"><input className="inp" autoFocus maxLength={60} value={v} placeholder="Prénom et nom" aria-label="Prénom et nom" onChange={(e) => setV(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && void save()} /><div className="sug">{known.map((k) => <button key={k.name} type="button" className={same(v, k.name) ? 'on' : ''} onClick={() => setV(k.name)}>{k.name}</button>)}</div>
    <div className="duo sm">{([[false, 'Sur place', <MapPin key="a" />], [true, 'À distance', <Globe key="b" />]] as const).map(([k, t, ic]) => <Tile key={t} on={far === k} off={k && !call} tap={() => setFar(k)}><span className="ic">{ic}</span><b>{t}</b>{k && !call && <small>Aucun canal de Call relié</small>}</Tile>)}</div></Page>;
}
export function Host() {
  const { s, put, next } = useShow();
  return <Page t="Qui anime ?" none c="mid"><div className="folk">{s.people.map((p, i) => <button key={p.id} type="button" className={p.host ? 'on' : ''} onClick={() => void put({ people: s.people.map((x) => ({ ...x, host: x === p })) }).then((ok) => ok && next())}><Av n={p.name} i={i} />{p.host && <em><Star fill="currentColor" /></em>}<b>{first(p, i)}</b></button>)}</div></Page>;
}
export function Link({ i }: { i: number }) {
  const { s, f, say } = useShow();
  const p = s.people[i];
  const [mail, setMail] = useState('');
  const [link, setLink] = useState('');
  const [cp, setCp] = useState(false);
  const [busy, setBusy] = useState(false);
  const key = `mail ${p?.id}`;
  const sent = !!f.said[key];
  useEffect(() => {
    if (p) void api<{ link: string }>('GET', `/api/shows/${s.id}/invites/${p.id}`).then((r) => setLink(r.link), report);
  }, [p?.id]);
  if (!p) return null;
  const go = () => {
    setBusy(true);
    void send('POST', `/api/shows/${s.id}/invites/${p.id}/mail`, { email: mail.trim() }).then((ok) => (setBusy(false), ok && say(key, true)));
  };
  const copy = () => {
    // Sans https, la page n'a pas le presse-papiers : on passe par une sélection.
    const old = () => {
      const a = Object.assign(document.createElement('textarea'), { value: link });
      document.body.append(a);
      a.select();
      const ok = document.execCommand('copy');
      a.remove();
      if (ok) setCp(true);
      else report(new Error('Lien à copier à la main'));
    };
    if (navigator.clipboard) void navigator.clipboard.writeText(link).then(() => setCp(true), old);
    else old();
  };
  return <Page t={`Inviter ${first(p, i)}`} s="Le lien ouvre son image et son micro, rien à installer." next={sent || cp ? 'Continuer' : 'Plus tard'} c="ask"><div className="inp row"><Mail /><input type="email" inputMode="email" value={mail} placeholder="Adresse mail" aria-label="Adresse mail" onChange={(e) => (setMail(e.target.value), sent && say(key, false))} /><button type="button" className="go" disabled={!/.+@.+\..+/.test(mail) || busy} onClick={go}>{sent ? <>Envoyé<Check /></> : <>Envoyer<Send /></>}</button></div><button type="button" className={cx('cpy', cp && 'on')} disabled={!link} onClick={copy}><span>{link.replace(/^https?:\/\//, '')}</span>{cp ? <>Copié<Check /></> : <>Copier le lien<Copy /></>}</button></Page>;
}
/** Le plateau est derrière : on choisit quelqu'un, puis sa place. */
export function Seats({ sel, pick }: { sel: string; pick: (id: string) => void }) {
  const { s } = useShow();
  const l = local(s);
  return <Page t="Qui s’assoit où ?" s="Touchez une personne, puis une place." c="seats thru"><div className="tray">{l.map((p) => { const i = s.people.indexOf(p); return <button key={p.id} type="button" className={cx(sel === p.id && 'on')} onClick={() => pick(p.id)}><Av n={p.name} i={i} /><b>{first(p, i)}</b>{p.host && <Star fill="currentColor" />}</button>; })}</div></Page>;
}
