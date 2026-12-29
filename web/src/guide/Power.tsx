// Le studio au repos, qui s'allume, qui se remet en état ; et l'extinction toute seule, annoncée.
import type { ReactNode } from 'react';
import { Check, Circle, Clapperboard, Film, HardDrive, Layers, Lightbulb, LoaderCircle, Mic, Monitor, Music, Power as Off, Server, SlidersHorizontal, Smartphone, Sparkles, TriangleAlert, Tv, Video } from 'lucide-react';
import { api, report } from '../api';
import type { Right, Row, State } from '../types';
import { useNow } from '../util';
import { mmss } from './parts';

export const act = (what: 'on' | 'again' | 'skip' | 'off' | 'stay') => void api('POST', '/api/power', { what }).catch(report);

const SIGN: Record<string, typeof Off> = { lights: Lightbulb, cameras: Video, mixer: SlidersHorizontal, mics: Mic, walls: Tv, store: Server, screen: Monitor, pgm: Film, clean: Layers, iso: Video, project: Clapperboard, extract: Sparkles, mp3: Music, vertical: Smartphone };
export interface Line { id: string; icon?: string; name: ReactNode; text: string; state: Row['state'] | ''; end?: ReactNode }
export const Mark = ({ s, z = 20 }: { s: Line['state']; z?: number }) => s === 'ok' ? <Check size={z} strokeWidth={2.4} className="gok" /> : s === 'wait' ? <LoaderCircle size={z} className="grun" /> : s === 'warn' ? <TriangleAlert size={z} className="gko" /> : <Circle size={z * 0.5} className="gno" />;
export const Lines = ({ l, z }: { l: Line[]; z?: number }) => <>{l.map((r) => { const I = SIGN[r.icon ?? r.id] ?? HardDrive; return <div key={r.id} className={r.state === 'warn' ? 'ko' : ''}><i><I /></i><span><b>{r.name}</b>{r.text && <small>{r.text}</small>}</span>{r.end}<Mark s={r.state} z={z} /></div>; })}</>;

export interface Trip { w: State; can: (r: Right) => boolean; airs: boolean; place: string; end: ReactNode }

/** Il va s'éteindre : un geste le garde allumé. */
export function Soon({ at, may }: { at: number; may: boolean }) {
  const t = useNow();
  return <div className="soon1" role="status"><Off size={17} /><span>Le studio s’éteint dans <b>{mmss(at - t)}</b></span>{may && <button type="button" onClick={() => act('stay')}>Rester allumé</button>}</div>;
}
