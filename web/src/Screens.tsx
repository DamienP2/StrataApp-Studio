// L'écran de retour d'un studio (`/retour/<nom>`) : la personne qu'on essaie, le décompte, le programme, le prompteur.
// `#prompteur` : le texte seul. `src/retour.rs` dessine l'essentiel pour une sortie du serveur.
import './touch/touch.css';
import { useEffect, useRef, useState } from 'react';
import type { LookDoc, StudioSet } from './plateau/set';
import { Room, emptySits, type Sit } from './Room';
import { connect } from './live';
import type { Power, Redo, State, Tried, Wall } from './types';
import { hm, now, setClock, useNow } from './util';
import { Eye, again, asks, first, mmss, useAwake } from './guide/parts';
import { Meter } from './touch/kit';

interface Seen {
  studio: string;
  name: string | null;
  when: { start: number | null; minutes: number } | null;
  roll: { at: number; live: boolean } | null;
  power: Power;
  off: boolean;
  test: { id: string; name: string; role: string; cam: string; shot: string | null; light: '' | 'dark' | 'bright' | null; state: Tried; other: string | null; page: string; remote: boolean; tall: boolean } | null;
  count: { at: number; live: boolean } | null;
  redo: Redo | null;
  hold: boolean;
  ended: number;
  next: string | null;
  prompt: State['prompt'] | null;
  script: string | null;
  zone: string | null;
  set: StudioSet;
  look: LookDoc[] | null;
  walls: Wall[];
  seats: Sit[] | null;
}

/** Le texte défile seul ; la ligne à lire reste à la même hauteur. */
function Reader({ text, p }: { text: string; p: State['prompt'] }) {
  const box = useRef<HTMLDivElement>(null);
  const cur = useRef(p);
  cur.current = p;
  const at = useRef(NaN);
  useEffect(() => {
    let r = 0;
    const go = () => {
      r = requestAnimationFrame(go);
      const b = box.current;
      if (!b) return;
      const { pos, on, wpm, at: t } = cur.current;
      const l = b.querySelectorAll<HTMLElement>('i');
      const k = Math.max(0, Math.min(l.length, pos + (on ? ((now() - t) / 60000) * wpm : 0)));
      const e = l[Math.min(l.length - 1, Math.floor(k))];
      if (!e) return;
      // D'un mot à l'autre, la ligne monte sans à-coup.
      let [a, z] = [Math.floor(k), Math.floor(k)];
      while (a > 0 && l[a - 1].offsetTop === e.offsetTop) a--;
      while (z < l.length - 1 && l[z + 1].offsetTop === e.offsetTop) z++;
      const to = e.offsetTop + ((k - a) / (z - a + 1)) * (l[z + 1] ? l[z + 1].offsetTop - e.offsetTop : e.offsetHeight);
      at.current = Number.isNaN(at.current) || Math.abs(to - at.current) > innerHeight ? to : at.current + (to - at.current) * 0.12;
      b.style.transform = `translateY(${-at.current}px)`;
    };
    r = requestAnimationFrame(go);
    return () => cancelAnimationFrame(r);
  }, [text]);
  return <div className="rdr"><div ref={box}>{text.split(/\n/).map((x, i) => <p key={i}>{x.split(/\s+/).filter(Boolean).map((m, j) => <span key={j}><i>{m}</i> </span>)}</p>)}</div><em /></div>;
}

function Face({ s, code, only }: { s: Seen; code: string; only: boolean }) {
  const t = useNow();
  const text = s.script?.trim();
  if (only) return <div className="ret">{text && s.prompt ? <Reader text={text} p={s.prompt} /> : <div className="idle"><div><p>{s.studio}</p><h1>Prompteur</h1></div></div>}</div>;
  if (s.count && !(s.roll && s.count.at <= t)) {
    const n = Math.max(1, Math.ceil((s.count.at - t) / 1000));
    return <div className="ret cd1"><Eye id="pgm" soft /><b key={n}>{n}</b><p>Silence sur le plateau</p></div>;
  }
  if (s.roll) {
    if (s.redo) {
      const [a, b] = again(s.redo);
      return <div className="ret say1"><Eye id="pgm" soft /><div><p>{a}</p><h1>{b}</h1></div></div>;
    }
    const long = (s.when?.minutes ?? 0) * 60000;
    const run = t - s.roll.at;
    const left = long - run;
    const time = <div className="tl2"><span><i className={s.hold ? 'wt1' : ''} />{s.hold ? 'Pause' : s.roll.live ? 'En direct' : 'Enregistrement'}</span><b className={long && left < 120_000 ? 'hot' : ''}>{mmss(long ? Math.abs(left) : run)}</b>{long > 0 && <small>{left < 0 ? 'de dépassement' : 'restantes'}</small>}</div>;
    if (s.hold) return <div className="ret say1"><Eye id="pgm" soft /><div><h1>Pause</h1></div>{time}</div>;
    if (text && s.prompt?.show) return <div className="ret"><Reader text={text} p={s.prompt} /><div className="pip"><Eye id="pgm" /></div>{time}</div>;
    return <div className="ret"><div className="full"><Eye id="pgm" big /></div>{time}</div>;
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
  return <div className="ret idle"><Eye id="pgm" soft /><div>{end ? <><h1>C’est tourné, merci</h1><p>Vous n’êtes plus enregistrés</p></> : <><p>{s.studio}</p><h1>{s.name ?? 'Bienvenue'}</h1><p>{s.when?.start && s.when.start > t ? `À ${hm(s.when.start)}` : hm(t)}</p></>}</div></div>;
}

export function Screen({ code, room }: { code?: string; room?: string }) {
  const [door, setDoor] = useState(code ?? '');
  const [s, setS] = useState<Seen | null>(null);
  const [why, setWhy] = useState('');
  const only = location.hash === '#prompteur';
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
          setWhy(r.ok ? '' : r.status === 404 ? 'Ce studio n’existe plus' : 'Studio ne répond pas');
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
  return <>{s && <Face s={s} code={door} only={only} />}{why && <p className="lost1">{why}</p>}</>;
}
