// Le parcours du journaliste, sur une tablette : l'émission, ses détails, la place de chacun, sa caméra, le test, puis
// le tournage et la relecture.
import { useEffect, useRef, useState, type ReactNode } from 'react';
import { Dropdown, Modal, TopBar, confirmDialog, toast } from '@strata/ui';
import { ArrowLeft, ArrowRight, Check, Clapperboard, Copy, FilePlus2, Lightbulb, Link2, Mic, Minus, Monitor, Move, Newspaper, Plus, ScanFace, Star, Users, Video, Zap } from 'lucide-react';
import { api, here, report } from '../api';
import type { Guest, How, Input, Person, Place, Plan, Right, Show, Size, State } from '../types';
import { hm, now, useNow } from '../util';
import { Mood, post, short } from '../bits';
import { Room, label, sitsOf } from '../Room';
import { Av, B, Eye, Level, Steps, asks, first, minutes, useAwake, useWide } from './parts';
import { Aim } from './Aim';
import { Ending, Rest, Starting, planned } from './Power';
import { Review } from './Review';
import { Shoot } from './Shoot';
import './guide.css';

export interface Trip { w: State; can: (r: Right) => boolean; airs: boolean; place: string; end: ReactNode }
type Go = (n: number) => void;
type Step = Trip & { s: Show; go: Go; who: string; pick: (id: string) => void };
/** Ce qui se choisit avant que l'émission existe. */
interface Draft { id: string; plan: string; name: string; people: number; minutes: number; sources: Record<string, How> }

const same = (a: string, b: string) => a.trim().toLowerCase() === b.trim().toLowerCase();
const seen = (w: State, cam?: string | null) => !!w.inputs.find((i) => i.id === cam)?.ok;
/** « Place 2 » : on ne sait pas encore qui s'y assoit. */
const unnamed = (n: string) => /^Place \d+$/.test(n);
const plate = (p: Person): Place => ({ cam: p.cam, mic: p.mic, channel: p.channel, frame: p.frame, auto: p.auto, size: p.size, seat: p.seat });
const here1 = (s: Show) => s.people.filter((p) => !p.remote);
const patch = (s: Show, b: Partial<Show>) => api('PATCH', `/api/shows/${s.id}`, b).then(() => true, (e) => (report(e), false));
const put = (s: Show, id: string, b: Partial<Person>) => patch(s, { people: s.people.map((p) => (p.id === id ? { ...p, ...b } : p)) });
const camerasOf = (w: State) => w.inputs.filter((i) => i.kind === 'camera' && i.video);
/** Les caméras qui montrent tout le plateau : celles de personne. */
const wideOf = (w: State, s: Show) => camerasOf(w).filter((i) => !s.people.some((p) => p.cam === i.id) && !s.off.includes(i.id) && !s.free.some((f) => f.cam === i.id));

const Foot = ({ go, n, children }: { go?: Go; n: number; children?: ReactNode }) => <footer className="ft ps-ft">{go && <B c="soft" onClick={() => go(n - 1)}><ArrowLeft size={18} />Retour</B>}<i />{children}</footer>;
const Next = ({ off, onClick, children }: { off?: boolean; onClick: () => void; children: ReactNode }) => <B c="main" off={off} onClick={onClick}>{children}<ArrowRight size={18} /></B>;

