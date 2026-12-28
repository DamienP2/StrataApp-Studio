// Le parcours du journaliste, sur une tablette : l'émission, les invités, le test, le tournage, puis la relecture.
import { useEffect, useRef, useState } from 'react';
import { Dropdown, Modal, Switch, TopBar, confirmDialog, toast } from '@strata/ui';
import { ArrowLeft, ArrowRight, Check, Copy, Lightbulb, Link2, Mic, Minus, Pencil, Plus, Search, Zap } from 'lucide-react';
import { api, here, report } from '../api';
import { ShowDialog } from '../Prepare';
import type { Guest, Person, Place, Right, Show, State } from '../types';
import { hm, now, useNow } from '../util';
import { Mood, named, post } from '../bits';
import { Room, label, sitsOf } from '../Room';
import { Av, B, Eye, Level, Steps, asks, first, minutes, useAwake, useWide } from './parts';
import { Aim } from './Aim';
import { Ending, Rest, Starting, coming } from './Power';
import { Review } from './Review';
import { Shoot } from './Shoot';
import './guide.css';

export interface Trip { w: State; can: (r: Right) => boolean; airs: boolean; place: string; end: React.ReactNode }
type Go = (n: number) => void;

const NEW: Person = { id: '', name: '', role: '', host: false, remote: false, cam: '', mic: '', channel: 0, invite: '' };
const same = (a: string, b: string) => a.trim().toLowerCase() === b.trim().toLowerCase();
const seen = (w: State, cam?: string | null) => !!w.inputs.find((i) => i.id === cam)?.ok;
const plate = (p: Person): Place => ({ cam: p.cam, mic: p.mic, channel: p.channel, frame: p.frame });

/** Ce qui change à table, tout ensemble. */
const seat = (s: Show, b: Partial<Show>) => api('PATCH', `/api/shows/${s.id}`, b).then(() => true, (e) => (report(e), false));
const leave = (s: Show, p: Person): Partial<Show> => ({ people: s.people.filter((x) => x.id !== p.id), free: !p.remote && (p.cam || p.mic) ? [...s.free, plate(p)] : s.free });

function Home({ w, can, end, place, go, resume }: Trip & { go: Go; resume: (id: string) => void }) {
  const [fresh, setFresh] = useState(false);
  const shows = w.shows.filter((s) => !s.quick).sort((a, b) => b.last - a.last);
  const x = coming(w);
  const d = x && w.day[x.id];
  const long = d && d.end > d.start ? Math.round((d.end - d.start) / 60000) : x?.minutes;
  const open = async (id: string, min?: number) => {
    try {
      if (id !== w.show?.id) await api('POST', `/api/shows/${id}/open`);
      const s = w.shows.find((y) => y.id === id);
      if (min && s && s.minutes !== min && can('studio.people')) await api('PATCH', `/api/shows/${id}`, { minutes: min });
      go(1);
    } catch (e) {
      report(e);
    }
  };
  const may = (id: string) => id === w.show?.id || can('studio.shows');
  const rest = shows.filter((s) => s.id !== x?.id).slice(0, 4);
  const right = () => void api('POST', '/api/guide/now').then(() => go(3), report);
  const now1 = can('studio.run') && w.inputs.length > 0 && <B c="glass lg" onClick={right}><Zap size={18} />Tourner maintenant</B>;
  const late = can('studio.files.finish') ? w.review.find((r) => r.state !== 'ok') : undefined;
  return (
    <div className="tab">
      <Eye id={x?.id === w.show?.id ? 'pgm' : x?.cam} ok={x?.id === w.show?.id ? w.programme.alive : seen(w, x?.cam)} soft c="bg right" />
      <TopBar module="Studio" end={end}><Steps on={0} /></TopBar>
      <div className="home">
        {x ? (
          <div className="lead">
            <span className="over">{d ? `Aujourd’hui, ${hm(d.start)}` : 'Émission'}</span><h1>{x.name}</h1>
            <dl>
              <div><dt>Durée</dt><dd>{minutes(long!)}</dd></div>
              {x.people.length > 0 && <div><dt>Plateau</dt><dd><span className="stack">{x.people.slice(0, 7).map((n, i) => <Av key={i} n={n} s={32} />)}</span></dd></div>}
            </dl>
            <div className="go"><B c="main lg" off={!may(x.id)} onClick={() => void open(x.id, d && long)}>Préparer<ArrowRight size={19} /></B>{now1}</div>
            {late && <B c="link" onClick={() => resume(late.id)}>{late.state === 'busy' ? 'Voir' : 'Relire'} {late.name.replace(/ \d{4}-\d\d-\d\d$/, '')}, {hm(late.at)}</B>}
          </div>
        ) : <div className="lead"><h1>{place}</h1><p className="mute gap">Aucune émission</p><div className="go">{can('studio.shows') && <B c="main lg" onClick={() => setFresh(true)}><Plus size={18} />Nouvelle émission</B>}{now1}</div></div>}
        {(rest.length > 0 || (x && can('studio.shows'))) && <div className="more"><header><h3>Autres émissions</h3>{can('studio.shows') && <B c="link" onClick={() => setFresh(true)}><Plus size={17} />Nouvelle</B>}</header>
          <div>{rest.map((s) => <button key={s.id} type="button" disabled={!may(s.id)} onClick={() => void open(s.id)}><Eye id={s.cam} ok={seen(w, s.cam)} soft /><span><b>{s.name}</b><small>{minutes(s.minutes)}</small></span></button>)}</div></div>}
      </div>
      {fresh && <ShowDialog w={w} onClose={() => setFresh(false)} />}
    </div>
  );
}

