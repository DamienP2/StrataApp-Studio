// Après le tournage : l'émission sans les passages refaits. On écoute, on remet, on ajuste, puis on valide.
import { useEffect, useMemo, useRef, useState } from 'react';
import { TopBar } from '@strata/ui';
import { ArrowRight, Check, Download, Pause, Play, Power, Server, Sparkles } from 'lucide-react';
import { api, here, report, said } from '../api';
import type { Mark, Take } from '../types';
import { size } from '../util';
import type { Trip } from './Journey';
import { Lines, act, type Line } from './Power';
import { B, Eye, Steps, lasts, mmss, of } from './parts';

const NAME = (m: Mark) => (m.kind === 'hold' ? 'Image d’attente' : m.question ? 'On reprend la question' : 'On reprend la réponse');

const ICON: Record<string, string> = { pgm: 'pgm', clean: 'clean', cam: 'iso', mic: 'mics', project: 'project', extract: 'extract', mp3: 'mp3', vertical: 'vertical' };

/** Tout ce que laisse le tournage, rangé : les caméras et les micros ensemble, les extraits ensemble. */
function files(t: Take, id: string, may: boolean): Line[] {
  const l: Line[] = [];
  const kinds = [...new Set(t.items.map((i) => i.kind))];
  for (const k of kinds) {
    const some = t.items.filter((i) => i.kind === k);
    const many = ['cam', 'mic', 'extract'].includes(k) && some.length > 1;
    for (const g of many ? [some] : some.map((i) => [i])) {
      const [i] = g;
      const lost = g.find((x) => x.error);
      const bytes = g.reduce((n, x) => n + x.size, 0);
      const name = !many ? i.name : k === 'cam' ? 'Caméras séparées' : k === 'mic' ? 'Micros séparés' : 'Extraits';
      const what = many ? `${g.length} fichiers, ${size(bytes)}` : k === 'project' ? 'Pour Premiere et DaVinci, coupes faites' : size(bytes);
      const link = may && !many && !i.busy && i.size > 0 && <a className="ic" title="Télécharger" aria-label="Télécharger" href={here(`/api/takes/${id}/${i.id}/file`)} download><Download size={17} /></a>;
      l.push({ id: i.id, icon: ICON[k] ?? k, name, text: lost ? said(lost.error) : g.some((x) => x.busy) ? `En cours${bytes ? `, ${size(bytes)}` : ''}` : what, state: lost ? 'warn' : g.some((x) => x.busy) ? 'wait' : 'ok', end: link || undefined });
    }
  }
  return l;
}