/* 1. L'émission : celles de Newsroom, ou une vide. */
function Pick({ w, can, end, start, resume, right }: Trip & { start: (d: Draft) => void; resume: (id: string) => void; right: () => void }) {
  const t = now();
  const may = can('studio.run');
  const take = (p: Plan) => {
    const s = w.shows.find((x) => x.id === p.show);
    start({ id: '', plan: p.id, name: p.name, people: Math.max(1, Math.min(w.seats, p.people.length)), minutes: planned(p), sources: s && w.show?.id === s.id ? w.show.sources : {} });
  };
  const mine = w.shows.filter((s) => !s.quick && !w.day.some((p) => p.show === s.id)).sort((a, b) => b.last - a.last).slice(0, 4);
  const open = async (id: string) => {
    try {
      if (id !== w.show?.id) await api('POST', `/api/shows/${id}/open`);
      const s = (await api<{ state: State }>('GET', '/api/state?v=')).state.show!;
      start({ id, plan: '', name: s.name, people: Math.max(1, here1(s).length), minutes: s.minutes, sources: s.sources });
    } catch (e) {
      report(e);
    }
  };
  const next = w.day.find((p) => p.end > t)?.id;
  const late = can('studio.files.finish') ? w.review.find((r) => r.state !== 'ok') : undefined;
  return (
    <div className="tab ps">
      <TopBar module="Studio" end={end}><Steps on={0} /></TopBar>
      <div className="ps-in"><h2>Quelle émission ?</h2>
        {w.day.length > 0 && <><h3><Newspaper size={16} />Aujourd’hui dans ce studio, d’après Newsroom</h3>
          <div className="ps-nr">{w.day.map((p) => <button key={p.id} type="button" className={`${p.id === next ? 'next' : ''}${p.end <= t ? ' past' : ''}`} disabled={!may} onClick={() => take(p)}><time>{hm(p.start)}</time><b>{p.name}</b><small>{minutes(planned(p))}</small><span className="stack">{p.people.slice(0, 5).map((x, i) => <Av key={i} n={x.name} s={34} />)}</span><ArrowRight size={20} /></button>)}</div></>}
        {mine.length > 0 && <><h3><Clapperboard size={16} />Déjà préparées dans Studio</h3>
          <div className="ps-nr own">{mine.map((s) => <button key={s.id} type="button" disabled={!may || (s.id !== w.show?.id && !can('studio.shows'))} onClick={() => void open(s.id)}><b>{s.name}</b><small>{minutes(s.minutes)}</small><span className="stack">{s.people.slice(0, 5).map((n, i) => <Av key={i} n={n} s={34} />)}</span><ArrowRight size={20} /></button>)}</div></>}
        <h3>Sans conducteur</h3>
        <button type="button" className="ps-new" disabled={!may} onClick={() => start({ id: '', plan: '', name: '', people: Math.min(2, w.seats), minutes: 0, sources: {} })}><i><FilePlus2 size={22} /></i><span><b>Émission vide</b><small>Nom, nombre de personnes et durée à choisir</small></span><ArrowRight size={20} /></button>
        {w.inputs.length > 0 && <button type="button" className="ps-new" disabled={!may} onClick={right}><i><Zap size={22} /></i><span><b>Tourner maintenant</b><small>Sans rien régler</small></span><ArrowRight size={20} /></button>}
        {late && <B c="link" onClick={() => resume(late.id)}>{late.state === 'busy' ? 'Voir' : 'Relire'} {late.name.replace(/ \d{4}-\d\d-\d\d$/, '')}, {hm(late.at)}</B>}
      </div>
    </div>
  );
}

const LONG = [0, 13, 26, 45, 60, 90];

/* 2. Son nom, combien de personnes, sa durée, ses autres sources. */
function Details({ w, end, place, go, d, set, done }: Trip & { go: Go; d: Draft; set: (d: Draft) => void; done: (id: string) => void }) {
  const [busy, setBusy] = useState(false);
  const ok = !!d.name.trim() && !busy;
  const save = () => {
    if (!ok) return;
    setBusy(true);
    void api<{ id: string }>('POST', '/api/guide/show', d).then((r) => done(r.id), report).finally(() => setBusy(false));
  };
  const more = w.inputs.filter((i) => i.kind === 'source' && i.video);
  const flip = (id: string) => {
    const { [id]: had, ...rest } = d.sources;
    set({ ...d, sources: had ? rest : { ...rest, [id]: 'full' } });
  };
  const long = LONG.includes(d.minutes) ? LONG : [...LONG, d.minutes].sort((a, b) => a - b);
  return (
    <div className="tab ps">
      <TopBar module="Studio" end={end}><Steps on={1} go={go} /></TopBar>
      <div className="ps-in ps-q"><h2>{d.plan || d.id ? 'Tout est bon ?' : 'L’émission'}</h2>
        <label className="ps-r"><span>Nom</span><input autoFocus={!d.name} value={d.name} maxLength={60} placeholder="Nom de l’émission" onChange={(e) => set({ ...d, name: e.target.value })} onKeyDown={(e) => e.key === 'Enter' && save()} /></label>
        <div className="ps-r"><span>Personnes sur le plateau</span><div className="ps-n"><button type="button" aria-label="Moins" disabled={d.people < 2} onClick={() => set({ ...d, people: d.people - 1 })}><Minus size={22} /></button><b>{d.people}</b><button type="button" aria-label="Plus" disabled={d.people >= w.seats} onClick={() => set({ ...d, people: d.people + 1 })}><Plus size={22} /></button><small>{w.seats} place{w.seats > 1 ? 's' : ''} dans {/^studio/i.test(place) ? `le ${place}` : `le Studio ${place}`}</small></div></div>
        <div className="ps-r"><span>Durée</span><div className="ps-c">{long.map((m) => <button key={m} type="button" className={d.minutes === m ? 'on' : ''} aria-pressed={d.minutes === m} onClick={() => set({ ...d, minutes: m })}>{minutes(m)}</button>)}</div></div>
        {more.length > 0 && <div className="ps-r"><span>Autres sources</span><div className="ps-c">{more.map((i) => <button key={i.id} type="button" className={d.sources[i.id] ? 'on' : ''} aria-pressed={!!d.sources[i.id]} onClick={() => flip(i.id)}><Monitor size={18} />{short(w, i)}</button>)}</div></div>}
      </div>
      <Foot n={1} go={go}><Next off={!ok} onClick={save}>Placer</Next></Foot>
    </div>
  );
}

