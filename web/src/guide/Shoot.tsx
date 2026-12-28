// Le tournage, vu par le journaliste : l'image, le temps, trois boutons.
import { useEffect, useRef, useState } from 'react';
import { TopBar } from '@strata/ui';
import { Check, Columns2, ImageIcon, Lightbulb, Maximize, MicOff, Monitor, Music, Phone, PhoneOff, RotateCcw, Sparkles, Square, Undo2, X } from 'lucide-react';
import { api, report } from '../api';
import type { Show } from '../types';
import { Mood, post, short2 } from '../bits';
import { now, useNow } from '../util';
import { Far, enter, waits, type Trip } from './Journey';
import { Av, B, Eye, Voice, again, mmss } from './parts';

/** Maintenir le doigt : jamais par erreur. */
function Hold({ off, onDone }: { off: boolean; onDone: () => void }) {
  const [on, setOn] = useState(false);
  const t = useRef(0);
  const stop = () => (clearTimeout(t.current), setOn(false));
  const go = () => {
    if (off || on) return;
    setOn(true);
    t.current = window.setTimeout(() => (setOn(false), onDone()), 1200);
  };
  useEffect(() => () => clearTimeout(t.current), []);
  return <button type="button" className={`stop ${on ? 'held' : ''}`} disabled={off} onPointerDown={go} onPointerUp={stop} onPointerLeave={stop} onPointerCancel={stop} onContextMenu={(e) => e.preventDefault()} onKeyDown={(e) => (e.key === ' ' || e.key === 'Enter') && !e.repeat && go()} onKeyUp={stop}><span><svg viewBox="0 0 80 80"><circle cx="40" cy="40" r="38" /></svg><Square size={19} fill="currentColor" strokeWidth={0} /></span>Terminer<small>Maintenir</small></button>;
}

type Open = '' | 'pc' | 'jingle' | 'guest' | 'light';

/** Les jingles : celui qui passe et ce qu'il en reste, et les touches. */
function Jingles({ s, run, may }: { s: Show; run: { id: string; name: string; at: number; ms: number; mute: boolean } | null; may: boolean }) {
  const [, tick] = useState(0);
  useEffect(() => {
    if (!run) return;
    const t = setInterval(() => tick((n) => n + 1), 100);
    return () => clearInterval(t);
  }, [run?.at]);
  const t = now();
  const left = run ? run.at + run.ms - t : 0;
  return (
    <div className="mid jg">
      {run && <><span className="over"><Music size={17} />{run.name}</span><b className="big">{short2(Math.min(left, run.ms))}</b>{run.mute && <p><MicOff size={18} />Micros coupés, ils reviennent tout seuls</p>}</>}
      <div className="gl">{s.jingles.map((j) => { const on = run?.id === j.id; return <button key={j.id} type="button" className={on ? 'on' : ''} disabled={!may} onClick={() => post('/api/jingle', { id: on ? '' : j.id })}>{on && <i style={{ width: `${Math.max(0, Math.min(100, ((t - run!.at) / run!.ms) * 100))}%` }} />}<b>{j.name}</b><small>{on ? 'Arrêter' : short2(j.ms)}</small></button>; })}</div>
    </div>
  );
}

