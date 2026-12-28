// Le direct (WebSocket `/api/live`) : les images et les niveaux que la page montre sont demandés, le reste ne lui
// est pas envoyé. Reconnecté tout seul.
import { useEffect, useRef } from 'react';
import { create } from 'zustand';
import { here } from './api';

/** La source qu'on écoute. */
export const useSolo = create<{ solo: string | null }>(() => ({ solo: null }));

const views = new Map<string, Set<HTMLCanvasElement>>();
let ws: WebSocket | null = null;
let due = 0;

/** Les vumètres montrés, par source ; leurs niveaux (dBFS), et quand les montrer. */
const metered = new Map<string, number>();
const levels = new Map<string, [number, number[]][]>();

/** Une source dont les niveaux sont montrés ; rend de quoi arrêter. */
export function meter(id: string) {
  metered.set(id, (metered.get(id) ?? 0) + 1);
  ask();
  return () => {
    const n = metered.get(id)! - 1;
    if (n) metered.set(id, n);
    else {
      metered.delete(id);
      levels.delete(id);
    }
    ask();
  };
}

/** Les niveaux d'une source à cet instant ; rien depuis une demi-seconde : aucun. */
export function heard(id: string, now: number) {
  const q = levels.get(id);
  while (q && q.length > 1 && q[1][0] <= now) q.shift();
  return q?.length && now - q[0][0] < 500 ? q[0][1] : undefined;
}

function ask() {
  if (due) return;
  due = window.setTimeout(() => {
    due = 0;
    if (ws?.readyState === WebSocket.OPEN) ws.send(JSON.stringify({ sources: [...views.keys()], listen: useSolo.getState().solo, levels: [...metered.keys()] }));
  }, 20);
}

async function paint(key: string, body: Uint8Array<ArrayBuffer>) {
  const l = views.get(key);
  if (!l) return;
  const b = await createImageBitmap(new Blob([body], { type: 'image/jpeg' })).catch(() => null);
  if (!b) return;
  for (const c of l) {
    if (c.width !== b.width) c.width = b.width;
    if (c.height !== b.height) c.height = b.height;
    c.getContext('2d', { alpha: false })?.drawImage(b, 0, 0);
  }
  b.close();
}

/** Dessine une source sur cette toile ; rend de quoi arrêter. */
export function watch(id: string, c: HTMLCanvasElement) {
  if (!views.has(id)) views.set(id, new Set());
  views.get(id)!.add(c);
  ask();
  return () => {
    views.get(id)?.delete(c);
    if (!views.get(id)?.size) views.delete(id);
    ask();
  };
}

/** L'image d'une source en direct : la toile où elle se dessine. */
export function useView(id: string | undefined) {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => (ref.current && id ? watch(id, ref.current) : undefined), [id]);
  return ref;
}

let audio: AudioContext | null = null;
const context = () => (audio ??= new AudioContext({ sampleRate: 48000, latencyHint: 'interactive' }));
let at = 0;

function hear(b: Uint8Array) {
  if (!audio) return;
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
  const n = b.byteLength / 4;
  const buf = audio.createBuffer(2, n, 48000);
  const [l, r] = [buf.getChannelData(0), buf.getChannelData(1)];
  for (let i = 0; i < n; i++) {
    l[i] = v.getInt16(i * 4, true) / 32768;
    r[i] = v.getInt16(i * 4 + 2, true) / 32768;
  }
  // 80 ms d'avance ; reprise à neuf après un trou, ou trop d'avance.
  if (at < audio.currentTime + 0.01 || at > audio.currentTime + 0.4) at = audio.currentTime + 0.08;
  const s = audio.createBufferSource();
  s.buffer = buf;
  s.connect(audio.destination);
  s.start(at);
  at += buf.duration;
}

/** Écoute cette source, ou plus aucune. */
export function listen(id: string | null) {
  if (id) void context().resume();
  useSolo.setState({ solo: id });
  ask();
}

let started = false;

export function connect(path = here('/api/live')) {
  if (started) return;
  started = true;
  const open = () => {
    const w = new WebSocket(`${location.protocol === 'https:' ? 'wss' : 'ws'}://${location.host}${path}`);
    w.binaryType = 'arraybuffer';
    ws = w;
    w.onopen = ask;
    w.onmessage = (e) => {
      const { solo } = useSolo.getState();
      if (typeof e.data === 'string') {
        const now = performance.now();
        for (const [id, v] of Object.entries(JSON.parse(e.data) as Record<string, number[]>)) {
          // La source qu'on écoute : ses niveaux avec le son qui sort, pas avec celui qui arrive.
          const late = id === solo && audio ? Math.max(0, at - audio.currentTime + (audio.outputLatency || 0)) * 1000 : 0;
          const q = levels.get(id) ?? [];
          q.push([now + late, v]);
          if (q.length > 50) q.shift();
          levels.set(id, q);
        }
        return;
      }
      const b = new Uint8Array(e.data as ArrayBuffer);
      const id = new TextDecoder().decode(b.subarray(2, 2 + b[1]));
      const body = b.subarray(2 + b[1]);
      if (b[0] === 4) {
        if (id === solo) hear(body);
        return;
      }
      // Reçue seulement une fois dessinée : une page lente en reçoit moins.
      void paint(id, body).finally(() => w.readyState === WebSocket.OPEN && w.send('a'));
    };
    w.onclose = () => setTimeout(open, 1000);
  };
  open();
}
