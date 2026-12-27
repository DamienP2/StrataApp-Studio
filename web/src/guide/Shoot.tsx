// Le tournage, vu par le journaliste : l'image, le temps, trois boutons.
import { useEffect, useRef, useState } from 'react';
import { TopBar } from '@strata/ui';
import { Check, ImageIcon, RotateCcw, Sparkles, Square, Undo2 } from 'lucide-react';
import { api, report } from '../api';
import type { Show } from '../types';
import { useNow } from '../util';
import type { Trip } from './Journey';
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
  const [title, text] = redo ? again(redo) : ['', ''];
  return (
    <div className="tab shoot">
      <Eye id="clean" big={!redo && !hold} soft={!!redo} c={`bg ${redo ? 'far' : ''}`} /><div className="shade fu" />
      <TopBar module="Studio" end={end}><div className="now"><span className="rec"><i />{r.live ? 'En direct' : 'Tournage'}</span><b>{s.name}</b></div></TopBar>
      {redo ? <div className="redo"><span className="over"><RotateCcw size={17} />{title}</span><blockquote className={redo.text === null ? 'wait' : ''}>{text}</blockquote>{can('studio.redo') && <B c="glass" onClick={() => void send('DELETE', '/api/guide/redo')}><Undo2 size={17} />Annuler</B>}</div>
        : hold ? <div className="redo"><span className="over"><ImageIcon size={17} />Image d’attente à l’antenne</span><blockquote>Le public ne vous voit pas et ne vous entend pas</blockquote></div>
        : <div className="voices">{s.people.map((p) => <div key={p.id} className={voices.includes(p.id) ? 'on' : ''}><Av n={p.name} s={38} /><Voice id={p.id} /></div>)}</div>}
      <div className="deck">
        <div className="time"><div><small>{left >= 0 ? 'Temps restant' : 'Dépassement'}</small><strong className={left < 0 ? 'late' : ''}>{mmss(Math.abs(left))}</strong></div>
          <div className="line"><i style={{ width: pos(at) }} />{r.marks.map((m, i) => <em key={i} className={m.kind === 'good' ? '' : 'r'} style={{ left: pos(m.from) }} />)}<span style={{ left: pos(at) }} /></div><small className="tot">{mmss(long)}</small></div>
        <div className="keys">
          <button type="button" className={kept ? 'kept' : ''} disabled={!can('studio.redo') || !!redo || hold || kept || !r.guided} onClick={good}><span>{kept ? <Check size={25} /> : <Sparkles size={25} strokeWidth={1.6} />}</span>{kept ? 'Gardé' : 'Bon moment'}</button>
          {r.live ? <button type="button" className="big" disabled={!can('studio.hold') || !airs} onClick={() => void send('POST', '/api/guide/hold', { on: !hold })}><span className={hold ? 'back' : ''}><ImageIcon size={30} strokeWidth={1.6} /></span>{hold ? 'Revenir à l’antenne' : 'Image d’attente'}</button>
            : <button type="button" className="big" disabled={!can('studio.redo') || !!redo || asked || !r.guided} onClick={again1}><span><RotateCcw size={30} strokeWidth={1.6} /></span>On la refait</button>}
          <Hold off={!can('studio.run') || !airs} onDone={() => void send('POST', '/api/run', { on: false })} />
        </div>
      </div>
    </div>
  );
}
