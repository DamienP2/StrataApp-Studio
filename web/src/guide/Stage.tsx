// L'écran de contrôle (`/ecran/<studio>-<code>`), en 1920 × 1080 mis à l'échelle : la consigne, le décompte, le programme plein écran
// et le temps. `src/retour.rs` dessine la même chose pour une sortie du serveur.
import { useEffect, useState } from 'react';
import { Check, RotateCcw } from 'lucide-react';
import type { LookDoc, StudioSet } from '../plateau/set';
import { Room, emptySits, label, type Sit } from '../Room';
import { connect } from '../live';
import type { Power, Redo, Tried, Wall } from '../types';
import { Lines, Mark } from './Power';
import { hm, now, setClock, useNow } from '../util';
import { Eye, Level, again, asks, first, mmss, useAwake } from './parts';
import './guide.css';

interface Seen {
  name: string | null;
  when: { start: number | null; minutes: number } | null;
  roll: { at: number; live: boolean } | null;
  power: Power;
  off: boolean;
  test: { id: string; name: string; role: string; cam: string; shot: string | null; light: '' | 'dark' | 'bright' | null; state: Tried; other: string | null } | null;
  count: { at: number; live: boolean } | null;
  redo: Redo | null;
  hold: boolean;
  ended: number;
  next: string | null;
  zone: string | null;
  set: StudioSet;
  look: LookDoc[] | null;
  walls: Wall[];
  /** Qui est assis où. */
  seats: Sit[] | null;
}

/** Le plateau, tel qu'il est à cet instant. */
function Set3({ s, code, dark, ...p }: { s: Seen; code: string; dark?: boolean } & Pick<Parameters<typeof Room>[0], 'view' | 'state' | 'names' | 'c'>) {
  const l = s.seats ?? [];
  const sits = [...l, ...emptySits(l, s.set)];
  return <Room set={s.set} sits={sits} looks={dark ? [] : s.look} walls={s.walls} free={false} url={(f) => `/e/api/${code}/decor/${f}`} {...p} />;
}

const Ring = ({ r, v }: { r: number; v: number }) => <svg className="rg" viewBox="0 0 400 400"><circle cx="200" cy="200" r={r} /><circle cx="200" cy="200" r={r} className="v" strokeDasharray={`${2 * Math.PI * r * Math.max(0, Math.min(1, v))} 9999`} transform="rotate(-90 200 200)" /></svg>;

function Count({ at }: { at: number }) {
  const [, tick] = useState(0);
  useEffect(() => {
    let f = requestAnimationFrame(function go() {
      tick((n) => n + 1);
      f = requestAnimationFrame(go);
    });
    return () => cancelAnimationFrame(f);
  }, []);
  const left = at - now();
  return <div className="plx cen"><Eye id="pgm" soft c="far" /><div className="cnt"><Ring r={190} v={left / 5000} /><b>{Math.max(1, Math.ceil(left / 1000))}</b></div><span>On commence</span></div>;
}

/** Le cadre, la lumière, le micro. Une image qu'on vient de demander a deux secondes pour arriver. */
function Checks({ image, dim, mic }: { image: boolean; dim: boolean; mic: '' | 'ok' | 'warn' }) {
  const [late, setLate] = useState(false);
  useEffect(() => {
    const t = setTimeout(() => setLate(true), 2000);
    return () => clearTimeout(t);
  }, []);
  const none = late ? 'warn' : '';
  return <div className="ck1">{([['Cadre', image ? 'ok' : none], ['Lumière', !image ? none : dim ? 'warn' : 'ok'], ['Micro', mic]] as const).map(([a, k]) => <div key={a} className={k === 'warn' ? 'ko' : ''}><Mark s={k} z={30} /><b>{a}</b></div>)}</div>;
}