export function Review({ w, can, airs, end, id, onClose }: Trip & { id: string; onClose: () => void }) {
  const r = w.review.find((x) => x.id === id);
  const [t, setT] = useState<Take | null>(null);
  const [wave, setWave] = useState<{ long: number; peaks: number[] } | null>(null);
  const [tab, setTab] = useState<'cuts' | 'good'>('cuts');
  const [at, setAt] = useState(0);
  const [playing, setPlaying] = useState(false);
  /** Un passage écouté pour lui-même : il n'est pas sauté. */
  const solo = useRef<Mark | null>(null);
  const video = useRef<HTMLVideoElement>(null);
  const strip = useRef<HTMLDivElement>(null);
  const read = () => api<Take>('GET', `/api/takes/${id}`).then(setT, (e) => (report(e), onClose()));
  useEffect(() => void read(), [id, r?.ready, r?.state]);
  // Les copies et les fichiers qui se font encore.
  useEffect(() => {
    if (r?.state !== 'ok') return;
    const k = setInterval(read, 2000);
    return () => clearInterval(k);
  }, [id, r?.state]);
  useEffect(() => {
    if (r?.ready) api<{ long: number; peaks: number[] }>('GET', `/api/takes/${id}/wave`).then(setWave, report);
  }, [id, r?.ready]);
  const long = wave?.long ?? (t ? t.end - t.at : 1);
  const marks = useMemo(() => [...(t?.marks ?? [])].map((m) => ({ ...m, to: Math.min(m.to || long, long) })).sort((a, b) => a.from - b.from), [t, long]);
  const cuts = marks.filter((m) => m.kind !== 'good');
  const good = marks.filter((m) => m.kind === 'good');
  const gone = useMemo(() => {
    const l: [number, number][] = [];
    for (const m of cuts.filter((c) => c.on)) {
      const x = l.at(-1);
      if (x && m.from <= x[1]) x[1] = Math.max(x[1], m.to);
      else l.push([m.from, m.to]);
    }
    return l;
  }, [marks]);
  const kept = long - gone.reduce((n, [a, b]) => n + b - a, 0);
  // La lecture suit l'émission : elle saute ce qui est retiré.
  useEffect(() => {
    let f = 0;
    const tick = () => {
      const v = video.current;
      if (v) {
        const ms = v.currentTime * 1000;
        const s = solo.current;
        if (s) {
          if (ms >= s.to) (v.pause(), (solo.current = null));
        } else if (!v.paused) {
          const c = gone.find(([a, b]) => ms >= a && ms < b - 40);
          if (c) c[1] >= long - 100 ? v.pause() : (v.currentTime = c[1] / 1000);
        }
        setAt(ms);
      }
      f = requestAnimationFrame(tick);
    };
    f = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(f);
  }, [gone, long]);
  const seek = (ms: number) => {
    solo.current = null;
    if (video.current) video.current.currentTime = ms / 1000;
  };
  const hear = (m: Mark) => {
    const v = video.current;
    if (!v) return;
    if (solo.current?.id === m.id && !v.paused) return v.pause();
    v.currentTime = m.from / 1000;
    solo.current = m;
    void v.play();
  };
  const flip = () => {
    const v = video.current;
    if (v) v.paused ? ((solo.current = null), void v.play()) : v.pause();
  };
  const change = (m: Mark, b: Partial<Mark>) => {
    setT((x) => x && { ...x, marks: x.marks.map((y) => (y.id === m.id ? { ...y, ...b } : y)) });
    void api('PATCH', `/api/takes/${id}/marks/${m.id}`, b).catch((e) => (report(e), read()));
  };
  const busy = r?.state === 'busy';
  const may = can('studio.files.finish') && !busy;
  /** Déplacer un bord : au doigt, l'image suit. */
  const drag = (m: Mark, side: 'from' | 'to') => (e: React.PointerEvent) => {
    if (!may) return;
    e.stopPropagation();
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    const box = strip.current!.getBoundingClientRect();
    video.current?.pause();
    let v = m[side];
    const move = (x: PointerEvent) => {
      const ms = Math.round(Math.max(0, Math.min(1, (x.clientX - box.left) / box.width)) * long);
      v = side === 'from' ? Math.min(ms, m.to - 300) : Math.max(ms, m.from + 300);
      setT((y) => y && { ...y, marks: y.marks.map((z) => (z.id === m.id ? { ...z, [side]: v } : z)) });
      seek(v);
    };
    const up = () => {
      el.removeEventListener('pointermove', move);
      if (v !== m[side]) change(m, { [side]: v });
    };
    el.addEventListener('pointermove', move);
    el.addEventListener('pointerup', up, { once: true });
    el.addEventListener('pointercancel', up, { once: true });
  };
  const valid = () => void api('POST', `/api/takes/${id}/finish`).catch(report);
  const film = t && (t.items.find((i) => i.kind === 'pgm' && i.file.endsWith('.mp4')) ?? t.items.find((i) => i.kind === 'vertical' && i.file.endsWith('.mp4')));
  const pc = (ms: number) => `${(ms / long) * 100}%`;
  const shown = tab === 'cuts' ? cuts : good;
  const place = solo.current ? at : at - gone.reduce((n, [a, b]) => n + Math.max(0, Math.min(at, b) - a), 0);
  if (r?.state === 'ok') {
    const show = r.name.replace(/ \d{4}-\d\d-\d\d$/, '');
    const n = good.filter((m) => m.on).length;
    return (
      <div className="tab done"><Eye id="pgm" ok={w.programme.alive} soft c="bg dim" /><TopBar module="Studio" end={end}><Steps on={4} /></TopBar>
        <div className="lf"><div><span className="over okk"><Check size={18} strokeWidth={2.4} />Tout est enregistré</span><h2>{show} est {w.store ? 'au montage' : 'prêt'}</h2>
          <p>{mmss(kept)}{n > 0 && `, ${n} extrait${n > 1 ? 's' : ''}`}</p>{w.store && <p className="pth"><Server size={17} />{[w.store.name, ...w.store.dir.split('/').filter(Boolean), show].join(' / ')}</p>}
          <div className="go3">{can('studio.files') && <B c="soft" onClick={() => (location.hash = 'enregistrements')}>Voir les fichiers</B>}{airs && can('studio.power') && w.power.mode === 'on' ? <><B c="soft" onClick={onClose}>Accueil</B><B c="main" onClick={() => (onClose(), act('off'))}><Power size={18} />Éteindre le studio</B></> : <B c="main" onClick={onClose}>Accueil<ArrowRight size={18} /></B>}</div></div>
          <div className="onl">{t && <Lines l={files(t, id, can('studio.files.download'))} />}</div></div></div>
    );
  }
  return (
    <div className="tab">
      <TopBar module="Studio" end={end}><Steps on={4} /></TopBar>
      <div className="fin">
        <div className="play">{r?.ready && film ? <video ref={video} src={here(`/api/takes/${id}/${film.id}/play`)} preload="auto" playsInline onPlay={() => setPlaying(true)} onPause={() => setPlaying(false)} onClick={flip} /> : <p className="mute">{r?.ready ? 'Ce format ne se lit pas dans la page' : 'L’enregistrement se ferme…'}</p>}
          {r?.ready && film && <><div className="shade" /><button type="button" className={`pl ${playing ? 'going' : ''}`} aria-label={playing ? 'Pause' : 'Lire'} onClick={flip}>{playing ? <Pause size={24} fill="currentColor" strokeWidth={0} /> : <Play size={24} fill="currentColor" strokeWidth={0} />}</button><div className="tc"><b>{mmss(place)}</b><span>{mmss(kept)}</span></div></>}</div>
        <aside>
          <div className="tabs"><button type="button" className={tab === 'cuts' ? 'on' : ''} onClick={() => setTab('cuts')}>Passages retirés<small>{cuts.filter((m) => m.on).length}</small></button><button type="button" className={tab === 'good' ? 'on' : ''} onClick={() => setTab('good')}>Extraits<small>{good.filter((m) => m.on).length}</small></button></div>
          <div className="all">{shown.map((m) => <div className={`ln ${m.on ? '' : 'off'}`} key={m.id}><button className="ic" type="button" aria-label="Écouter" disabled={!r?.ready} onClick={() => hear(m)}><Play size={14} fill="currentColor" strokeWidth={0} /></button><span title={m.text || undefined}><b>{m.kind === 'good' ? (m.who ? `Extrait ${of(m.who)}` : 'Extrait') : NAME(m)}</b><small>{mmss(m.from)} · {lasts(m.to - m.from)}</small></span><B c="link" off={!may} onClick={() => change(m, { on: !m.on })}>{m.on === (m.kind === 'good') ? 'Retirer' : m.kind === 'good' ? 'Garder' : 'Remettre'}</B></div>)}{!shown.length && <p className="mute">{tab === 'cuts' ? 'Rien n’a été refait' : 'Aucun bon moment noté'}</p>}</div>
          <div className="sum"><div><small>Tout le tournage</small><b>{mmss(long)}</b></div><div><small>Émission</small><b>{mmss(kept)}</b></div></div>
        </aside>
        <div className="tml">
          <div className="wv" ref={strip} onPointerDown={(e) => { const b = e.currentTarget.getBoundingClientRect(); seek(((e.clientX - b.left) / b.width) * long); }}>
            <Wave peaks={wave?.peaks} at={at / long} gone={gone.map(([a, b]) => [a / long, b / long])} />
            {cuts.filter((m) => m.on).map((m) => <u key={m.id} style={{ left: pc(m.from), width: pc(m.to - m.from) }}><i className="g" onPointerDown={drag(m, 'from')} /><i className="g r" onPointerDown={drag(m, 'to')} /></u>)}
            <b style={{ left: pc(at) }} />
          </div>
          <div className="flags">{good.filter((m) => m.on).map((m) => <button type="button" key={m.id} style={{ left: `clamp(50px, ${pc((m.from + m.to) / 2)}, calc(100% - 50px))` }} onClick={() => (setTab('good'), hear(m))}><Sparkles size={13} />{m.who || 'Extrait'}<small>{mmss(m.to - m.from)}</small></button>)}</div>
        </div>
      </div>
      <footer className="ft"><B c="soft" onClick={onClose}>{busy ? 'Accueil' : 'Finir plus tard'}</B><i />{r?.state === 'error' && <span className="bad">{said(r.error)}</span>}{busy ? <div className="making"><span>Fabrication de l’émission</span><i><u style={{ width: `${r?.progress ?? 0}%` }} /></i><b>{r?.progress ?? 0} %</b></div> : can('studio.files.finish') && <B c="main" off={!r?.ready || !wave} onClick={valid}><Check size={18} />Valider l’émission</B>}</footer>
    </div>
  );
}

