// Le contrôle d'un studio (`/<studio>/control`) : une page par action, de l'allumage au dernier fichier.
import { useEffect, useRef, useState, type ReactNode } from 'react';
import { Plus, Power, Smartphone } from './icons';
import { useAwake } from '../guide/parts';
import { placedLamps } from '../plateau/set';
import type { View } from '../plateau/plateau';
import { Room, sitsOf } from '../Room';
import type { Show as Doc, State } from '../types';
import { hm, now, useNow } from '../util';
import * as B from './begin';
import * as H from './dress';
import { CHAIN, CHAPS, pages, root, START } from './flow';
import * as I from './image';
import { ask, Asking, C, cx, first, local, Logo, send, useShow, type Ctx, type Flow } from './kit';
import * as S from './shoot';
import { useStudio } from './studio';
import * as V from './videos';

const kept = (id: string): Flow => {
  try {
    return { ...START, ...JSON.parse(localStorage.getItem(`parcours ${id}`) ?? '{}') };
  } catch {
    return START;
  }
};

/** Le studio décide de la page : éteint, il attend ; pendant le tournage, rien d'autre. */
function forced(w: State, f: Flow, stop: boolean): string {
  if (w.guide.count && !(w.roll && w.guide.count.at <= now())) return 'decompte';
  if (w.roll) return w.show ? (stop ? 'terminer' : 'antenne') : '';
  if (['fichiers', 'fin'].includes(f.at) && f.take) return f.at;
  if (w.power.mode === 'off') return 'accueil';
  if (w.power.mode === 'starting') return 'allumage';
  if (w.power.mode === 'ending') return 'extinction';
  return '';
}