/** Un nom qui s'écrit : gardé quand on en sort. */
function Text({ v, hint, c, max, save, onFocus, onType }: { v: string; hint: string; c?: string; max: number; save: (v: string) => void; onFocus?: () => void; onType?: (v: string) => void }) {
  const [t, setT] = useState(v);
  const on = useRef(false);
  useEffect(() => void (!on.current && setT(v)), [v]);
  return <input className={c} value={t} maxLength={max} placeholder={hint} aria-label={hint} onFocus={() => ((on.current = true), onFocus?.())} onChange={(e) => (setT(e.target.value), onType?.(e.target.value))} onBlur={() => ((on.current = false), onType?.(''), t.trim() !== v && save(t.trim()))} onKeyDown={(e) => e.key === 'Enter' && e.currentTarget.blur()} />;
}

/* 3. Qui est assis où ; et les invités à distance. */
function Seats({ w, s, can, airs, end, go, who, pick }: Step) {
  const [typed, setTyped] = useState('');
  const [invite, setInvite] = useState(false);
  const may = can('studio.people');
  const wide = useWide();
  const l = here1(s);
  const p = l.find((x) => x.id === who) ?? l[0];
  const sits = sitsOf(s, w.set, true);
  const sit = (k: number) => {
    if (!p || !may || p.seat === k) return;
    const o = l.find((x) => x.seat === k);
    // Le cadre et le micro vont avec la chaise.
    if (o) return void patch(s, { people: s.people.map((x) => (x.id === p.id ? { ...x, ...plate(o) } : x.id === o.id ? { ...x, ...plate(p) } : x)) });
    const f = s.free.find((x) => x.seat === k);
    const mine = plate(p);
    const b: Partial<Person> = f ? { ...f, cam: f.cam || p.cam, frame: f.cam ? f.frame : '', mic: f.mic || p.mic, channel: f.mic ? f.channel : p.channel } : { seat: k, frame: '' };
    const left = { ...mine, cam: b.cam === undefined || b.cam === p.cam ? '' : p.cam, mic: b.mic === undefined || b.mic === p.mic ? '' : p.mic };
    void patch(s, { people: s.people.map((x) => (x.id === p.id ? { ...x, ...b } : x)), free: [...s.free.filter((x) => x !== f), ...(left.cam || left.mic ? [left] : [])] });
  };
  const over = (id: string) => {
    if (id.startsWith('#')) return <button type="button" className="s3d-tag ps-free" onClick={() => sit(+id.slice(1))}>Place {id.slice(1)}</button>;
    const x = s.people.find((y) => y.id === id);
    return x && label(p?.id === id, first(x.name), x.remote ? 'À distance' : undefined, x.remote ? undefined : () => (p?.id === id ? undefined : pick(id)));
  };
  const touch = (id: string) => (id.startsWith('#') ? sit(+id.slice(1)) : l.some((x) => x.id === id) && pick(id));
  const wait = (w.day.find((d) => d.show === s.id)?.people ?? []).map((x) => ({ name: x.name, role: x.role }));
  const absent = [...wait, ...w.known].filter((x, i, a) => !s.people.some((y) => same(y.name, x.name)) && a.findIndex((y) => same(y.name, x.name)) === i && x.name.toLowerCase().includes(typed.trim().toLowerCase()));
  const name = (x: Person, n: string, role?: string) => void put(s, x.id, { name: n || `Place ${x.seat}`, ...(role && !x.role ? { role } : {}) });
  const away = s.people.filter((x) => x.remote);
  const calls = w.guests.list.filter((g) => !g.person);
  return (
    <div className="tab g3 ps">
      <TopBar module="Studio" end={end}><Steps on={2} go={go} /></TopBar>
      <Room c="full" set={w.set} sits={sits} looks={w.lights?.on ? w.looks[w.lights.on] : null} walls={w.walls} view={wide ? { size: 5, tilt: 33, cx: -0.17, cy: 0.03 } : { size: 4.2, tilt: 31, cx: 0, cy: -0.22 }} state={{ focus: p?.id, lamps: false }} names={over} onPick={(h) => h?.kind === 'seat' && touch(h.id)} />
      <h2 className="q3">Où est assise chaque personne ?</h2>
      <aside className="sd3 ps-sd"><h3>Choisir une personne, puis sa place</h3>
        {l.map((x) => <div key={x.id} className={`ps-p${x === p ? ' on' : ''}`} onClick={() => pick(x.id)}><Av n={x.name} s={44} />
          <span>{may ? <><Text v={unnamed(x.name) ? '' : x.name} hint="Nom" max={60} save={(n) => name(x, n)} onFocus={() => pick(x.id)} onType={setTyped} /><Text v={x.role} hint="Fonction" c="r" max={80} save={(role) => void put(s, x.id, { role })} onFocus={() => pick(x.id)} /></> : <><b>{x.name}</b><small>{x.role}</small></>}
            {may && x === p && (unnamed(x.name) || typed) && absent.length > 0 && <span className="ps-sug">{absent.slice(0, 4).map((k) => <button key={k.name} type="button" onPointerDown={(e) => e.preventDefault()} onClick={(e) => (e.stopPropagation(), setTyped(''), (document.activeElement as HTMLElement | null)?.blur(), void put(s, x.id, { name: k.name, role: k.role || x.role }))}>{k.name}</button>)}</span>}</span>
          {(x.host || (x === p && may)) && <button type="button" className={`star${x.host ? ' on' : ''}`} title="Mène l’émission" aria-label="Mène l’émission" aria-pressed={x.host} disabled={!may || x.host} onClick={(e) => (e.stopPropagation(), void patch(s, { people: s.people.map((y) => ({ ...y, host: y.id === x.id })) }))}><Star size={17} fill={x.host ? 'currentColor' : 'none'} /></button>}
          <em>Place {x.seat}</em></div>)}
        {(away.length > 0 || calls.length > 0 || can('studio.invite')) && <section className="ps-far"><h3>À distance</h3>
          {calls.map((g) => <div key={g.id} className="far1"><Far w={w} g={g} /><div><span><b>{g.name}</b><small>{waits(g)}</small></span>{can('studio.guests') && airs && <B c="main sm" off={!w.guests.linked} title={w.guests.linked ? undefined : 'Aucun canal de Call relié à ce studio dans le Routage'} onClick={() => enter(g, true)}>Faire entrer</B>}</div></div>)}
          {away.map((x) => <Away key={x.id} w={w} s={s} p={x} can={can} />)}
          {can('studio.invite') && <B c="link" onClick={() => setInvite(true)}><Link2 size={17} />Inviter par un lien</B>}</section>}
      </aside>
      <Foot n={2} go={go}><Next off={!s.people.length} onClick={() => go(3)}>Caméras</Next></Foot>
      {invite && <InviteBox s={s} onClose={() => setInvite(false)} />}
    </div>
  );
}

