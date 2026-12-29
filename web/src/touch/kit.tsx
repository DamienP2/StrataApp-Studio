// Les pièces du contrôle tactile : la page, ses choix, une image et une voix en direct.
import { createContext, useContext, useEffect, useRef, useState, type CSSProperties, type ReactNode } from 'react';
import { ArrowLeft, ArrowRight, Check, VideoOff } from 'lucide-react';
import { api, report } from '../api';
import { initials, short } from '../bits';
import { heard, meter, useView } from '../live';
import type { Input, Person, Right, Show, State } from '../types';

/** Ce que la tablette retient, que le serveur ne sait pas : la page, d'où vient l'émission, les réponses « non ». */
export interface Flow { at: string; from: '' | 'new' | 'model' | 'plan'; said: Record<string, boolean>; edit: boolean; take: string; /** L'émission du parcours. */ show: string }
export interface Ctx {
  w: State;
  s: Show | null;
  f: Flow;
  place: string;
  airs: boolean;
  can: (r: Right) => boolean;
  /** Retient une réponse. */
  say: (k: string, v: boolean) => void;
  set: (b: Partial<Flow>) => void;
  /** Change l'émission ; faux : refusé, et déjà dit. */
  put: (b: Partial<Show>) => Promise<boolean>;
  who: (id: string, b: Partial<Person>) => Promise<boolean>;
  go: (id: string) => void;
  /** La page suivante, une fois l'état du serveur à jour. */
  next: () => void;
  back?: () => void;
}
export const C = createContext<Ctx>(null!);
export const use = () => useContext(C);
/** Dans les pages qui n'existent qu'avec une émission. */
export const useShow = () => { const x = use(); return { ...x, s: x.s! }; };
export const cx = (...l: (string | false | undefined | null)[]) => l.filter(Boolean).join(' ');

/** Une page : une question, sa réponse, et la suite toujours au même endroit. */
export function Page({ t, s, next = 'Continuer', on, off, none, c = '', children }: { t?: ReactNode; s?: ReactNode; next?: ReactNode; on?: () => void; off?: boolean; none?: boolean; c?: string; children?: ReactNode }) {
  const x = use();
  return <><main className={cx('pg', c)}>{t && <header><h1>{t}</h1>{s && <p>{s}</p>}</header>}{children}</main>
    {(x.back || !none) && <footer className="ft">{x.back ? <button type="button" className="rd" aria-label="Retour" onClick={x.back}><ArrowLeft /></button> : <i />}{!none && <button type="button" className="go" disabled={off} onClick={on ?? x.next}>{x.f.edit ? 'Valider' : next}{x.f.edit ? <Check /> : <ArrowRight />}</button>}</footer>}</>;
}
export const Tile = ({ on, c, s, tap, off, children }: { on?: boolean; c?: string; s?: CSSProperties; tap?: () => void; off?: boolean; children: ReactNode }) => <button type="button" className={cx('tl', on && 'on', c)} aria-pressed={!!on} disabled={off} style={s} onClick={tap}>{children}<span className="ck"><Check strokeWidth={3} /></span></button>;

/** Une question à deux ou trois réponses : on touche, et on avance. */
export function Pick<T>({ l, v, on }: { l: { v: T; t: string; s?: string; i: ReactNode; off?: boolean }[]; v?: T; on: (v: T) => void }) {
  const [hit, setHit] = useState<T>();
  return <div className="duo">{l.map((o) => <Tile key={o.t} off={o.off} on={hit === undefined ? v === o.v : hit === o.v} tap={() => { if (hit !== undefined) return; setHit(() => o.v); setTimeout(() => (on(o.v), setHit(undefined)), 300); }}><span className="ic">{o.i}</span><b>{o.t}</b>{o.s && <small>{o.s}</small>}</Tile>)}</div>;
}

/** Le nom d'un projecteur, sans son mode. */
export const lampName = (w: State, i: number) => w.set.lights.fixtures[i]?.model?.replace(/\s*\(.*\)/, '').split(' / ')[0] || `Projecteur ${i + 1}`;
export const unnamed = (n: string) => /^Place \d+$/.test(n);
export const first = (p: Person | undefined, i = 0) => (!p || unnamed(p.name) ? `Personne ${i + 1}` : p.name.trim().split(/\s+/)[0]);
export const Av = ({ n, i, c }: { n: string; i: number; c?: string }) => <span className={cx('av', c)}>{unnamed(n) || !n ? i + 1 : initials(n)}</span>;