/** Le son de l'émission sur une ligne. */
function Wave({ peaks, at, gone }: { peaks?: number[]; at: number; gone: number[][] }) {
  const ref = useRef<HTMLCanvasElement>(null);
  const [w, setW] = useState(0);
  useEffect(() => {
    const o = new ResizeObserver(([e]) => setW(e.contentRect.width));
    if (ref.current) o.observe(ref.current);
    return () => o.disconnect();
  }, []);
  useEffect(() => {
    const c = ref.current;
    if (!c || !peaks?.length || !w) return;
    const z = devicePixelRatio || 1;
    const h = c.clientHeight;
    [c.width, c.height] = [w * z, h * z];
    const g = c.getContext('2d')!;
    g.scale(z, z);
    const n = Math.floor(w / 5);
    for (let i = 0; i < n; i++) {
      const l = peaks.slice(Math.floor((i / n) * peaks.length), Math.max(Math.floor((i / n) * peaks.length) + 1, Math.floor(((i + 1) / n) * peaks.length)));
      const v = Math.max(3, (Math.max(...l) / 100) * h);
      const x = i / n;
      g.fillStyle = gone.some(([a, b]) => x >= a && x < b) ? 'rgba(255,255,255,.16)' : x < at ? '#dfe4ff' : 'rgba(143,163,255,.55)';
      g.beginPath();
      g.roundRect(i * 5, (h - v) / 2, 3, v, 1.5);
      g.fill();
    }
  }, [peaks, w, Math.round(at * 400), JSON.stringify(gone)]);
  return <canvas ref={ref} />;
}