function Face({ s, code }: { s: Seen; code: string }) {
  const t = useNow();
  if (s.count && !(s.roll && s.count.at <= now())) return <Count at={s.count.at} />;
  if (s.roll) {
    if (s.redo) {
      const [a, b] = again(s.redo);
      return <div className="plx qt"><Eye id="pgm" soft c="far" /><span className="over"><RotateCcw size={44} strokeWidth={1.7} />{a}</span><blockquote className={b.length > 90 ? 'long' : ''}>{b}</blockquote></div>;
    }
    // Sans durée prévue : le temps écoulé suffit.
    const long = (s.when?.minutes ?? 30) * 60000;
    const left = long - (t - s.roll.at);
    const soon = long > 0 && left <= 300_000;
    return (
      <div className="plx"><Eye id="pgm" big /><div className="shade low" /><span className={`rec ${s.hold ? 'wait' : ''}`}><i />{s.hold ? 'Image d’attente' : s.roll.live ? 'En direct' : 'Tournage'}</span>
        <div className={`tms ${soon ? 'soon' : ''}`}><div><small>Écoulé</small><b>{mmss(Math.max(0, t - s.roll.at))}</b></div>
          {soon ? <div className="nx"><small>Pensez à</small><b>Conclure</b></div> : s.next && <div className="nx"><small>Ensuite</small><b>{s.next}</b></div>}
          {long > 0 && <div className="left"><small>{left >= 0 ? 'Restant' : 'Dépassement'}</small><b>{mmss(Math.abs(left))}</b></div>}
          {long > 0 && <i><em style={{ width: `${Math.min(100, Math.max(0.5, ((t - s.roll.at) / long) * 100))}%` }} /></i>}</div></div>
    );
  }
  if (s.test) {
    const { id, name, role, cam, shot, state } = s.test;
    const [warn, ask] = asks(name, state, s.test.other ?? '');
    const image = s.test.light !== null;
    const dim = s.test.light === 'dark' ? 'Il manque de lumière' : s.test.light === 'bright' ? 'Il y a trop de lumière' : '';
    const say = warn || dim || (state === 'ok' ? `C’est bon, merci ${first(name)}` : ask);
    const mic = state === 'ok' ? 'ok' : ['wait', 'dark'].includes(state) ? '' : 'warn';
    return (
      <div className="plx pst"><div className="big1"><Eye id={cam} ok={image} big /><svg viewBox="0 0 1600 900"><path d="M533 0V900M1067 0V900M0 300H1600M0 600H1600" /></svg>{shot && <span>{shot}</span>}</div>
        <aside><small>{role}</small><h1>{name}</h1><Checks key={cam} image={image} dim={!!dim} mic={mic} /><p className={warn || dim ? 'warn' : state === 'ok' ? 'ok' : ''}>{say}</p></aside>
        <Set3 s={s} code={code} c="mini3" view={{ size: 4.5, tilt: 34, cx: 0, cy: 0.02 }} state={{ focus: id, air: cam, lamps: false }} names={(x) => x === id && label(true, 'Ici')} />
        <Level id={id} good={state === 'ok'} /></div>
    );
  }
  if (s.power.mode === 'starting' || s.power.mode === 'ending') {
    const done = s.power.rows.filter((r) => r.state !== 'wait').length;
    const on = s.power.mode === 'starting';
    return <div className="plx cs3"><Set3 s={s} code={code} dark={!on && s.power.rows.some((r) => r.id === 'lights' && r.text === 'Éteintes')} c="full" view={{ size: 6.2, tilt: 30, cx: 0.42, cy: -0.05, turn: 41 + done * 0.8 }} state={{ beams: on && done > 0 }} /><div className="csl"><h1>{!on ? 'Le studio se remet en état' : done < s.power.rows.length ? 'Le studio s’allume' : 'Le studio est prêt'}</h1><Lines l={s.power.rows} z={30} /></div></div>;
  }
  if (s.power.mode === 'off' && s.off) return <div className="plx" />;
  if (s.ended && t - s.ended < 60_000) return <div className="plx cen"><Eye id="pgm" soft c="far" /><div className="okc"><Check size={120} strokeWidth={1.5} /></div><h1>C’est tourné, merci</h1><span>Vous n’êtes plus enregistrés</span></div>;
  return <div className="plx cen idle"><Eye id="pgm" soft c="far" /><b>{hm(t)}</b><h1>{s.name ?? 'Studio'}</h1>{s.when?.start && s.when.start > t && <span>À {hm(s.when.start)}</span>}</div>;
}

export function Stage({ code }: { code: string }) {
  const [s, setS] = useState<Seen | null>(null);
  const [why, setWhy] = useState('');
  const [z, setZ] = useState(1);
  useAwake();
  useEffect(() => {
    connect(`/e/api/${code}/live`);
    const fit = () => setZ(Math.min(innerWidth / 1920, innerHeight / 1080));
    fit();
    addEventListener('resize', fit);
    let on = true;
    let had = '';
    void (async () => {
      while (on) {
        try {
          const r = await fetch(`/e/api/${code}/state`, { signal: AbortSignal.timeout(4000) });
          if (r.status === 404) setWhy('Cette adresse ne marche plus');
          else if (r.ok) {
            const v = (await r.json()) as { now: number; state: Seen };
            setClock(v.now, v.state.zone);
            const k = JSON.stringify(v.state);
            if (k !== had) (setS(v.state), (had = k));
            setWhy('');
          } else setWhy('Studio ne répond pas');
        } catch {
          setWhy('Studio ne répond pas');
        }
        await new Promise((r) => setTimeout(r, 250));
      }
    })();
    return () => ((on = false), removeEventListener('resize', fit));
  }, [code]);
  return <div className="stg st-dark"><div style={{ transform: `translate(-50%, -50%) scale(${z})` }}>{s && <Face s={s} code={code} />}{why && <p className="lost">{why}</p>}</div></div>;
}