/** Un invité à distance déjà dans l'émission. */
function Away({ w, s, p, can }: { w: State; s: Show; p: Person; can: Trip['can'] }) {
  const own = !p.invite || can('studio.invite');
  const drop = async () => {
    if (!(await confirmDialog({ title: `Retirer ${p.name} ?`, message: p.invite ? 'Son lien ne marchera plus.' : undefined, confirm: 'Retirer', danger: true }))) return;
    if (p.invite) api('DELETE', `/api/shows/${s.id}/invites/${p.id}`).catch(report);
    else void patch(s, { people: s.people.filter((x) => x.id !== p.id) });
  };
  const copy = () => api<{ link: string }>('GET', `/api/shows/${s.id}/invites/${p.id}`).then((r) => give(r.link), report);
  return <div className="ps-p flat"><Av n={p.name} s={44} /><span><b>{p.name}</b><small>{seen(w, p.cam) ? 'Connecté' : 'Attendu'}</small></span>
    {p.invite && can('studio.invite') && <button type="button" className="ic" title="Copier son lien" aria-label={`Copier le lien de ${p.name}`} onClick={() => void copy()}><Copy size={17} /></button>}
    {can('studio.people') && own && <button type="button" className="ic" title="Retirer" aria-label={`Retirer ${p.name}`} onClick={() => void drop()}><Minus size={18} /></button>}</div>;
}

const give = (l: string) => navigator.clipboard.writeText(l).then(() => toast('Lien copié'), () => toast('Lien à copier à la main', 'error'));

function InviteBox({ s, onClose }: { s: Show; onClose: () => void }) {
  const [v, setV] = useState({ name: '', role: '' });
  const [link, setLink] = useState('');
  const [busy, setBusy] = useState(false);
  const make = () => {
    if (!v.name.trim() || busy) return;
    setBusy(true);
    void api<{ link: string }>('POST', `/api/shows/${s.id}/invites`, v).then((r) => setLink(r.link), report).finally(() => setBusy(false));
  };
  return link ? (
    <Modal title={`Le lien de ${first(v.name)}`} onClose={onClose} footer={<><span className="sp" /><button type="button" className="btn" onClick={onClose}>Fermer</button><button type="button" className="btn pri" onClick={() => void give(link)}><Copy size={15} />Copier</button></>}>
      <div className="mdl"><input className="inp" readOnly value={link} onFocus={(e) => e.target.select()} /><p className="muted">À envoyer à {first(v.name)}, qui l’ouvre sur son téléphone ou son ordinateur.</p></div>
    </Modal>
  ) : (
    <Modal title="Inviter à distance" onClose={onClose} onSubmit={make} footer={<><span className="sp" /><button type="button" className="btn" onClick={onClose}>Annuler</button><button type="button" className="btn pri" disabled={!v.name.trim() || busy} onClick={make}>Créer le lien</button></>}>
      <div className="mdl">
        <div className="fl"><span>Nom</span><input className="inp" autoFocus value={v.name} maxLength={60} onChange={(e) => setV({ ...v, name: e.target.value })} /></div>
        <div className="fl"><span>Fonction</span><input className="inp" value={v.role} maxLength={80} onChange={(e) => setV({ ...v, role: e.target.value })} /></div>
      </div>
    </Modal>
  );
}