/** Une image en direct ; sans elle, son signe. */
export function Img({ id, big, c }: { id?: string | null; big?: boolean; c?: string }) {
  const { w } = use();
  const ok = !!id && (['pgm', 'clean'].includes(id) ? w.programme.alive : !!w.inputs.find((i) => i.id === id)?.ok);
  const ref = useView(ok ? (big ? `${id}@` : id!) : undefined);
  return ok ? <canvas ref={ref} className={cx('pic', c)} /> : <span className={cx('pic nov', c)}><VideoOff /></span>;
}

/** Le niveau d'une source, de 0 à 1, à chaque image. */
export function useLevel(id: string | undefined, on: (v: number, db: number) => void) {
  const f = useRef(on);
  f.current = on;
  useEffect(() => {
    if (!id) return;
    const stop = meter(id);
    let r = 0;
    let had = 0;
    const go = (t: number) => {
      const l = heard(id, t);
      const db = Math.max(-60, ...(l?.slice(0, 2) ?? [-60]));
      const v = (db + 60) / 60;
      had = v > had ? v : had + (v - had) * 0.18;
      f.current(had, db);
      r = requestAnimationFrame(go);
    };
    r = requestAnimationFrame(go);
    return () => (cancelAnimationFrame(r), stop());
  }, [id]);
}
/** Un vumètre ; `id` : une source, `~personne`, ou `pgm`. */
export function Meter({ id, n = 28 }: { id: string; n?: number }) {
  const r = useRef<HTMLSpanElement>(null);
  const had = useRef(-1);
  useLevel(id, (v) => {
    const k = Math.round(v * n);
    if (k === had.current || !r.current) return;
    [...r.current.children].forEach((e, i) => e.classList.toggle('on', i < k));
    had.current = k;
  });
  return <span className="mt" ref={r}>{Array.from({ length: n }, (_, i) => <i key={i} className={cx(i / n > 0.9 ? 'r' : i / n > 0.76 && 'o')} />)}</span>;
}
/** Le tracé d'une voix, qui défile, et son niveau en chiffres. */
export function Wave({ id, step = 5, say }: { id: string; step?: number; say?: (db: number) => void }) {
  const r = useRef<HTMLCanvasElement>(null);
  const l = useRef<number[]>([]);
  const due = useRef(0);
  const told = useRef(0);
  useLevel(id, (v, db) => {
    const now = performance.now();
    if (now - due.current < 45) return;
    due.current = now;
    if (say && now - told.current > 180) (say(db), (told.current = now));
    const c = r.current;
    const g = c?.getContext('2d');
    if (!c || !g) return;
    const dpr = Math.min(2, devicePixelRatio || 1);
    const [W, H] = [c.clientWidth, c.clientHeight];
    if (!W) return;
    if (c.width !== Math.round(W * dpr)) [c.width, c.height] = [Math.round(W * dpr), Math.round(H * dpr)];
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, W, H);
    const n = Math.ceil(W / step);
    l.current.push(Math.max(0, (v - 0.15) / 0.85));
    if (l.current.length > n) l.current.splice(0, l.current.length - n);
    g.lineWidth = 1.5;
    g.lineCap = 'round';
    const m = l.current.length;
    for (let i = 0; i < n; i++) {
      const a = l.current[m - 1 - i] ?? 0;
      const x = W - i * step - 1;
      const h = Math.max(0.75, (a * H) / 2.1);
      g.strokeStyle = `rgba(243,242,239,${(a > 0.01 ? 0.92 : 0.25) * (1 - i / n) ** 0.8})`;
      g.beginPath();
      g.moveTo(x, H / 2 - h);
      g.lineTo(x, H / 2 + h);
      g.stroke();
    }
  });
  return <canvas ref={r} className="wave" />;
}

