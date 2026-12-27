// L'heure du serveur, dans son fuseau, et de petites choses.
import { useEffect, useState } from 'react';

let off = 0;
let zone: string | undefined;

export function setClock(now: number, z?: string | null) {
  const d = now - Date.now();
  if (Math.abs(d - off) > 250) off = d;
  if (z) zone = z;
}
export const now = () => Date.now() + off;

const fmt = new Map<string, Intl.DateTimeFormat>();
const part = (k: string, o: Intl.DateTimeFormatOptions, ms: number) => {
  const key = `${k} ${zone}`;
  if (!fmt.has(key)) fmt.set(key, new Intl.DateTimeFormat('fr-FR', { ...o, timeZone: zone }));
  return fmt.get(key)!.format(ms);
};
export const hm = (ms: number) => part('hm', { hour: '2-digit', minute: '2-digit' }, ms);
export const hms = (ms: number) => part('hms', { hour: '2-digit', minute: '2-digit', second: '2-digit' }, ms);

export const day = (ms: number) => part('day', { weekday: 'long', day: 'numeric', month: 'long' }, ms);

const two = (n: number) => String(n).padStart(2, '0');
/** 00:22:08. */
export const clock = (ms: number) => {
  const s = Math.max(0, Math.floor(ms / 1000));
  return `${two(Math.floor(s / 3600))}:${two(Math.floor(s / 60) % 60)}:${two(s % 60)}`;
};
/** 1,4 Go. */
export const size = (b: number) => {
  const u = ['o', 'ko', 'Mo', 'Go', 'To'];
  let i = 0;
  while (b >= 1000 && i < 4) (b /= 1000), i++;
  return `${b.toLocaleString('fr-FR', { maximumFractionDigits: i > 2 ? 1 : 0 })} ${u[i]}`;
};

/** L'heure, à chaque seconde pile. */
const ears = new Set<(n: number) => void>();
let timer = 0;
const ring = () => {
  const t = now();
  ears.forEach((f) => f(t));
  timer = ears.size ? window.setTimeout(ring, 1000 - (now() % 1000) + 5) : 0;
};
export function useNow() {
  const [t, set] = useState(now);
  useEffect(() => {
    ears.add(set);
    if (!timer) timer = window.setTimeout(ring, 1000 - (now() % 1000) + 5);
    return () => void ears.delete(set);
  }, []);
  return t;
}