/** Ce que dit un invité de Call : ce qui lui manque, sinon qu'il attend. */
export const waits = (g: Guest) => (g.person ? 'Dans l’émission' : g.cam && g.mic ? 'Attend, image et son bons' : g.cam ? 'Règle son micro' : g.mic ? 'Règle sa caméra' : 'Règle son image et son micro');
/** Son image : en direct s'il a un canal, sinon la dernière que Call a vue. */
export function Far({ w, g }: { w: State; g: Guest }) {
  const live = seen(w, g.input);
  const [n, turn] = useState(0);
  useEffect(() => {
    if (live || !g.snap) return;
    const t = setInterval(() => turn((x) => x + 1), 2000);
    return () => clearInterval(t);
  }, [live, g.snap]);
  return live ? <Eye id={g.input} /> : <div className="pic">{g.snap && <img src={here(`/api/guests/${g.id}/snap?${n}`)} alt="" />}</div>;
}
export const enter = (g: Guest, on: boolean) => post(`/api/guests/${g.id}`, { in: on });

/** Le plan large, choisi comme une personne. */
const WIDE = 'large';
const SIZES: [Size, string][] = [['tight', 'Serré'], ['mid', 'Poitrine'], ['loose', 'Taille']];

/* 4. À chacun sa caméra, et son cadre. */
function Cams({ w, s, can, end, go, who, pick }: Step) {
  const l = here1(s);
  const cams = camerasOf(w);
  const wide = wideOf(w, s);
  const may = can('studio.people');
  const big = who === WIDE;
  const p = big ? undefined : (l.find((x) => x.id === who) ?? l[0]);
  const [large, setLarge] = useState('');
  const cam = big ? (wide.find((i) => i.id === large) ?? wide[0]) : cams.find((i) => i.id === p?.cam);
  const called = (id: string) => { const i = cams.find((c) => c.id === id); return i ? short(w, i) : ''; };
  const holder = (id: string) => l.find((x) => x.cam === id);
  const says = (i: Input) => holder(i.id) ? first(holder(i.id)!.name) : wide.includes(i) ? 'Plan large' : 'Pas utilisée';
  const give = (id: string) => {
    if (!may) return;
    const was = holder(id);
    const [off, free] = [s.off.filter((x) => x !== id), s.free.map((f) => (f.cam === id ? { ...f, cam: '', frame: '' } : f)).filter((f) => f.cam || f.mic)];
    const bare = { frame: '', auto: false, size: '' as const };
    if (big) {
      setLarge(id);
      if (was || !wide.some((i) => i.id === id)) void patch(s, { off, free, people: s.people.map((x) => (x === was ? { ...x, ...bare, cam: '' } : x)) });
      return;
    }
    if (!p || p.cam === id) return;
    void patch(s, { off, free, people: s.people.map((x) => (x === p ? { ...x, ...bare, cam: id } : x === was ? { ...x, ...bare, cam: p.cam } : x)) });
  };
  const frame = (auto: boolean, size: string) => p && void api('POST', '/api/guide/framing', { who: p.id, auto, size }).catch(report);
  const auto = !!p?.auto && !!cam?.follows;
  const hand = !!cam?.moves && may && !auto;
  const does = (x: Person) => { const i = cams.find((c) => c.id === x.cam); return !i ? 'Vu au plan large' : !i.moves ? 'Caméra fixe' : x.auto && i.follows ? 'Cadre automatique' : 'Cadre manuel'; };
  return (
    <div className="tab ps">
      <TopBar module="Studio" end={end}><Steps on={3} go={go} /></TopBar>
      <div className="ps-cam"><div className="ps-l">
        <h2>{big ? (cam ? `${called(cam.id)} montre tout le plateau` : 'Quelle caméra pour le plan large ?') : !p ? '' : cam ? `${called(cam.id)} filme ${first(p.name)}` : `Quelle caméra pour ${first(p.name)} ?`}</h2>
        <div className="ps-big"><Eye id={cam?.id} ok={!!cam?.ok} big />{cam && !cam.ok && <p className="ps-no">Pas d’image</p>}{cam && <svg className="thirds" viewBox="0 0 3 3" preserveAspectRatio="none"><path d="M1 0V3M2 0V3M0 1H3M0 2H3" /></svg>}{hand && <Aim key={`${p?.id}${cam!.id}`} who={p?.id ?? ''} cam={cam!.id} />}</div>
        <div className="ps-fr">{!cam ? <small>Choisir une caméra ci-dessous</small> : !cam.moves ? <small>Caméra fixe : son cadre se règle sur place</small> : big || !cam.follows ? <small>Le cadre reste où il est posé</small> : <>
          <div className="ps-seg"><button type="button" className={auto ? 'on' : ''} disabled={!may} onClick={() => frame(true, p!.size || 'mid')}><ScanFace size={18} />Automatique</button><button type="button" className={auto ? '' : 'on'} disabled={!may} onClick={() => frame(false, p!.size ?? '')}><Move size={18} />Manuel</button></div>
          {auto && cam.follow === false ? <small className="ko">La caméra refuse le cadrage automatique</small> : auto ? <div className="ps-c">{SIZES.map(([k, n]) => <button key={k} type="button" className={(p!.size || 'mid') === k ? 'on' : ''} disabled={!may} onClick={() => frame(true, k)}>{n}</button>)}</div> : <small>Le cadre reste où il est posé</small>}</>}</div>
        <div className="ps-strip">{cams.map((i) => <button key={i.id} type="button" className={cam?.id === i.id ? 'on' : ''} disabled={!may} onClick={() => give(i.id)}><Eye id={i.id} ok={i.ok} /><b>{short(w, i)}</b><small>{says(i)}</small></button>)}</div></div>
        <aside><h3>Un gros plan par personne</h3><div className="ps-list">{l.map((x) => <button key={x.id} type="button" className={`ps-p${x === p ? ' on' : ''}`} onClick={() => pick(x.id)}><Av n={x.name} s={44} /><span><b>{first(x.name)}</b><small>{does(x)}</small></span><em className={x.cam ? '' : 'no'}>{called(x.cam) || 'Aucune'}</em></button>)}
          <button type="button" className={`ps-p wide${big ? ' on' : ''}`} onClick={() => pick(WIDE)}><span className="av" style={{ width: 44, height: 44 }}><Users size={19} /></span><span><b>Plan large</b><small>Tout le plateau</small></span><em className={wide.length ? '' : 'no'}>{wide.map((i) => short(w, i)).join(', ') || 'Aucune'}</em></button></div>
          <Room c="ps-3d" set={w.set} sits={sitsOf(s, w.set)} looks={w.lights?.on ? w.looks[w.lights.on] : null} walls={w.walls} free={false} fps={15} view={{ size: 5.6, tilt: 38, cx: 0, cy: 0.02 }} state={{ focus: p?.id, air: cam?.id, lamps: false }} /></aside></div>
      <Foot n={3} go={go}><Next onClick={() => (pick(''), go(4))}>Tester</Next></Foot>
    </div>
  );
}

