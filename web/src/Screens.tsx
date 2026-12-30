// L'écran de retour d'un studio (`/<studio>/retour`) : la personne qu'on essaie, le décompte, le programme.
// `src/retour.rs` dessine l'essentiel pour une sortie du serveur.
import './touch/touch.css';
import { useEffect, useState } from 'react';
import type { LookDoc, StudioSet } from './plateau/set';
import { Room, emptySits, type Sit } from './Room';
import { whyNot } from './api';
import { connect } from './live';
import type { Power, Tried, Wall } from './types';
import { hm, setClock, useNow } from './util';
import { Eye, asks, first, mmss, useAwake } from './guide/parts';
import { Meter, Room1 } from './touch/kit';

interface Seen {
  studio: string;
  number: number;
  name: string | null;
  when: { start: number | null; minutes: number } | null;
  roll: { at: number; live: boolean } | null;
  power: Power;
  off: boolean;
  test: { id: string; name: string; role: string; cam: string; shot: string | null; light: '' | 'dark' | 'bright' | null; state: Tried; other: string | null; page: string; remote: boolean; tall: boolean } | null;
  count: { at: number; live: boolean } | null;
  ended: number;
  next: string | null;
  zone: string | null;
  set: StudioSet;
  look: LookDoc[] | null;
  walls: Wall[];
  seats: Sit[] | null;
}

function Face({ s, code }: { s: Seen; code: string }) {
  const t = useNow();
  const sign = <span className="ids"><Room1 n={s.number} name={s.studio} /></span>;
  if (s.count && !(s.roll && s.count.at <= t)) {
    const n = Math.max(1, Math.ceil((s.count.at - t) / 1000));
    return <div className="ret cd1"><Eye id="pgm" soft /><b key={n}>{n}</b><p>Silence sur le plateau</p></div>;
  }
  if (s.roll) {
    const long = (s.when?.minutes ?? 0) * 60000;
    const run = t - s.roll.at;
    const left = long - run;
    const time = <div className="tl2"><span><i />{s.roll.live ? 'En direct' : 'Enregistrement'}</span><b className={long && left < 120_000 ? 'hot' : ''}>{mmss(long ? Math.abs(left) : run)}</b>{long > 0 && <small>{left < 0 ? 'de dépassement' : 'restantes'}</small>}</div>;
    return <div className="ret"><div className="full"><Eye id="pgm" big /></div>{sign}{time}</div>;
  }
  if (s.test) {
    const { id, name, role, cam, state, page, light } = s.test;
    const n = first(name).startsWith('Place') ? '' : first(name);
    const [warn, says] = asks(name, state, s.test.other ?? '');
    const dim = light === 'dark' ? 'Il manque de lumière' : light === 'bright' ? 'Il y a trop de lumière' : '';
    const mic = page === 'micro' || !page || page === 'distance';
    const ok = state === 'ok';
    const h = page === 'cadre' ? `${n ? `${n}, r` : 'R'}egardez la caméra` : page === 'camera' ? n || name : page === 'distance' ? n || name : ok ? (n ? `Merci ${n}` : 'Merci') : warn || (n ? `${n}, dites quelques mots` : 'Dites quelques mots') || says;
    return <div className="ret" key={cam}><div className="full"><Eye id={cam} ok={light !== null} big />{s.test.tall && <span className="g916" />}
      {page === 'fonction' && <span className={`dr lk3${s.test.tall ? ' tall' : ''}`}><span><span className="bas"><span className="nm"><b>{name}</b>{role && <small>{role}</small>}</span></span></span></span>}</div>
      {sign}
      {page !== 'fonction' && <div className="lo"><h1>{h}</h1>{mic ? <Meter id={`~${id}`} n={44} /> : <p className={dim ? 'warn' : ''}>{dim || (s.test.remote ? 'À distance' : (s.test.shot ?? ''))}</p>}</div>}</div>;
  }
  const { mode, rows } = s.power;
  if (mode === 'starting' || mode === 'ending') {
    const done = rows.filter((r) => r.state !== 'wait').length;
    const l = s.seats ?? [];
    return <div className="ret boot2"><Room c="bgr" set={s.set} sits={[...l, ...emptySits(l, s.set)]} looks={mode === 'ending' && rows.some((r) => r.id === 'lights' && r.text === 'Éteintes') ? [] : s.look} walls={s.walls} url={(f) => `/e/api/${code}/decor/${f}`} view={{ size: 6.2, tilt: 30, cx: 0, cy: -0.05, turn: 41 + done * 0.8 }} state={{ lamps: true }} /><div className="lo"><h1>{mode === 'starting' ? 'Le studio s’allume' : 'Le studio se remet en état'}</h1><span className="br"><i style={{ width: `${(done / Math.max(1, rows.length)) * 100}%` }} /></span></div></div>;
  }
  if (mode === 'off' && s.off) return <div className="ret" />;
  const end = s.ended > 0 && t - s.ended < 60_000;
  return <div className="ret idle"><div className="sroom">{s.number > 0 && <span className={`big1${s.number > 9 ? ' two' : ''}`} aria-hidden>{s.number}</span>}<div>{end ? <><h1>C’est tourné, merci</h1><p>Vous n’êtes plus enregistrés</p></> : <><h1>{s.studio}</h1>{s.name && <p>{s.name}</p>}<p>{s.when?.start && s.when.start > t ? `À ${hm(s.when.start)}` : hm(t)}</p></>}</div></div></div>;
}

export function Screen({ code, room }: { code?: string; room?: string }) {
  const [door, setDoor] = useState(code ?? '');
  const [s, setS] = useState<Seen | null>(null);
  const [why, setWhy] = useState('');
  useAwake();
  useEffect(() => {
    let on = true;
    const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
    void (async () => {
      let d = code ?? '';
      while (on && !d) {
        try {
          const r = await fetch(`/s/~${room}/api/me`, { signal: AbortSignal.timeout(4000) });
          if (r.ok) d = ((await r.json()) as { door: string }).door;
          setWhy(r.ok ? '' : whyNot(await r.text()));
        } catch {
          setWhy('Studio ne répond pas');
        }
        if (!d) await wait(2000);
      }
      if (!on) return;
      setDoor(d);
      connect(`/e/api/${d}/live`);
      let had = '';
      while (on) {
        try {
          const r = await fetch(`/e/api/${d}/state`, { signal: AbortSignal.timeout(4000) });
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
        await wait(250);
      }
    })();
    return () => void (on = false);
  }, [code, room]);
  useEffect(() => void (s && (document.title = `${s.studio}, retour`)), [s?.studio]);
  return <>{s && <Face s={s} code={door} />}{why && <p className="lost1">{why}</p>}</>;
}