export function Shoot({ w, s, can, airs, end }: Trip & { s: Show }) {
  const t = useNow();
  const r = w.roll!;
  const [kept, setKept] = useState(false);
  const [asked, setAsked] = useState(false);
  const { redo, hold } = w.guide;
  const long = Math.max(1, s.minutes) * 60000;
  const at = Math.max(0, t - r.zero);
  const left = long - at;
  const pos = (ms: number) => `${Math.min(100, (ms / Math.max(long, at)) * 100)}%`;
  const send = (m: string, p: string, b?: unknown) => api(m, p, b).catch(report);
  const good = () => void api('POST', '/api/guide/mark', { kind: 'good' }).then(() => (setKept(true), setTimeout(() => setKept(false), 1600)), report);
  const again1 = () => (setAsked(true), void send('POST', '/api/guide/mark', { kind: 'redo' }).finally(() => setAsked(false)));
  const voices = w.air.voices ?? [];
  const [open, setOpen] = useState<Open>('');
  const flip = (k: Open) => () => setOpen(open === k ? '' : k);
  const { doc, jingle } = w.insert;
  const off = !!jingle?.mute;
  // Une reprise ou l'image d'attente passe devant tout.
  const busy = !!redo || hold;
  const panel = busy ? '' : open;
  const pc = w.computer?.linked ? w.computer : null;
  const show = (how: string) => post('/api/computer', { how });
  const calls = w.guests.list;
  const waiting = calls.filter((g) => !g.person).length;
  const scenes = w.lights?.scenes ?? [];
  const more = !!pc || s.jingles.length > 0 || calls.length > 0 || scenes.length > 0;
  const [title, text] = redo ? again(redo) : ['', ''];
  return (
    <div className="tab shoot">
      <Eye id="clean" big={!redo && !hold} soft={!!redo || panel === 'pc' || panel === 'jingle'} c={`bg ${redo || panel === 'pc' || panel === 'jingle' ? 'far' : ''}`} /><div className="shade fu" />
      <TopBar module="Studio" end={end}><div className="now"><span className="rec"><i />{r.live ? 'En direct' : 'Tournage'}</span><b>{s.name}</b></div></TopBar>
      {redo ? <div className="redo"><span className="over"><RotateCcw size={17} />{title}</span><blockquote className={redo.text === null ? 'wait' : ''}>{text}</blockquote>{can('studio.redo') && <B c="glass" onClick={() => void send('DELETE', '/api/guide/redo')}><Undo2 size={17} />Annuler</B>}</div>
        : hold ? <div className="redo"><span className="over"><ImageIcon size={17} />Image d’attente à l’antenne</span><blockquote>Le public ne vous voit pas et ne vous entend pas</blockquote></div>
        : <>
          {panel === 'pc' && pc && <div className="mid"><Eye id={doc ? 'clean' : pc.input} ok={!!doc || pc.ok} big c="doc" />{!pc.ok && !doc && <p className="mute">L’ordinateur n’envoie pas d’image</p>}<div className="seg"><button type="button" className={doc === 'full' ? 'on' : ''} disabled={!airs || !can('studio.computer') || !pc.ok} onClick={() => show('full')}><Maximize size={16} />En grand</button><button type="button" className={doc === 'side' ? 'on' : ''} disabled={!airs || !can('studio.computer') || !pc.ok} onClick={() => show('side')}><Columns2 size={16} />À côté</button><button type="button" disabled={!airs || !can('studio.computer') || !doc} onClick={() => show('')}><X size={16} />Retirer</button></div></div>}
          {panel === 'jingle' && <Jingles s={s} run={jingle} may={airs && can('studio.jingle')} />}
          {panel === 'guest' && <div className="sheet"><header><b>À distance</b><button type="button" className="ic" aria-label="Fermer" onClick={() => setOpen('')}><X size={18} /></button></header>{calls.map((g) => <div key={g.id} className="gst"><Far w={w} g={g} /><span><b>{g.name}</b><small className={g.person ? 'air' : ''}>{waits(g)}</small></span>{airs && can('studio.guests') && (g.person ? <B c="soft sm" onClick={() => enter(g, false)}><PhoneOff size={16} />Faire sortir</B> : <B c="main sm" off={!w.guests.linked} onClick={() => enter(g, true)}><Phone size={16} />Faire entrer</B>)}</div>)}{!calls.length && <p className="mute">Personne</p>}</div>}
          {panel === 'light' && <div className="sheet"><header><b>Lumières</b><button type="button" className="ic" aria-label="Fermer" onClick={() => setOpen('')}><X size={18} /></button></header>{scenes.map((x, i) => <button key={x.id} type="button" className={`gst${w.lights!.on === x.id ? ' on' : ''}`} disabled={!airs || !can('studio.lights')} onClick={() => post('/api/lights', { id: x.id })}><Mood i={i} s={38} /><span><b>{x.name}</b></span>{w.lights!.on === x.id && <Check size={18} />}</button>)}</div>}
          {panel !== 'guest' && panel !== 'light' && <div className={`voices${off ? ' cutm' : ''}`}>{s.people.map((p) => <div key={p.id} className={!off && voices.includes(p.id) ? 'on' : ''}><Av n={p.name} s={38} />{off ? <MicOff size={18} /> : <Voice id={p.id} />}</div>)}</div>}
        </>}
      <div className="deck">
        <div className="time"><div><small>{left >= 0 ? 'Temps restant' : 'Dépassement'}</small><strong className={left < 0 ? 'late' : ''}>{mmss(Math.abs(left))}</strong></div>
          <div className="line"><i style={{ width: pos(at) }} />{r.marks.map((m, i) => <em key={i} className={m.kind === 'good' ? '' : 'r'} style={{ left: pos(m.from) }} />)}<span style={{ left: pos(at) }} /></div><small className="tot">{mmss(long)}</small></div>
        <div className={`keys${more ? ' k7' : ''}`}>
          {pc && <button type="button" className={`sm1${doc || panel === 'pc' ? ' kept' : ''}`} disabled={busy} onClick={flip('pc')}><span><Monitor size={22} strokeWidth={1.7} /></span>Ordinateur</button>}
          {s.jingles.length > 0 && <button type="button" className={`sm1${jingle || panel === 'jingle' ? ' kept' : ''}`} disabled={busy} onClick={flip('jingle')}><span><Music size={22} strokeWidth={1.7} /></span>{jingle ? jingle.name : 'Jingles'}</button>}
          <button type="button" className={kept ? 'kept' : ''} disabled={!can('studio.redo') || !!redo || hold || kept || !r.guided} onClick={good}><span>{kept ? <Check size={25} /> : <Sparkles size={25} strokeWidth={1.6} />}</span>{kept ? 'Gardé' : 'Bon moment'}</button>
          {r.live ? <button type="button" className="big" disabled={!can('studio.hold') || !airs} onClick={() => void send('POST', '/api/guide/hold', { on: !hold })}><span className={hold ? 'back' : ''}><ImageIcon size={30} strokeWidth={1.6} /></span>{hold ? 'Revenir à l’antenne' : 'Image d’attente'}</button>
            : <button type="button" className="big" disabled={!can('studio.redo') || !!redo || asked || !r.guided} onClick={again1}><span><RotateCcw size={30} strokeWidth={1.6} /></span>On la refait</button>}
          <Hold off={!can('studio.run') || !airs} onDone={() => void send('POST', '/api/run', { on: false })} />
          {calls.length > 0 && <button type="button" className={`sm1${panel === 'guest' ? ' kept' : ''}`} disabled={busy} onClick={flip('guest')}><span><Phone size={22} strokeWidth={1.7} />{waiting > 0 && <em>{waiting}</em>}</span>À distance</button>}
          {scenes.length > 0 && <button type="button" className={`sm1${panel === 'light' ? ' kept' : ''}`} disabled={busy} onClick={flip('light')}><span className="lit">{w.lights!.on ? <Mood i={scenes.findIndex((x) => x.id === w.lights!.on)} s={60} /> : <Lightbulb size={22} strokeWidth={1.7} />}</span>Lumières</button>}
        </div>
      </div>
    </div>
  );
}