const TOLD: Record<string, string> = { ok: 'Image et son bons', low: 'On l’entend mal', loud: 'Trop fort', other: 'Un autre micro réagit', mute: 'Pas de micro', dark: 'Pas d’image' };

/* 5. L'essai, l'un après l'autre : la tablette et l'écran de contrôle montrent la même caméra. */
function Try({ w, s, can, end, go, pick: choose }: Step) {
  const l = [...s.people].sort((a, b) => +b.host - +a.host || (a.seat || 99) - (b.seat || 99));
  const { who, tests } = w.guide;
  const may = can('studio.people');
  const pick = (id: string) => void (may && api('POST', '/api/guide/test', { who: id }).catch(report));
  const p = l.find((x) => x.id === who);
  const p0 = useRef(false);
  // À l'arrivée : la première personne pas encore essayée. En partant : plus personne.
  useEffect(() => {
    if (!p0.current) pick((l.find((x) => tests[x.id]?.state !== 'ok') ?? l[0])?.id ?? '');
    p0.current = true;
  }, []);
  const after = l.slice(l.findIndex((x) => x.id === who) + 1).find((x) => tests[x.id]?.state !== 'ok');
  const to = (n: number) => (pick(''), go(n));
  const t = p && tests[p.id];
  const good = t?.state === 'ok';
  const other = first(s.people.find((x) => x.id === t?.other)?.name ?? '');
  const [warn, ask] = p ? asks(p.name, t?.state, other) : ['', ''];
  const wide = wideOf(w, s)[0]?.id ?? '';
  const camOf = (x: Person) => x.cam || wide;
  const called = (x: Person) => { const i = w.inputs.find((c) => c.id === camOf(x)); return i ? (x.cam ? short(w, i) : `Plan large, ${short(w, i)}`) : 'Pas de caméra'; };
  const cam = p && camOf(p);
  const mics = w.inputs.filter((i) => i.audio && i.kind !== 'return');
  const [micFor, setMicFor] = useState('');
  // Le micro ne se choisit que s'il manque ou se trompe.
  const wrong = !!p && may && !p.remote && (micFor === p.id || t?.state === 'mute' || t?.state === 'other');
  return (
    <div className="tab ps">
      <TopBar module="Studio" end={end}><Steps on={4} go={to} /></TopBar>
      <div className="ps-t"><aside><div className="ps-list">{l.map((x) => { const k = tests[x.id]?.state; return <button key={x.id} type="button" className={`ps-p${x.id === who ? ' on' : ''}`} onClick={() => pick(x.id)}><Av n={x.name} s={44} /><span><b>{first(x.name)}</b><small className={k && k !== 'ok' && k !== 'wait' ? 'ko' : ''}>{k && k !== 'ok' && k !== 'wait' ? TOLD[k] : called(x)}</small></span>{k === 'ok' ? <Check size={20} className="okk" /> : x.id === who && <Mic size={18} />}</button>; })}</div>
        {p && <div className="ps-mon"><h3><Monitor size={15} />Sur l’écran de contrôle</h3><div><Eye id={cam} ok={seen(w, cam)} /><span>{p.name}</span></div></div>}</aside>
        <div className="ps-big"><Eye id={cam} ok={seen(w, cam)} big /><div className="shade" />{p && <span className="ps-tag"><Video size={16} />{called(p)}</span>}
          {p && !p.remote && <B c="glass ps-re" onClick={() => (choose(p.id), to(3))}>Régler le cadre</B>}
          {p && <div className="ask">{warn && <p>{warn}</p>}<h2 className={good ? 'ok' : ''}>{good && <Check size={34} strokeWidth={2.4} />}{ask}</h2>
            {wrong && <div className="ps-mic"><Mic size={17} /><Dropdown value={p.mic} placeholder="Choisir son micro" options={mics.map((i) => ({ value: i.id, label: i.name }))} onChange={(mic) => (setMicFor(p.id), void put(s, p.id, { mic, channel: 0 }))} />{p.mic && <Dropdown value={String(p.channel)} options={['Tous les canaux', ...Array.from({ length: 8 }, (_, i) => `Canal ${i + 1}`)].map((n, i) => ({ value: String(i), label: n }))} onChange={(c) => void put(s, p.id, { channel: +c })} />}</div>}
            {p.mic && <Level id={p.id} good={good} />}</div>}</div></div>
      <Foot n={4} go={to}>{!good && p && <B c="soft" onClick={() => (after ? pick(after.id) : to(5))}>Passer {first(p.name)}</B>}<Next off={!!p && !good} onClick={() => (after ? pick(after.id) : to(5))}>{after ? `Suivant : ${first(after.name)}` : 'Tournage'}</Next></Foot>
    </div>
  );
}

