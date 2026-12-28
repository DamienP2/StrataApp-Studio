// Cadrer une caméra motorisée : le rond suit le doigt, la caméra va d'autant plus vite qu'il
// s'éloigne ; à côté, plus serré et plus large. Tant que le doigt est posé, l'ordre est redit.
import { useEffect, useRef, useState } from 'react';
import { ChevronDown, ChevronLeft, ChevronRight, ChevronUp, Minus, Plus } from 'lucide-react';
import { api, report } from '../api';

const FAR = 48;

/** `who` : la personne que cadre la caméra ; vide : le plan large. */
export function Aim({ who, cam }: { who: string; cam: string }) {
  const [p, setP] = useState<[number, number] | null>(null);
  const [zoom, setZoom] = useState(0);
  const want = useRef({ x: 0, y: 0, zoom: 0 });
  const beat = useRef(0);
  const send = () => void api('POST', '/api/guide/frame', { who, cam, ...want.current }).catch((e) => (stop(), report(e)));
  const stop = () => (clearInterval(beat.current), (beat.current = 0));
  const go = (v: Partial<typeof want.current>) => {
    const had = want.current;
    want.current = { ...had, ...v };
    const { x, y, zoom: z } = want.current;
    // Le départ et l'arrêt tout de suite ; entre les deux, dix fois par seconde.
    if (!x && !y && !z) (stop(), send());
    else if (!beat.current) (send(), (beat.current = window.setInterval(send, 100)));
  };
  useEffect(() => () => void (beat.current && go({ x: 0, y: 0, zoom: 0 })), []);
  const move = (e: React.PointerEvent<HTMLElement>) => {
    const r = e.currentTarget.getBoundingClientRect();
    const k = r.width / e.currentTarget.offsetWidth;
    const [x, y] = [(e.clientX - r.left - r.width / 2) / k, (e.clientY - r.top - r.height / 2) / k];
    const n = Math.max(1, Math.hypot(x, y) / FAR);
    setP([x / n, y / n]);
    const v = (a: number) => (Math.abs(a / n) < 6 ? 0 : a / n / FAR);
    go({ x: v(x), y: -v(y) });
  };
  const end = () => (setP(null), go({ x: 0, y: 0 }));
  const near = (z: number) => (setZoom(z), go({ zoom: z }));
  const by = (z: number, n: string, I: typeof Plus) => <button type="button" className={zoom === z ? 'on' : ''} title={n} aria-label={n} onPointerDown={(e) => (e.currentTarget.setPointerCapture(e.pointerId), near(z))} onPointerUp={() => near(0)} onPointerCancel={() => near(0)} onContextMenu={(e) => e.preventDefault()}><I size={20} /></button>;
  const turn = (e: React.KeyboardEvent) => {
    const k = { ArrowLeft: { x: -0.5 }, ArrowRight: { x: 0.5 }, ArrowUp: { y: 0.5 }, ArrowDown: { y: -0.5 } }[e.key];
    if (k) (e.preventDefault(), go(e.type === 'keydown' ? k : { x: 0, y: 0 }));
  };
  return (
    <div className="aim">
      <div className={`pad ${p ? 'on' : ''}`} role="application" tabIndex={0} aria-label="Cadrer la caméra" onPointerDown={(e) => (e.currentTarget.setPointerCapture(e.pointerId), move(e))} onPointerMove={(e) => p && move(e)} onPointerUp={end} onPointerCancel={end} onContextMenu={(e) => e.preventDefault()} onKeyDown={turn} onKeyUp={turn}>
        <ChevronUp size={20} /><ChevronRight size={20} /><ChevronDown size={20} /><ChevronLeft size={20} />
        <i style={p ? { transform: `translate(${p[0]}px, ${p[1]}px)` } : undefined} />
      </div>
      <div className="zoom">{by(1, 'Plus serré', Plus)}{by(-1, 'Plus large', Minus)}</div>
    </div>
  );
}
