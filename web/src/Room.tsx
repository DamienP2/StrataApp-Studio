// Le plateau du studio, vivant : qui est assis où, qui parle, la caméra à l'antenne, ce que montrent ses écrans.
import { useEffect, useMemo, useRef, type ReactNode } from 'react';
import { here } from './api';
import { watch } from './live';
import type { Hit, Seat, State as Look, View } from './plateau/plateau';
import { modelOf, moodOf, overSeat, placedCams, screenHigh, spread, type LookDoc, type StudioSet } from './plateau/set';
import { Stage3D, type Shown, type Tag } from './plateau/Stage3D';
import type { Show, Wall } from './types';

/** Quelqu'un, ou une place libre. */
export interface Sit { id: string; host?: boolean; remote?: boolean; cam?: string; empty?: boolean }

/** Les personnes et les places libres ; `more` : jusqu'à remplir la table. */
export function sitsOf(s: Show, set: StudioSet, more = false): Sit[] {
  const free = Math.max(s.free.length, more ? set.set.table.places.length - s.people.length : 0);
  return [...s.people, ...Array.from({ length: Math.max(0, free) }, (_, i) => ({ id: `#${i}`, cam: s.free[i]?.cam, empty: true }))];
}

/** Chacun à sa place : qui mène à la sienne, les autres dans l'ordre des caméras, pour que personne ne change de chaise
 *  quand quelqu'un s'en va. Rien n'est deviné d'une personne : seule la couleur de son haut la distingue. */
export function seatsOf(set: StudioSet, l: Sit[]): Seat[] {
  const { places, host } = set.set.table;
  const cam = (x: Sit) => (set.cameras.findIndex((c) => c.id === x.cam) + 999) % 999;
  const lead = l.find((x) => x.host);
  const rest = l.filter((x) => x !== lead).sort((a, b) => cam(a) - cam(b));
  const at = l.length > places.length ? spread(l.length) : places;
  const first = Math.min(host, at.length - 1);
  const free = at.filter((_, i) => !lead || i !== first);
  const color = (x: Sit) => l.indexOf(x);
  const one = (x: Sit, a: number): Seat => ({ id: x.id, at: a, look: [color(x), color(x) % 3, 1, 0], remote: x.remote, empty: x.empty });
  return [...(lead ? [one(lead, at[first])] : []), ...rest.map((x, i) => one(x, free[i]))];
}

/** Qui cadre chaque caméra : personne pour un plan de plusieurs. */
const aims = (l: Sit[]) => {
  const r: Record<string, string> = {};
  for (const x of l) if (x.cam && !x.empty) r[x.cam] = x.cam in r ? '' : x.id;
  return r;
};

/** L'image d'un écran debout arrive couchée : on la redresse. */
function upright(from: HTMLCanvasElement, to: HTMLCanvasElement) {
  [to.width, to.height] = to.width === from.height ? [to.width, to.height] : [from.height, from.width];
  const c = to.getContext('2d', { alpha: false })!;
  c.setTransform(0, 1, -1, 0, to.width, 0);
  c.drawImage(from, 0, 0);
}

const dot = document.createElement('canvas');
dot.width = dot.height = 1;
/** La lueur d'un écran : la couleur moyenne de son image. */
function glow(c: HTMLCanvasElement) {
  const x = dot.getContext('2d', { willReadFrequently: true })!;
  x.drawImage(c, 0, 0, 1, 1);
  const [r, g, b] = x.getImageData(0, 0, 1, 1).data;
  return `rgb(${r}, ${g}, ${b})`;
}

interface Live { from: HTMLCanvasElement; up?: HTMLCanvasElement; glow: string; at: number }

export function Room({ set, sits, looks, walls, state, view, tags = [], names, onPick, free, fps = 30, c, url = (f) => here(`/api/decor/${f}`) }: {
  set: StudioSet;
  sits: Sit[];
  looks?: LookDoc[] | null;
  walls: Wall[];
  state?: Look;
  view?: Partial<View>;
  tags?: Tag[];
  /** Ce qui se lit au-dessus de chacun. */
  names?: (id: string) => ReactNode;
  onPick?: (h: Hit | null) => void;
  free?: boolean;
  fps?: number;
  c?: string;
  url?: (file: string) => string;
}) {
  const key = JSON.stringify([set, sits.map((x) => [x.id, x.host, x.remote, x.cam, x.empty])]);
  const [model, seats] = useMemo(() => {
    const seats = seatsOf(set, sits);
    return [modelOf(set, seats, aims(sits), url), seats] as const;
  }, [key]);
  const mood = useMemo(() => moodOf(set, looks ?? undefined), [key, JSON.stringify(looks)]);
  const live = useRef(new Map<string, Live>());
  const on = useRef(walls);
  on.current = walls;
  const ids = set.set.screens.map((s) => `${s.id}${s.tall ? '|' : ''}`).join();
  useEffect(() => {
    const m = live.current;
    const ends = set.set.screens.map((s) => {
      const from = document.createElement('canvas');
      from.width = 1;
      m.set(s.id, { from, up: s.tall ? document.createElement('canvas') : undefined, glow: '#000', at: 0 });
      return watch(`set-${s.id}`, from);
    });
    return () => (ends.forEach((f) => f()), m.clear());
  }, [ids]);
  const screens = () => {
    const all: Record<string, Shown> = {};
    const t = performance.now();
    for (const [id, l] of live.current) {
      if (!on.current.find((x) => x.id === id)?.on || l.from.width < 2) continue;
      if (l.up) upright(l.from, l.up);
      if (t - l.at > 400) [l.glow, l.at] = [glow(l.from), t];
      all[id] = { image: l.up ?? l.from, glow: l.glow };
    }
    return all;
  };
  const over: Tag[] = names ? seats.flatMap((x) => { const n = names(x.id); return n ? [{ key: x.id, at: overSeat(set.set.table, x), node: n }] : []; }) : [];
  return <Stage3D className={c} model={model} mood={mood} state={state} view={view} tags={[...over, ...tags]} screens={screens} onPick={onPick} free={free} fps={fps} />;
}

/** Au-dessus d'un écran, d'une caméra. */
export const overScreens = (set: StudioSet, node: (id: string, name: string) => ReactNode): Tag[] => set.set.screens.map((s) => ({ key: s.id, at: [s.x, (s.y || 1.6) + screenHigh(s) / 2 + 0.1, s.z], node: node(s.id, s.name) }));
export const overCams = (set: StudioSet, node: (id: string) => ReactNode): Tag[] => placedCams(set).flatMap((c) => { const n = node(c.id); return n ? [{ key: c.id, at: [c.x, c.y + 0.32, c.z] as [number, number, number], node: n }] : []; });
export const label = (on: boolean, name: string, sub?: string, tap?: () => void) => tap ? <button type="button" className={`s3d-tag${on ? ' on' : ''}`} onClick={tap}><b>{name}</b>{sub && <small>{sub}</small>}</button> : <span className={`s3d-tag${on ? ' on' : ''}`}><b>{name}</b>{sub && <small>{sub}</small>}</span>;