/* 6. On vérifie d'un coup d'œil, et on tourne. */
function Ready({ w, s, can, airs, end, go }: Step) {
  const [live, setLive] = useState(false);
  const [sure, setSure] = useState(false);
  const casts = w.casts ?? [];
  const on = live && casts.length > 0;
  const start = async (force = false): Promise<void> => {
    setSure(false);
    try {
      await api('POST', '/api/guide/count', { live: on, force });
    } catch (e) {
      if ((e as Error).message !== 'the server is busy') return report(e);
      if (await confirmDialog({ title: 'Serveur très chargé', message: 'Commencer peut gêner ce qui tourne déjà.', confirm: 'Commencer quand même' })) return start(true);
    }
  };
  const why = !can('studio.run') ? 'Vous ne pouvez pas lancer le tournage' : !airs ? 'Cette tablette n’est pas un poste qui a l’antenne' : !w.programme.format ? 'Aucune caméra n’a d’image' : w.disk.full ? 'Le disque est plein' : '';
  const called = (id: string) => { const i = w.inputs.find((c) => c.id === id); return i ? short(w, i) : ''; };
  const shots: [string, string, string][] = [
    ...s.people.filter((p) => p.cam).map((p) => [p.id, first(p.name), p.cam] as [string, string, string]),
    ...wideOf(w, s).map((i) => [i.id, 'Plan large', i.id] as [string, string, string]),
    ...Object.keys(s.sources).filter((id) => called(id)).map((id) => [id, called(id), id] as [string, string, string]),
  ];
  const n = s.people.length;
  const scenes = w.lights?.scenes ?? [];
  return (
    <div className="tab ps">
      <TopBar module="Studio" end={end}><Steps on={5} go={go} bare={s.quick && !s.minutes && !Object.keys(w.guide.tests).length} /></TopBar>
      <div className="ps-go"><div className="ps-l1"><h2>{s.name}</h2><p>{s.minutes ? minutes(s.minutes) : 'Durée libre'}, {n} {n > 1 ? 'personnes' : 'personne'}</p>
        <div className={`ps-g${shots.length > 4 ? ' many' : ''}`}>{shots.map(([k, a, id]) => <figure key={k}><Eye id={id} ok={seen(w, id)} /><figcaption><b>{a}</b><small>{a === called(id) ? '' : called(id)}</small></figcaption></figure>)}</div></div>
        <div className="ps-l2"><div className="ps-seg"><button type="button" className={on ? '' : 'on'} onClick={() => setLive(false)}>Enregistré</button><button type="button" className={on ? 'on' : ''} disabled={!casts.length} title={casts.length ? undefined : 'Aucune sortie réseau reliée au programme dans le Routage'} onClick={() => setLive(true)}>En direct</button></div>
          <button type="button" className="shut" aria-label={on ? 'Passer en direct' : 'Commencer'} disabled={!!why} onClick={() => (on ? setSure(true) : void start())}><i /></button>
          <h3>{on ? 'Passer en direct' : 'Commencer'}</h3>{why && <p className="mute">{why}</p>}
          {scenes.length > 0 && <div className="ps-lum"><span><Lightbulb size={16} />Lumières</span><div>{scenes.map((x, i) => <button key={x.id} type="button" className={w.lights!.on === x.id ? 'on' : ''} disabled={!airs || !can('studio.lights')} onClick={() => post('/api/lights', { id: x.id })}><Mood i={i} s={26} />{x.name}</button>)}</div></div>}</div></div>
      <Foot n={5} go={go} />
      {sure && <div className="veil" onClick={(e) => e.target === e.currentTarget && setSure(false)}><div className="mbox" role="dialog" aria-modal="true"><h2>Passer en direct sur {casts.join(', ')} ?</h2><p>Le public vous verra à la fin du décompte.</p><div><B c="soft" onClick={() => setSure(false)}>Annuler</B><B c="rouge" onClick={() => void start()}>Passer en direct</B></div></div></div>}
    </div>
  );
}