function PersonBox({ w, s, p, can, onClose }: { w: State; s: Show; p: Person; can: Trip['can']; onClose: () => void }) {
  const [v, setV] = useState(p);
  const [to, setTo] = useState('');
  const set = (b: Partial<Person>) => setV((x) => ({ ...x, ...b }));
  const cam = (id: string) => w.inputs.find((i) => i.id === id)?.name ?? 'plan large';
  const spots = [...s.people.filter((x) => !x.remote && x.id !== p.id).map((x) => ({ value: x.id, label: `Celle de ${x.name}` })), ...s.free.map((f, i) => ({ value: `#${i}`, label: `Place libre, ${cam(f.cam)}` }))];
  const save = async () => {
    if (!v.name.trim()) return;
    let [people, free] = [s.people.map((x) => (x.id === p.id ? v : v.host ? { ...x, host: false } : x)), s.free];
    if (to.startsWith('#')) {
      const i = +to.slice(1);
      people = people.map((x) => (x.id === p.id ? { ...x, ...free[i] } : x));
      free = free.flatMap((f, k) => (k !== i ? [f] : p.cam || p.mic ? [plate(p)] : []));
    } else if (to) {
      const o = s.people.find((x) => x.id === to)!;
      people = people.map((x) => (x.id === p.id ? { ...x, ...plate(o) } : x.id === to ? { ...x, ...plate(p) } : x));
    }
    if (await seat(s, { people, free })) onClose();
  };
  const drop = async () => {
    const off = p.invite ? 'Son lien ne marchera plus.' : undefined;
    if (!(await confirmDialog({ title: `Retirer ${p.name} ?`, message: off, confirm: 'Retirer', danger: true }))) return;
    if (p.invite) return void api('DELETE', `/api/shows/${s.id}/invites/${p.id}`).then(onClose, report);
    if (await seat(s, leave(s, p))) onClose();
  };
  const copy = () => api<{ link: string }>('GET', `/api/shows/${s.id}/invites/${p.id}`).then((r) => give(r.link), report);
  return (
    <Modal title={p.name} onClose={onClose} onSubmit={() => void save()} footer={<>{(!p.invite || can('studio.invite')) && <button type="button" className="btn red" onClick={() => void drop()}>Retirer</button>}<span className="sp" /><button type="button" className="btn" onClick={onClose}>Annuler</button><button type="button" className="btn pri" disabled={!v.name.trim()} onClick={() => void save()}>Enregistrer</button></>}>
      <div className="mdl">
        <div className="fl"><span>Nom</span><input className="inp" value={v.name} maxLength={60} onChange={(e) => set({ name: e.target.value })} /></div>
        <div className="fl"><span>Fonction</span><input className="inp" value={v.role} maxLength={80} onChange={(e) => set({ role: e.target.value })} /></div>
        {!p.remote && spots.length > 0 && <div className="fl"><span>Place</span><Dropdown value={to} options={[{ value: '', label: 'La sienne' }, ...spots]} onChange={setTo} /></div>}
        {p.invite && can('studio.invite') && <button type="button" className="btn" onClick={() => void copy()}><Link2 size={15} />Copier son lien</button>}
        <Switch checked={v.host} onChange={(host) => set({ host })} label="Mène l’émission" />
      </div>
    </Modal>
  );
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

const Row = ({ n, sub, end }: { n: string; sub: string; end: React.ReactNode }) => <div className="ln"><Av n={n} /><span><b>{n}</b>{sub && <small>{sub}</small>}</span>{end}</div>;

function Guests({ w, s, can, airs, end, go }: Trip & { s: Show; go: Go }) {
  const [q, setQ] = useState('');
  const [who, setWho] = useState('');
  const [box, setBox] = useState('');
  const [invite, setInvite] = useState(false);
  const find = useRef<HTMLInputElement>(null);
  const may = can('studio.people');
  const wide = useWide();
  const sits = sitsOf(s, w.set, may);
  const name = (id: string) => (id ? named(w, id) || 'Plus là' : 'Aucun');
  const away = s.people.filter((p) => p.remote);
  const calls = w.guests.list.filter((g) => !g.person);
  const add = async (name: string, role: string) => {
    const [f, ...free] = s.free;
    if (await seat(s, { people: [...s.people, { ...NEW, name, role, ...f }], free })) setQ('');
  };
  const absent = (x: { name: string }) => !s.people.some((p) => same(p.name, x.name)) && x.name.toLowerCase().includes(q.trim().toLowerCase());
  const due = (w.day[s.id]?.people ?? []).filter(absent);
  const known = w.known.filter((k) => absent(k) && !due.some((d) => same(d.name, k.name)));
  const role = (x: string) => w.known.find((k) => same(k.name, x))?.role ?? '';
  const exact = !q.trim() || [...due, ...known, ...s.people].some((x) => same(x.name, q));
  const p = s.people.find((x) => x.id === who) ?? s.people.find((x) => x.host) ?? s.people[0];
  const edited = s.people.find((x) => x.id === box);
  const pick = (id: string) => (id.startsWith('#') ? find.current?.focus() : setWho(id));
  const over = (id: string) => {
    if (id.startsWith('#')) return <button type="button" className="s3d-tag add" title="Place libre" aria-label="Place libre" onClick={() => pick(id)}><Plus size={16} /></button>;
    return label(p?.id === id, first(s.people.find((x) => x.id === id)?.name ?? ''), undefined, () => pick(id));
  };
  const plus = (name: string, r: string) => may && <button type="button" className="ic" title={`Ajouter ${name}`} aria-label={`Ajouter ${name}`} onClick={() => void add(name, r)}><Plus size={18} /></button>;
  return (
    <div className="tab g3">
      <TopBar module="Studio" end={end}><Steps on={1} go={go} /></TopBar>
      <Room c="full" set={w.set} sits={sits} looks={w.lights?.on ? w.looks[w.lights.on] : null} walls={w.walls} view={wide ? { size: 5, tilt: 31, cx: -0.17, cy: 0.03 } : { size: 4.2, tilt: 31, cx: 0, cy: -0.22 }} state={{ focus: p?.id, lamps: false }} names={over} onPick={(h) => h?.kind === 'seat' && pick(h.id)} />
      <h2 className="q3">Qui est là ?</h2>
        <aside className="sd3">
          {p && <section className="cur"><div className="ln"><Av n={p.name} s={46} /><span><b>{p.name}</b><small>{p.role}</small></span>{may && <button type="button" className="ic" title="Modifier" aria-label={`Modifier ${p.name}`} onClick={() => setBox(p.id)}><Pencil size={17} /></button>}</div>
            <div className="kv"><span>Caméra</span><b>{name(p.cam)}</b><span>Micro</span><b>{name(p.mic)}</b></div></section>}
          {may && <label className="find"><Search size={17} /><input ref={find} value={q} maxLength={60} placeholder="Chercher ou écrire un nom" onChange={(e) => setQ(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && q.trim() && !exact && void add(q, '')} /></label>}
          {!exact && <Row n={q.trim()} sub="Nouvelle personne" end={plus(q.trim(), '')} />}
          {!q && (away.length > 0 || calls.length > 0 || can('studio.invite')) && <section><h3>À distance</h3>{calls.map((g) => <div key={g.id} className="far1"><Far w={w} g={g} /><div><span><b>{g.name}</b><small>{waits(g)}</small></span>{can('studio.guests') && airs && <B c="main sm" off={!w.guests.linked} title={w.guests.linked ? undefined : 'Aucun canal de Call relié à ce studio dans le Routage'} onClick={() => enter(g, true)}>Faire entrer</B>}</div></div>)}{away.map((x) => <button key={x.id} type="button" className="who" disabled={!may} onClick={() => setWho(x.id)}><Row n={x.name} sub={x.role} end={seen(w, x.cam) ? <span className="st ok">Connecté</span> : <span className="st">Attendu</span>} /></button>)}{can('studio.invite') && <B c="link" onClick={() => setInvite(true)}><Link2 size={17} />Inviter par un lien</B>}</section>}
          {due.length > 0 && <section><h3>Prévus aujourd’hui</h3>{due.slice(0, 5).map((x) => <Row key={x.name} n={x.name} sub={role(x.name)} end={plus(x.name, role(x.name))} />)}</section>}
          {known.length > 0 && <section><h3>Déjà venus</h3>{known.slice(0, q ? 8 : 5).map((x) => <Row key={x.name} n={x.name} sub={x.role} end={plus(x.name, x.role)} />)}</section>}
        </aside>
      <footer className="ft ab"><B c="soft" onClick={() => go(0)}><ArrowLeft size={18} />Retour</B><i /><B c="main" off={!s.people.length} onClick={() => go(2)}>Tester<ArrowRight size={18} /></B></footer>
      {edited && <PersonBox key={edited.id} w={w} s={s} p={edited} can={can} onClose={() => setBox('')} />}
      {invite && <InviteBox s={s} onClose={() => setInvite(false)} />}
    </div>
  );
}

const TOLD: Record<string, string> = { ok: 'Image et son bons', low: 'On l’entend mal', loud: 'Trop fort', other: 'Un autre micro réagit', mute: 'Pas de micro', dark: 'Pas d’image' };

function Try({ w, s, can, end, go }: Trip & { s: Show; go: Go }) {
  const l = [...s.people].sort((a, b) => +b.host - +a.host);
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
  const next = () => {
    const i = l.findIndex((x) => x.id === who);
    const n = l.slice(i + 1).find((x) => tests[x.id]?.state !== 'ok');
    if (n) return pick(n.id);
    pick('');
    go(3);
  };
  const to = (n: number) => (pick(''), go(n));
  const t = p && tests[p.id];
  const good = t?.state === 'ok';
  const other = first(s.people.find((x) => x.id === t?.other)?.name ?? '');
  const [warn, ask] = p ? asks(p.name, t?.state, other) : ['', ''];
  const cam = p && (p.cam || (w.cams ?? []).find((c) => !s.people.some((x) => x.cam === c)));
  return (
    <div className="tab">
      <TopBar module="Studio" end={end}><Steps on={2} go={to} /></TopBar>
      <div className="tst">
        <ol>{l.map((x) => { const k = tests[x.id]?.state; return <li key={x.id}><button type="button" className={`${x.id === who ? 'on' : ''} ${k === 'ok' ? 'ok' : k && k !== 'wait' ? 'bad' : ''}`} onClick={() => pick(x.id)}><Av n={x.name} s={44} /><span><b>{first(x.name)}</b><small>{(k && TOLD[k]) || (x.id === who ? 'On l’écoute' : 'À tester')}</small></span>{k === 'ok' ? <Check size={19} strokeWidth={2.2} /> : x.id === who && <Mic size={18} />}</button></li>; })}</ol>
        <div className="scene"><Eye id={cam} ok={seen(w, cam)} big /><div className="shade" />{p && <div className="ask">{warn && <p>{warn}</p>}<h2 className={good ? 'ok' : ''}>{good && <Check size={34} strokeWidth={2.4} />}{ask}</h2>{p.mic && <Level id={p.id} good={good} />}</div>}{p && may && w.inputs.find((i) => i.id === p.cam)?.moves && <Aim key={p.id} />}</div>
      </div>
      <footer className="ft"><B c="soft" onClick={() => to(1)}><ArrowLeft size={18} />Retour</B><i />{!good && p && <B c="soft" onClick={next}>Passer {first(p.name)}</B>}<B c="main" off={!!p && !good} onClick={next}>Continuer<ArrowRight size={18} /></B></footer>
    </div>
  );
}

const list = (l: string[]) => (l.length ? l.map(first).join(', ') : 'Personne');

function Ready({ w, s, can, airs, end, go }: Trip & { s: Show; go: Go }) {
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
  const why = !can('studio.run') ? 'Tu ne peux pas lancer le tournage' : !airs ? 'Cette tablette n’est pas un poste qui a l’antenne' : !w.programme.format ? 'Aucune caméra n’a d’image' : w.disk.full ? 'Le disque est plein' : '';
  const min = (n: number) => void seat(s, { minutes: Math.max(5, Math.min(600, n)) });
  const step = can('studio.people');
  return (
    <div className="tab">
      <Eye id="pgm" ok={w.programme.alive} soft c="bg dim" />
      <TopBar module="Studio" end={end}><Steps on={3} go={go} bare={s.quick} /></TopBar>
      <div className="rdy">
        <div className="seg"><button type="button" className={on ? '' : 'on'} onClick={() => setLive(false)}>Enregistré</button><button type="button" className={on ? 'on' : ''} disabled={!casts.length} title={casts.length ? undefined : 'Aucune sortie réseau reliée au programme dans le Routage'} onClick={() => setLive(true)}>En direct</button></div>
        <button className="shut" type="button" aria-label={on ? 'Passer en direct' : 'Commencer'} disabled={!!why} onClick={() => (on ? setSure(true) : void start())}><i /></button>
        <h2>{on ? 'Passer en direct' : 'Commencer'}</h2>{why && <p className="mute">{why}</p>}
        {w.lights && w.lights.scenes.length > 0 && <div className="lums"><span><Lightbulb size={16} />Lumières</span>{w.lights.scenes.map((x, i) => <button key={x.id} type="button" className={w.lights!.on === x.id ? 'on' : ''} disabled={!airs || !can('studio.lights')} onClick={() => post('/api/lights', { id: x.id })}><Mood i={i} s={34} />{x.name}</button>)}</div>}
        <div className="facts">
          <div><small>Émission</small><b>{s.name}</b></div>
          <div><small>Durée prévue</small><b className="dur">{step && <button type="button" aria-label="Moins" onClick={() => min(s.minutes - 5)}><Minus size={15} /></button>}{minutes(s.minutes)}{step && <button type="button" aria-label="Plus" onClick={() => min(s.minutes + 5)}><Plus size={15} /></button>}</b></div>
          <div><small>Plateau</small><b>{list(s.people.filter((p) => !p.remote).map((p) => p.name))}</b></div>
          {s.people.some((p) => p.remote) && <div><small>À distance</small><b>{list(s.people.filter((p) => p.remote).map((p) => p.name))}</b></div>}
          {on && <div><small>Diffusion</small><b>{casts.join(', ')}</b></div>}
        </div>
      </div>
      <div className="bk"><B c="soft" onClick={() => go(s.quick ? 0 : 2)}><ArrowLeft size={18} />Retour</B></div>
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
  const [step, setStep] = useState(() => (w.guide.who ? 2 : 0));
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
  const p = { ...t, s: s!, go: setStep };
  return (
    <div className="jr st-dark">
      {w.guide.count && !(w.roll && w.guide.count.at <= now()) ? <Count {...w.guide.count} stop={undo} />
        : w.roll && s ? <Shoot {...t} s={s} />
        : take ? <Review {...t} id={take} onClose={over} />
        : w.power.mode === 'starting' ? <Starting {...t} /> : w.power.mode === 'ending' ? <Ending {...t} />
        : w.power.mode === 'off' ? <Rest {...t} />
        : !s || step === 0 ? <Home {...t} go={setStep} resume={setTake} />
        : step === 1 ? <Guests {...p} /> : step === 2 ? <Try {...p} /> : <Ready {...p} />}
    </div>
  );
}
