// Le studio au repos, qui s'allume, qui se remet en état ; et l'extinction toute seule, annoncée.
import type { ReactNode } from 'react';
import { TopBar } from '@strata/ui';
import { ArrowRight, Check, Circle, Clapperboard, Film, HardDrive, Layers, Lightbulb, LoaderCircle, Mic, Monitor, Music, Power as Off, Server, SlidersHorizontal, Smartphone, Sparkles, TriangleAlert, Tv, Video } from 'lucide-react';
import { api, report } from '../api';
import type { Row, State } from '../types';
import { hm, now, useNow } from '../util';
import type { Trip } from './Journey';
import { Av, B, Eye, minutes, mmss } from './parts';

export const act = (what: 'on' | 'again' | 'skip' | 'off' | 'stay') => void api('POST', '/api/power', { what }).catch(report);

const SIGN: Record<string, typeof Off> = { lights: Lightbulb, cameras: Video, mixer: SlidersHorizontal, mics: Mic, walls: Tv, store: Server, screen: Monitor, pgm: Film, clean: Layers, iso: Video, project: Clapperboard, extract: Sparkles, mp3: Music, vertical: Smartphone };
export interface Line { id: string; icon?: string; name: ReactNode; text: string; state: Row['state'] | ''; end?: ReactNode }
export const Mark = ({ s, z = 20 }: { s: Line['state']; z?: number }) => s === 'ok' ? <Check size={z} strokeWidth={2.4} className="gok" /> : s === 'wait' ? <LoaderCircle size={z} className="grun" /> : s === 'warn' ? <TriangleAlert size={z} className="gko" /> : <Circle size={z * 0.5} className="gno" />;
export const Lines = ({ l, z }: { l: Line[]; z?: number }) => <>{l.map((r) => { const I = SIGN[r.icon ?? r.id] ?? HardDrive; return <div key={r.id} className={r.state === 'warn' ? 'ko' : ''}><i><I /></i><span><b>{r.name}</b>{r.text && <small>{r.text}</small>}</span>{r.end}<Mark s={r.state} z={z} /></div>; })}</>;

/** La prochaine émission du jour, sinon celle qui est ouverte. */
export function coming(w: State) {
  const t = now();
  const soon = Object.entries(w.day).filter(([, d]) => d.end > t).sort((a, b) => a[1].start - b[1].start)[0]?.[0];
  const shows = w.shows.filter((s) => !s.quick).sort((a, b) => b.last - a.last);
  return shows.find((s) => s.id === soon) ?? shows.find((s) => s.id === w.show?.id) ?? shows[0];
}

export function Rest({ w, can, airs, end, place }: Trip) {
  const x = coming(w);
  const d = x && w.day[x.id];
  const may = airs && can('studio.power');
  return (
    <div className="tab rest">
      <TopBar module="Studio" end={end} />
      <div className="rs">
        <span className="over dim2">Au repos</span><h1>{place}</h1>
        <button type="button" className="pow" aria-label="Allumer le studio" disabled={!may} onClick={() => act('on')}><Off size={62} strokeWidth={1.5} /></button>
        <h2>Allumer le studio</h2>{!may && <p className="mute">{airs ? 'Tu ne peux pas allumer ce studio' : 'Cette tablette n’est pas un poste qui a l’antenne'}</p>}
        {x ? <div className="nxt1"><span><small>{d ? 'Prochaine émission' : 'Émission'}</small><b>{x.name}{d && `, ${hm(d.start)}`}</b></span><i /><span><small>Durée</small><b>{minutes(d && d.end > d.start ? Math.round((d.end - d.start) / 60000) : x.minutes)}</b></span>{x.people.length > 0 && <><i /><span className="stk">{x.people.slice(0, 7).map((n, i) => <Av key={i} n={n} s={34} />)}</span></>}</div> : <div className="nxt1 bare" />}
      </div>
    </div>
  );
}

export function Starting({ w, can, airs, end, place }: Trip) {
  const { rows } = w.power;
  const bad = rows.filter((r) => r.state === 'warn');
  const wait = rows.some((r) => r.state === 'wait');
  const may = airs && can('studio.power');
  return (
    <div className="tab">
      <Eye id="pgm" ok={w.programme.alive} soft c="bg dim" /><TopBar module="Studio" end={end} />
      <div className="lf"><div><span className="over"><Off size={17} />{place}</span><h2>{wait ? 'Le studio s’allume' : bad.length ? 'Presque prêt' : 'Le studio est prêt'}</h2>
        <p>{bad.length ? bad.map((r) => `${r.name} : ${r.text.charAt(0).toLowerCase()}${r.text.slice(1)}`).join('. ') + '.' : wait ? 'Encore un instant.' : ''}</p>
        {bad.length > 0 && may && <div className="go3"><B c="soft" onClick={() => act('again')}>Réessayer</B><B c="main" onClick={() => act('skip')}>Continuer sans<ArrowRight size={18} /></B></div>}</div>
        <div className="onl"><Lines l={rows} /></div></div>
    </div>
  );
}

export const Ending = ({ w, end, place }: Trip) => (
  <div className="tab rest"><TopBar module="Studio" end={end} />
    <div className="lf"><div><span className="over"><Off size={17} />{place}</span><h2>Le studio se remet en état</h2><p>Vous pouvez partir. Les copies se terminent toutes seules.</p></div><div className="onl"><Lines l={w.power.rows} /></div></div></div>
);

/** Il va s'éteindre : un geste le garde allumé. */
export function Soon({ at, may }: { at: number; may: boolean }) {
  const t = useNow();
  return <div className="soon1" role="status"><Off size={17} /><span>Le studio s’éteint dans <b>{mmss(at - t)}</b></span>{may && <button type="button" onClick={() => act('stay')}>Rester allumé</button>}</div>;
}