function Count({ at, live, stop }: { at: number; live: boolean; stop: () => void }) {
  const [, tick] = useState(0);
  useEffect(() => {
    const t = setInterval(() => tick((n) => n + 1), 100);
    return () => clearInterval(t);
  }, []);
  return <div className="tab count"><Eye id="pgm" soft c="bg dim" /><b>{Math.max(1, Math.ceil((at - now()) / 1000))}</b><span>{live ? 'En direct dans un instant' : 'On commence'}</span><B c="glass" onClick={stop}>Annuler</B></div>;
}

export function Journey(t: Trip) {
  const { w, can } = t;
  const s = w.show;
  const [step, setStep] = useState(() => (w.guide.who ? 4 : 0));
  const [who, pick] = useState('');
  const [d, setD] = useState<Draft | null>(null);
  const [take, setTake] = useState(() => location.hash.match(/^#relire=(\w+)$/)?.[1] ?? '');
  const was = useRef(w.roll);
  useAwake();
  useNow();
  // Le tournage vient de finir : on le relit.
  useEffect(() => {
    if (was.current && !w.roll) {
      if (was.current.guided && can('studio.files.finish')) setTake(was.current.id);
    }
    // Lancé d'ailleurs (un Stream Deck) pendant un essai : à la fin, l'essai ne reprend pas tout seul.
    if (was.current || w.roll) setStep(0);
    was.current = w.roll;
  }, [w.roll?.id]);
  const undo = () => void api('DELETE', '/api/guide/count').catch(report);
  const over = () => {
    setTake('');
    if (location.hash) history.replaceState(null, '', location.pathname);
  };
  // Revenir aux détails : ceux de l'émission ouverte.
  const go = (n: number) => {
    if (n === 1 && s) setD({ id: s.id, plan: '', name: s.name, people: Math.max(1, here1(s).length), minutes: s.minutes, sources: s.sources });
    setStep(n);
  };
  const right = () => void api('POST', '/api/guide/now').then(() => setStep(5), report);
  const p = { ...t, s: s!, go, who, pick };
  return (
    <div className="jr st-dark">
      {w.guide.count && !(w.roll && w.guide.count.at <= now()) ? <Count {...w.guide.count} stop={undo} />
        : w.roll && s ? <Shoot {...t} s={s} />
        : take ? <Review {...t} id={take} onClose={over} />
        : w.power.mode === 'starting' ? <Starting {...t} /> : w.power.mode === 'ending' ? <Ending {...t} />
        : w.power.mode === 'off' ? <Rest {...t} />
        : step === 1 && d ? <Details {...t} go={go} d={d} set={setD} done={(id) => (setD({ ...d, id }), pick(''), setStep(2))} />
        : !s || step < 2 ? <Pick {...t} start={(x) => (setD(x), setStep(1))} resume={setTake} right={right} />
        : step === 2 ? <Seats {...p} /> : step === 3 ? <Cams {...p} /> : step === 4 ? <Try {...p} /> : <Ready {...p} />}
    </div>
  );
}