export function Control() {
  const { me, w, up, why, base, fresh } = useStudio();
  const [f, setF] = useState<Flow | null>(null);
  const flow = useRef<Flow>(START);
  const [stop, setStop] = useState(false);
  const [sel, setSel] = useState('');
  const [lamp, setLamp] = useState('');
  const mode = useRef('');
  /** `bk` : on revient en arrière. */
  const way = useRef('');
  useAwake();
  // La lumière part du doigt.
  useEffect(() => {
    const hit = (e: PointerEvent) => {
      const b = (e.target as HTMLElement).closest?.('button');
      if (!b) return;
      const r = b.getBoundingClientRect();
      b.style.setProperty('--mx', `${e.clientX - r.left}px`);
      b.style.setProperty('--my', `${e.clientY - r.top}px`);
      b.classList.remove('hit');
      void b.offsetWidth;
      b.classList.add('hit');
    };
    addEventListener('pointerdown', hit, true);
    return () => removeEventListener('pointerdown', hit, true);
  }, []);
  const set = (b: Partial<Flow>) => {
    flow.current = { ...flow.current, ...b };
    setF(flow.current);
    localStorage.setItem(`parcours ${me?.studio}`, JSON.stringify(flow.current));
  };
  useEffect(() => {
    if (me) (document.title = base?.place ?? 'Studio'), (flow.current = kept(me.studio)), setF(flow.current);
  }, [me?.studio]);
  useEffect(() => {
    if (!w || !f) return;
    const had = mode.current;
    mode.current = w.power.mode;
    // Il vient de s'allumer : on commence par l'essai. Éteint, tout est à refaire.
    if (had === 'starting' && w.power.mode === 'on') set({ ...START, at: 'tests' });
    else if (w.power.mode === 'off' && !['accueil', 'fichiers', 'fin'].includes(f.at)) set({ ...START, at: 'accueil' });
    else if (w.power.mode === 'on' && f.at === 'accueil') set({ at: 'tests' });
    // Le tournage finit : ses fichiers. Lancé d'ailleurs, il passe par la même page.
    if (w.roll && f.take !== w.roll.id) set({ take: w.roll.id, at: 'fichiers', edit: false, from: f.from || 'model', show: w.show?.id ?? '' });
    if (!w.roll && stop) setStop(false);
    // Une autre émission a été ouverte ailleurs.
    if (!w.roll && f.from && f.show && w.show?.id !== f.show && !['tests', 'confirmer', 'emission', 'nom', 'fichiers', 'fin'].includes(f.at)) set({ ...START });
  }, [w, f]);

  if (!w || !f || !base) return <div className="app"><p className="wait1">{up ? '' : why}</p></div>;
  const must = forced(w, f, stop);
  // En retouche, toutes les pages existent, même celles qu'une émission connue saute.
  const list = pages(w, f.edit ? { ...f, from: 'new' } : f);
  const known = list.some((x) => x[0] === f.at) || ['fichiers', 'fin'].includes(f.at);
  const at = must || (known && !['fichiers', 'fin'].includes(f.at) ? f.at : f.from && w.show ? 'pret' : 'emission');
  const pos = list.findIndex((x) => x[0] === at);
  const to = (id: string, b: Partial<Flow> = {}) => {
    if (id === 'places') setSel('');
    if (id === 'ambiance') setLamp('');
    const l = pages(w, flow.current).map((x) => x[0]);
    way.current = l.indexOf(id) >= 0 && l.indexOf(id) < l.indexOf(at) ? 'bk' : '';
    set({ ...b, at: id });
  };
  const next = () => void fresh().then((n) => {
    const g = flow.current;
    // L'émission du parcours est celle qu'on vient d'ouvrir.
    if (g.from && ['emission', 'nom'].includes(at)) set({ show: n.show?.id ?? '' });
    const l = pages(n, g.edit ? { ...g, from: 'new' } : g);
    const p = l.findIndex((x) => x[0] === at);
    const to1 = p < 0 ? 'pret' : (l[p + 1]?.[0] ?? 'pret');
    if (g.edit && !CHAIN[root(at)]?.includes(root(to1))) return to('pret', { edit: false });
    to(to1);
  }, () => {});
  const nb = ['accueil', 'allumage', 'extinction', 'tests', 'confirmer', 'emission', 'decompte', 'antenne', 'terminer', 'fichiers', 'fin'].includes(at);
  const prev = list[pos - 1]?.[0];
  const back = f.edit ? () => to('pret', { edit: false }) : nb || !prev ? undefined : () => to(prev);
  const say = (k: string, v: boolean) => set({ said: { ...flow.current.said, [k]: v } });
  const bare = f.bare && !f.edit;
  const x: Ctx = { ...base, f, set, say, bare, nil: bare && !f.said[`p:${at}`], did: () => void (flow.current.said[`p:${at}`] || say(`p:${at}`, true)), go: (id) => to(id, { edit: at === 'pret' }), next, back };
  const [k, ni] = at.split('-');
  const i = +(ni ?? 0);
  const P: Record<string, () => ReactNode> = {
    accueil: () => <B.Home />, allumage: () => <B.Boot />, extinction: () => <B.Boot end />, tests: () => <B.Tests />, confirmer: () => <B.Sure />, emission: () => <B.Show />, nom: () => <B.Name />, format: () => <B.Format />, duree: () => <B.Long />, combien: () => <B.Many />, qui: () => <B.Who i={i} />, anime: () => <B.Host />, lien: () => <B.Link i={i} />, places: () => <B.Seats sel={sel} pick={setSel} />,
    ambiance: () => <I.Mood lamp={lamp} />, camera: () => <I.CamOf i={i} />, cadre: () => <I.Frame i={i} />, micro: () => <I.MicOf i={i} />, distance: () => <I.Far i={i} />,
    videos: () => <V.Videos />, choix: () => <V.Choose />, ou: () => <V.Where i={i} />, son: () => <V.Sound i={i} />, lancer: () => <V.Launch i={i} />, ecran: () => <V.Wall i={i} />,
    habillage: () => <H.Dressed />, style: () => <H.Look />, elements: () => <H.Els />, fonction: () => <H.Role i={i} />, titres: () => <H.Titles />, passage: () => <H.Passing />,
    flux: () => <S.Flux />, iso: () => <S.Isos />, enregistreurs: () => <S.Decks />, serveur: () => <S.Send />, realisation: () => <S.By />, direct: () => <S.Live />, destinations: () => <S.Dests />, modele: () => <S.Keep />,
    pret: () => <S.Ready />, decompte: () => <S.Down />, antenne: () => <S.Air stop={() => setStop(true)} />, terminer: () => <S.Stop no={() => setStop(false)} />,
    fichiers: () => <S.Files id={f.take} />, fin: () => <S.End id={f.take} fresh={() => set({ ...START })} />,
  };
  // Avant le tournage : tout arrêter là, ou éteindre.
  const may = base.airs && base.can('studio.run') && !!w.show && !!f.from;
  const giveUp = async () => (await ask({ t: 'Annuler la préparation ?', s: w.show?.quick ? 'Les réglages de cette émission sont perdus. Le studio reste allumé.' : 'L’émission garde ses réglages. Le studio reste allumé.', yes: 'Annuler la préparation', no: 'Continuer' })) && (await send('DELETE', '/api/guide/show')) && set({ ...START });
  const off = async () => (await ask({ t: 'Éteindre le studio ?', s: 'Les lumières, les caméras et le mélangeur reviennent à leur état de base.', yes: 'Éteindre' })) && B.act('off');
  const room = ['accueil', 'allumage', 'extinction', 'confirmer', 'places', 'ambiance', 'ecran'].includes(k);
  const run = ['antenne', 'decompte', 'accueil', 'allumage', 'extinction', 'fin'].includes(k);
  const chap = list[pos]?.[1] ?? 7;
  return (
    <C.Provider value={{ ...x, next: at === 'fichiers' ? () => set({ at: 'fin' }) : next }}>
      <div className={cx('app', `k-${k}`, room && 'has')}>
        {room && <Behind k={k} i={i} sel={sel} pick={setSel} lamp={lamp} light={setLamp} />}
        {k !== 'accueil' && <div className="mark"><span><Logo /><b>Strata <i>Studio</i></b></span>{base.number > 0 && <em className="out1" aria-hidden>{base.number}</em>}<b>{base.place}</b></div>}
        {!run && <header className="top"><span /><div className="prog">{CHAPS.map((n, j) => { const l = list.filter((y) => y[1] === j); const dn = l.filter((y) => list.indexOf(y) < pos).length; return <span key={n} className={j === chap ? 'on' : ''}><i><u style={{ width: `${j < chap ? 100 : j > chap ? 0 : ((dn + 1) / Math.max(1, l.length)) * 100}%` }} /></i>{j === chap && <em>{n}</em>}</span>; })}</div><span className="tend">{at !== 'fichiers' && <>{may && <button type="button" onClick={() => void giveUp()}>Annuler</button>}{base.airs && base.can('studio.power') && <button type="button" className="off" onClick={() => void off()}><Power />Éteindre</button>}</>}<Hour /></span></header>}
        <div className={cx('step', way.current)} key={at}>{P[k]?.() ?? null}</div>
        {!up && <p className="lost1">Studio ne répond pas</p>}
        {w.power.offAt && w.power.mode === 'on' && !w.roll && <div className="off1">Le studio va s’éteindre à {hm(w.power.offAt)}<button type="button" onClick={() => void send('POST', '/api/power', { what: 'stay' })}>Rester allumé</button></div>}
        <Asking />
      </div>
      <div className="tourne"><Smartphone />Tournez l’appareil</div>
    </C.Provider>
  );
}
const Hour = () => <time>{hm(useNow())}</time>;

