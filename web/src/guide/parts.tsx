// Ce que partagent la tablette et l'écran de contrôle : les visages, les images, la voix, le temps.
import { useEffect, useRef, useState, type ReactNode } from 'react';
import { Check } from 'lucide-react';
import { initials } from '../bits';
import { heard, meter, useView } from '../live';
import type { Redo, Tried } from '../types';

export const Av = ({ n, s = 40 }: { n: string; s?: number }) => <span className="av" style={{ width: s, height: s, fontSize: Math.round(s * 0.34) }}>{initials(n)}</span>;
/** Le prénom ; « Place 2 » tant qu'on ne sait pas qui s'y assoit. */
export const first = (n: string) => (/^Place \d+$/.test(n) ? n : n.trim().split(/\s+/)[0] ?? '');

/** Une image en direct ; `soft` : floue, en fond. */
export function Eye({ id, ok = true, big, soft, c = '' }: { id?: string | null; ok?: boolean; big?: boolean; soft?: boolean; c?: string }) {
  const ref = useView(id && ok ? (big ? `${id}@` : id) : undefined);
  return <div className={`pic ${soft ? 'soft' : ''} ${c}`}>{id && ok && <canvas ref={ref} />}</div>;
}

export const STEPS = ['Émission', 'Détails', 'Placement', 'Caméras', 'Test', 'Tournage'];
export const Steps = ({ on, go, bare }: { on: number; go?: (n: number) => void; bare?: boolean }) => <nav className="steps">{STEPS.map((s, i) => <button key={s} type="button" disabled={!go || i >= on} aria-current={i === on ? 'step' : undefined} className={i === on ? 'on' : i < on && !bare ? 'ok' : ''} onClick={() => go?.(i)}>{i < on && !bare ? <Check size={14} strokeWidth={2.4} /> : <em>{i + 1}</em>}<span>{s}</span></button>)}</nav>;

/** 22:52, ou 1:05:00. */
export const mmss = (ms: number) => {
  const s = Math.max(0, Math.round(ms / 1000));
  const [h, m, x] = [Math.floor(s / 3600), Math.floor(s / 60) % 60, s % 60].map((n) => String(n).padStart(2, '0'));
  return s >= 3600 ? `${+h}:${m}:${x}` : `${m}:${x}`;
};
/** 45 min, 1 h 05 ; 0 : pas de durée prévue. */
export const minutes = (n: number) => (!n ? 'Libre' : n < 60 ? `${n} min` : `${Math.floor(n / 60)} h${n % 60 ? ` ${String(n % 60).padStart(2, '0')}` : ''}`);
/** 1 min 57, 42 s. */
export const lasts = (ms: number) => {
  const s = Math.max(1, Math.round(ms / 1000));
  return s < 60 ? `${s} s` : `${Math.floor(s / 60)} min${s % 60 ? ` ${String(s % 60).padStart(2, '0')}` : ''}`;
};

const BARS = 48;
/** L'échelle d'une voix, celle que juge l'essai : bonne de 18 à 36. */
export function Level({ id, good }: { id: string; good: boolean }) {
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const key = `~${id}`;
    const stop = meter(key);
    let f = 0;
    let had = -1;
    const draw = (t: number) => {
      const n = Math.round(Math.max(0, Math.min(1, ((heard(key, t)?.[0] ?? -120) + 60) / 64)) * BARS);
      if (n !== had && box.current) [...box.current.children].forEach((e, i) => e.classList.toggle('on', i < n));
      had = n;
      f = requestAnimationFrame(draw);
    };
    f = requestAnimationFrame(draw);
    return () => (cancelAnimationFrame(f), stop());
  }, [id]);
  return <div className={`level ${good ? 'good' : ''}`}><div ref={box}>{Array.from({ length: BARS }, (_, i) => <i key={i} className={i >= 18 && i < 36 ? 'mid' : ''} />)}</div><p><span>Trop bas</span><span>Bon</span><span>Trop fort</span></p></div>;
}

/** Cinq barres qui suivent une voix. */
export function Voice({ id }: { id: string }) {
  const box = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    const key = `~${id}`;
    const stop = meter(key);
    let f = 0;
    const draw = (t: number) => {
      const v = Math.max(0, Math.min(1, ((heard(key, t)?.[0] ?? -120) + 52) / 40));
      [...(box.current?.children ?? [])].forEach((e, i) => ((e as HTMLElement).style.height = `${3 + v * (11 + 12 * Math.abs(Math.sin(t / 110 + i * 1.7)))}px`));
      f = requestAnimationFrame(draw);
    };
    f = requestAnimationFrame(draw);
    return () => (cancelAnimationFrame(f), stop());
  }, [id]);
  return <span className="vo" ref={box}>{Array.from({ length: 5 }, (_, i) => <i key={i} />)}</span>;
}

/** Ce que l'essai demande : la consigne en couleur, puis ce qu'il faut dire. */
export const asks = (n: string, state: Tried | undefined, other: string): [string, string] => {
  const f = first(n);
  switch (state) {
    case 'ok': return ['', 'C’est bon'];
    case 'low': return [`${f}, rapprochez le micro`, 'Dites votre nom et votre fonction'];
    case 'loud': return [`${f}, éloignez un peu le micro`, 'Dites votre nom et votre fonction'];
    case 'other': return [`C’est le micro ${of(other)} qui réagit`, 'Dites votre nom et votre fonction'];
    case 'mute': return [`${f} n’a pas de micro`, 'À choisir sur la tablette'];
    case 'dark': return [`Pas d’image de ${f}`, 'Caméra à vérifier'];
    default: return ['', 'Dites votre nom et votre fonction'];
  }
};
export const of = (n: string) => (/^[aeiouyhàâéèêëîïôöùûü]/i.test(n) ? `d’${n}` : `de ${n}`);

/** Ce qu'on reprend : la question mot pour mot si Studio l'a comprise. */
export const again = (r: Redo): [string, string] => [r.question ? 'On reprend à la question' : 'On reprend la réponse', r.text || (r.question ? 'Reprenez à la dernière question' : 'Reprenez la dernière réponse')];

/** Une page assez large pour un panneau à côté du plateau. */
export function useWide() {
  const m = matchMedia('(min-width: 821px)');
  const [on, set] = useState(m.matches);
  useEffect(() => {
    const f = () => set(m.matches);
    m.addEventListener('change', f);
    return () => m.removeEventListener('change', f);
  }, []);
  return on;
}

/** L'écran ne s'éteint pas. */
export function useAwake() {
  useEffect(() => {
    let lock: WakeLockSentinel | null = null;
    const take = () => void (document.visibilityState === 'visible' && navigator.wakeLock?.request('screen').then((l) => (lock = l), () => {}));
    take();
    document.addEventListener('visibilitychange', take);
    return () => (document.removeEventListener('visibilitychange', take), void lock?.release());
  }, []);
}

export const B = ({ c = '', off, onClick, title, children }: { c?: string; off?: boolean; onClick?: () => void; title?: string; children: ReactNode }) => <button type="button" className={`bt ${c}`} disabled={off} title={title} onClick={onClick}>{children}</button>;
