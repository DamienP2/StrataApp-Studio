// Ce que partagent les pages : les visages, les niveaux, les images, les noms des plans.
import { useEffect, useRef, type ReactNode } from 'react';
import { heard, meter, useView } from './live';
import type { Input, Person, Show, State } from './types';

const TINT = [['#ff7a93', '#8f1d3a'], ['#6f8cff', '#1c2a4a'], ['#b48cff', '#4b2f86'], ['#4fd6b0', '#1f5a4a'], ['#7fb2ff', '#262a5a'], ['#ffb86b', '#8a4412'], ['#f08bd8', '#6b1d5c'], ['#9ad15a', '#33521a']];
const CAM = ['#7f8aa8', '#8fa3ff', '#2dd4bf', '#f2b23a', '#c084fc', '#fb7185', '#38bdf8', '#a3e635'];

export const first = (p: Person) => p.name.split(' ')[0] || 'Sans nom';
export const initials = (n: string) => n.split(/\s+/).filter(Boolean).map((w) => w[0]).slice(0, 2).join('').toUpperCase() || '?';

export function Face({ s, p, z = 30 }: { s: Show; p: Person; z?: number }) {
  const [a, b] = TINT[Math.max(0, s.people.findIndex((x) => x.id === p.id)) % TINT.length];
  return <span className="face" style={{ width: z, height: z, fontSize: z * 0.36, background: `linear-gradient(140deg, ${a}, ${b})` }}>{initials(p.name)}</span>;
}

/** Le niveau d'un micro. */
export function Vu({ input, channel = 0 }: { input: string; channel?: number }) {
  const bar = useRef<HTMLElement>(null);
  useEffect(() => {
    if (!input) return;
    const stop = meter(input);
    let f = 0;
    const draw = (t: number) => {
      const l = heard(input, t);
      const v = Math.max(-60, ...(l ? (channel ? [l[channel - 1] ?? -60] : l.slice(0, 2)) : [-60]));
      if (bar.current) bar.current.style.clipPath = `inset(0 ${(-v / 60) * 100}% 0 0 round 3px)`;
      f = requestAnimationFrame(draw);
    };
    f = requestAnimationFrame(draw);
    return () => (cancelAnimationFrame(f), stop());
  }, [input, channel]);
  return <span className="lvl"><i ref={bar} style={{ clipPath: 'inset(0 100% 0 0)' }} /></span>;
}

/** Une image en direct ; `big` : plus fine. */
export function Picture({ id, big, ok }: { id: string; big?: boolean; ok: boolean }) {
  const ref = useView(id && ok ? (big ? `${id}@` : id) : undefined);
  return ok ? <canvas ref={ref} className="cam" /> : <span className="nosig">Pas d’image</span>;
}

export const Box = ({ t, r, c = '', children }: { t?: ReactNode; r?: ReactNode; c?: string; children: ReactNode }) => <section className={`box ${c}`}>{t && <header><span>{t}</span>{r}</header>}{children}</section>;

const join = (l: string[]) => (l.length > 1 ? `${l.slice(0, -1).join(', ')} et ${l[l.length - 1]}` : l[0]);

/** Ce que cadre une caméra : « Claire », « Large ». */
export const frames = (s: Show, cam: string) => join(s.people.filter((p) => p.cam === cam).map(first)) ?? 'Large';
/** « Cam 4 » plutôt que « Plateau · Cam 4 », tant qu'aucune autre source ne s'appelle pareil. */
const brief = (n: string) => n.split(' · ').pop()!;
export const short = (w: State, i: Input) => (w.inputs.some((x) => x.id !== i.id && brief(x.name) === brief(i.name)) ? i.name : brief(i.name));
export const named = (w: State, id: string) => {
  const i = w.inputs.find((x) => x.id === id);
  return i ? short(w, i) : '';
};
export const hasPicture = (w: State, cam: string) => !!w.inputs.find((i) => i.id === cam)?.ok;
export const color = (w: State, cam: string) => CAM[Math.max(0, w.inputs.filter((i) => i.video).findIndex((i) => i.id === cam)) % CAM.length];