/** La bande du vertical, sur une image. */
export const Band = () => <span className="g916" />;
let due = 0;
/** Qui l'on essaie, et sur quelle page : l'écran de retour le montre. D'une page à l'autre, seul le dernier part. */
export const attend = (who: string, page = '') => {
  clearTimeout(due);
  due = window.setTimeout(() => void api('POST', '/api/guide/test', { who, page }).catch((e) => who && report(e)), 40);
};
export const useTry = (p: Person | undefined, page: string) => useEffect(() => {
  if (!p) return;
  attend(p.id, page);
  return () => attend('');
}, [p?.id, page]);
/** Une question par-dessus la page. */
interface Asked { t: string; s?: string; yes: string; end: (v: boolean) => void }
let raise: (a: Asked | null) => void = () => {};
export const ask = (a: Omit<Asked, 'end'>) => new Promise<boolean>((ok) => raise({ ...a, end: (v) => (raise(null), ok(v)) }));
export function Asking() {
  const [a, set] = useState<Asked | null>(null);
  raise = set;
  return a && <div className="ovr top1" role="dialog" aria-modal="true"><h1>{a.t}</h1>{a.s && <p>{a.s}</p>}<div className="sug"><button type="button" onClick={() => a.end(false)}>Annuler</button><button type="button" className="on" onClick={() => a.end(true)}>{a.yes}</button></div></div>;
}
export const send = (m: string, p: string, b?: unknown) => api(m, p, b).then(() => true, (e) => (report(e), false));

export const local = (s: Show) => s.people.filter((p) => !p.remote);
export const cameras = (w: State) => w.inputs.filter((i) => i.kind === 'camera' && i.video);
/** Les caméras qui montrent tout le plateau : celles de personne. */
export const wides = (w: State, s: Show) => cameras(w).filter((i) => !s.people.some((p) => p.cam === i.id) && !s.off.includes(i.id) && !s.free.some((f) => f.cam === i.id));
export const called = (w: State, id: string) => { const i = w.inputs.find((x) => x.id === id); return i ? short(w, i) : ''; };
export const holder = (s: Show, cam: string) => s.people.find((p) => p.cam === cam);
/** Un micro, ou une voie d'une console. */
export interface MicChoice { key: string; mic: string; channel: number; name: string }
export const mics = (w: State): MicChoice[] => w.inputs.filter((i) => i.audio && ['camera', 'source'].includes(i.kind)).sort((a: Input, b: Input) => +a.video - +b.video).flatMap((i) => (i.channels > 2 ? Array.from({ length: Math.min(16, i.channels) }, (_, k) => ({ key: `${i.id} ${k + 1}`, mic: i.id, channel: k + 1, name: `${short(w, i)}, voie ${k + 1}` })) : [{ key: `${i.id} 0`, mic: i.id, channel: 0, name: short(w, i) }]));
/** Les micros proposés : le son des caméras seulement s'il n'y a rien d'autre, ou s'il sert déjà. */
export const own = (w: State, s: Show): MicChoice[] => { const l = mics(w); const real = l.filter((m) => !w.inputs.find((i) => i.id === m.mic)?.video); return real.length ? l.filter((m) => real.includes(m) || s.people.some((p) => micKey(p) === m.key)) : l; };
export const micKey = (p: Person) => `${p.mic} ${p.channel}`;
export const HERE = 'strata';
/** Les flux qui s'enregistrent, et où chacun peut aller. */
export const flows = (w: State, s: Show) => ['pgm', ...(s.record.includes('clean') ? ['clean'] : []), ...(s.record.includes('cams') ? (w.cams ?? []).filter((c) => !s.noiso.includes(c)) : [])];
export const flowName = (w: State, f: string) => (f === 'pgm' ? 'PGM' : f === 'clean' ? 'CLEAN' : `ISO ${called(w, f)}`);
export const decksFor = (w: State, f: string) => [{ id: HERE, name: 'Serveur Strata' }, ...w.decks.filter((d) => d.records === f || d.aux > 0 || (d.kind === 'mixer' && f === 'pgm')).map((d) => ({ id: d.id, name: d.name }))];
export const goesTo = (w: State, s: Show, f: string) => {
  const l = (s.to[f] ?? [...w.decks.filter((d) => d.records === f).map((d) => d.id), HERE]).filter((id) => decksFor(w, f).some((d) => d.id === id));
  return f === 'pgm' && !l.includes(HERE) ? [...l, HERE] : l;
};
/** Ajoute ou retire un enregistreur ; le dernier reste, et l'émission montée est toujours sur ce serveur. */
export const flipDeck = (w: State, s: Show, f: string, id: string): Partial<Show> | null => {
  const l = goesTo(w, s, f);
  if (l.includes(id) && (l.length < 2 || (f === 'pgm' && id === HERE))) return null;
  return { to: { ...s.to, [f]: l.includes(id) ? l.filter((x) => x !== id) : [...l, id] } };
};