/** Le plateau, derrière les pages : on y assoit chacun, on y touche un projecteur. */
function Behind({ k, i, sel, pick, lamp, light }: { k: string; i: number; sel: string; pick: (id: string) => void; lamp: string; light: (id: string) => void }) {
  const x = useShow() as Ctx & { s: Doc | null };
  const { w, s, put, f, set } = x;
  const seats = k === 'places' && s;
  // Seuls ceux qu'on a placés sont à table.
  const table = seats && { ...s, people: s.people.filter((p) => B.sat(x, p.id)) };
  const VIEW: Record<string, Partial<View>> = {
    accueil: { turn: 40, tilt: 24, size: 5, cx: -0.42, cy: 0 }, allumage: { turn: 48, tilt: 27, size: 4.6, cx: 0, cy: -0.05 }, extinction: { turn: 48, tilt: 27, size: 4.6, cx: 0, cy: -0.05 }, confirmer: { turn: 56, tilt: 30, size: 4.4, cx: 0, cy: 0 },
    places: { turn: 45, tilt: 40, size: 5.3, cx: 0, cy: 0.12 }, ambiance: { turn: 45, tilt: 25, size: 7.9, cx: -0.02, cy: 0.07 }, ecran: { size: 5.6, cx: 0.05, cy: 0.2, tilt: 20, ...face(w, i) },
  };
  const sit = (n: number) => {
    const p = s?.people.find((x) => x.id === sel);
    if (!s || !p) return;
    const o = s.people.find((x) => x !== p && !x.remote && x.seat === n);
    if (x.bare) {
      // Celui qu'on déloge sans rien lui rendre est à replacer.
      const said: Record<string, boolean> = { ...f.said, [`seat ${p.id}`]: true };
      if (o && !B.sat(x, p.id)) said[`seat ${o.id}`] = false;
      set({ said });
      pick(local(s).find((y) => !said[`seat ${y.id}`])?.id ?? '');
    }
    if (p.seat === n) return;
    // La caméra et le micro vont avec la place.
    const plate = (x: typeof p) => ({ cam: x.cam, mic: x.mic, channel: x.channel, frame: x.frame, auto: x.auto, size: x.size, seat: x.seat ?? 0 });
    if (o) return void put({ people: s.people.map((x) => (x === p ? { ...x, ...plate(o) } : x === o ? { ...x, ...plate(p) } : x)) });
    const at = s.free.find((x) => x.seat === n);
    const mine = plate(p);
    const b: Partial<typeof mine> = at ? { ...at, cam: at.cam || p.cam, frame: at.cam ? at.frame : '', mic: at.mic || p.mic, channel: at.mic ? at.channel : p.channel } : { seat: n, frame: '' };
    const left = { ...mine, cam: b.cam === undefined || b.cam === p.cam ? '' : p.cam, mic: b.mic === undefined || b.mic === p.mic ? '' : p.mic };
    void put({ people: s.people.map((x) => (x === p ? { ...x, ...b } : x)), free: [...s.free.filter((x) => x !== at), ...(left.cam || left.mic ? [left] : [])] });
  };
  const tap = (id: string) => (id.startsWith('#') ? sit(+id.slice(1)) : sel && sel !== id && s ? sit(s?.people.find((p) => p.id === id)?.seat ?? 0) : pick(id));
  const names = (id: string) => {
    if (!seats) return null;
    if (id.startsWith('#')) return <button type="button" className="pfree" aria-label={`Place ${id.slice(1)}`} onClick={() => tap(id)}><Plus /></button>;
    const p = s!.people.find((x) => x.id === id);
    return p && !p.remote ? <button type="button" className="ptag" onClick={() => tap(id)}>{first(p, s!.people.indexOf(p))}</button> : null;
  };
  const look = k === 'accueil' ? [] : w.looks[s?.lights || w.lights?.on || ''];
  const looks = s && look ? look.map((l) => ({ ...l, level: s.levels[l.fixture] ?? l.level })) : (look ?? null);
  const lamps = placedLamps(w.set);
  const tags = k === 'ambiance' && w.lights?.each ? lamps.map((l) => { const v = I.lampAt(s, look, l.id); return { key: l.id, at: [l.x, l.kind === 'tube' ? 2.05 : l.y + 0.12, l.z] as [number, number, number], node: <button type="button" aria-label={`Projecteur, ${v} %`} style={{ '--l': v } as never} className={`ltag${lamp === l.id ? ' on' : ''}${v ? '' : ' off'}`} onClick={() => light(l.id)}><b>{v || 'Off'}</b></button> }; }) : [];
  return <Room c="bgr" set={w.set} sits={table ? sitsOf(table, w.set, true) : []} looks={looks} walls={k === 'accueil' ? [] : w.walls} view={VIEW[k]} state={k === 'places' ? { focus: sel, lamps: false } : k === 'ambiance' ? { lamps: true, pick: lamp } : k === 'ecran' ? { screen: w.walls[i]?.id, lamps: false } : { lamps: true }} tags={tags} names={seats ? names : undefined} free={k === 'places'} onPick={(h) => (h?.kind === 'seat' && seats ? tap(h.id) : h?.kind === 'lamp' && k === 'ambiance' && light(h.id))} />;
}
/** De quel côté regarder pour voir cet écran en face. */
const face = (w: State, i: number): Partial<View> => {
  const d = w.set.set.screens.find((x) => x.id === w.walls[i]?.id) ?? w.set.set.screens[i];
  return { turn: d ? (d.x > Math.abs(d.z) ? 72 : d.x < -Math.abs(d.z) ? 18 : 45) : 45 };
};
