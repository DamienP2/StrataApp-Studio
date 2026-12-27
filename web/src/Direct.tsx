// Le direct : l'antenne, le plan suivant, les caméras, et ce que décide la réalisation.
import { useEffect } from 'react';
import { Segmented } from '@strata/ui';
import { Circle, Headphones, Play, Square } from 'lucide-react';
import { api, report } from './api';
import type { Props } from './App';
import { Box, Face, Picture, Vu, color, first, frames, hasPicture, named } from './bits';
import { listen, useSolo } from './live';
import type { Pace, Show, State } from './types';
import { hms, now, useNow } from './util';

const SPAN = 120_000;

/** Les deux dernières minutes : l'image, et qui a parlé. */
function Lanes({ w, s }: { w: State; s: Show }) {
  const t = Math.max(useNow(), now());
  const at = (ms: number) => Math.min(100, Math.max(0, ((ms - t + SPAN) / SPAN) * 100));
  // Du plus ancien au plus récent, chaque plan jusqu'au suivant.
  const cuts = [...w.air.log].reverse();
  const shots = cuts.map((c, i) => ({ ...c, a: at(c.at), b: at(cuts[i + 1]?.at ?? t) })).filter((c) => c.b > 0 && c.b > c.a);
  return (
    <div className="lanes">
      <span>Image</span>
      <div className="cut">{shots.map((c) => <i key={c.at} title={`${named(w, c.cam)} : ${c.why}`} style={{ left: `${c.a}%`, width: `max(3px, calc(${c.b - c.a}% - 2px))`, background: color(w, c.cam) }} />)}</div>
      {s.people.map((p) => [
        <span key={p.id}><Face s={s} p={p} z={20} /><em>{first(p)}</em></span>,
        <div key={`${p.id}t`} className="tk">{(w.air.talk?.[p.id] ?? []).map(([a, b]) => <i key={a} style={{ left: `${at(a)}%`, width: `${at(b || t) - at(a)}%` }} />)}</div>,
      ])}
    </div>
  );
}

export function Direct({ w, can, airs, run, go }: Props) {
  const s = w.show;
  const solo = useSolo((x) => x.solo);
  const hand = airs && can('studio.cut');
  const cams = w.cams ?? [];
  const cut = (cam: string) => void api('POST', '/api/cut', { cam }).catch(report);
  // 1 à 9 : une caméra ; espace : le plan suivant.
  useEffect(() => {
    if (!hand || !s) return;
    const key = (e: KeyboardEvent) => {
      if (e.repeat || e.ctrlKey || e.metaKey || e.altKey || (e.target as HTMLElement).closest('input, textarea, select, [role=dialog]')) return;
      const i = e.code.match(/^(?:Digit|Numpad)([1-9])$/)?.[1];
      if (i && cams[+i - 1]) cut(cams[+i - 1]);
      else if (e.code === 'Space') cut('');
      else return;
      e.preventDefault();
    };
    addEventListener('keydown', key);
    return () => removeEventListener('keydown', key);
  });
  useEffect(() => () => listen(null), []);
  if (!s) return <main className="none wide"><div><p>Aucune émission ouverte</p><button type="button" className="btn" onClick={() => go('preparer')}>Préparer</button></div></main>;
  const { air } = w;
  const label = (cam: string) => `${named(w, cam)} · ${frames(s, cam)}`;
  const set = (b: Partial<Show>) => void api('PATCH', `/api/shows/${s.id}`, b).catch(report);
  const pace = airs && can('studio.pace');
  const ears = can('studio.listen');
  const files = w.roll?.files ?? [];
  const lost = files.filter((f) => !f.ok);
  const missed = Math.max(0, ...files.map((f) => f.lost));
  return (
    <>
      <main className="stm">
        <div className="two">
          <div className="scr2">
            <Picture id="pgm" big ok={!!air.cam && w.programme.alive} />
            <span className="lb"><span className="pil air"><i />Antenne</span>{air.cam && label(air.cam)}</span>
            {ears && <button type="button" className={`hp${solo === 'pgm' ? ' on' : ''}`} title="Écouter le programme" aria-label="Écouter le programme" aria-pressed={solo === 'pgm'} onClick={() => listen(solo === 'pgm' ? null : 'pgm')}><Headphones size={17} /></button>}
          </div>
          <button type="button" className="scr2" disabled={!hand || !air.next} title={hand ? 'Passer à cette image (Espace)' : undefined} onClick={() => cut('')}>
            {air.next && <Picture id={air.next.cam} big ok={hasPicture(w, air.next.cam)} />}
            <span className="lb"><span className="pil nxt">Ensuite</span>{air.next && label(air.next.cam)}</span>
            {air.next?.why && <span className="why2">{air.next.why}</span>}
          </button>
        </div>
        <div className="cams" style={{ '--n': Math.max(5, Math.min(cams.length, 8)) } as React.CSSProperties}>
          {cams.map((id, i) => (
            <button key={id} type="button" disabled={!hand || !hasPicture(w, id)} title={hand && i < 9 ? `Mettre à l’antenne (${i + 1})` : undefined} onClick={() => cut(id)}>
              <div><Picture id={id} ok={hasPicture(w, id)} />{id === air.cam ? <span className="pil air"><i />Antenne</span> : id === air.next?.cam && <span className="pil nxt">Ensuite</span>}</div>
              <span><i style={{ background: color(w, id) }} /><b>{named(w, id)}</b><em>{frames(s, id)}</em></span>
            </button>
          ))}
        </div>
        <Box c="grow tl" t="Réalisation" r={<small>2 dernières minutes</small>}><Lanes w={w} s={s} /></Box>
      </main>
      <aside className="side st4">
        <section>
          <fieldset disabled={!pace}>
            <Segmented value={s.manual ? 'm' : 'a'} onChange={(v) => set({ manual: v === 'm' })} options={[{ value: 'a', label: 'Automatique' }, { value: 'm', label: 'Manuel' }]} />
            {!s.manual && <div className="ed"><span>Rythme</span><Segmented<Pace> value={s.pace} onChange={(v) => set({ pace: v })} options={[{ value: 'calm', label: 'Posé' }, { value: 'normal', label: 'Normal' }, { value: 'fast', label: 'Vif' }]} /></div>}
          </fieldset>
        </section>
        <section>
          <header>Micros</header>
          <div className="mics">{s.people.map((p) => (
            <button key={p.id} type="button" className={`mic${air.voices?.includes(p.id) ? ' on' : ''}`} disabled={!ears || !p.mic} title={ears && p.mic ? 'Écouter ce micro' : undefined} aria-pressed={solo === p.mic && !!p.mic} onClick={() => listen(solo === p.mic ? null : p.mic)}>
              <Face s={s} p={p} z={26} /><b>{first(p)}</b>{p.mic ? <Vu input={p.mic} channel={p.channel} /> : <small>Pas de micro</small>}{solo === p.mic && p.mic && <Headphones size={14} />}
            </button>
          ))}</div>
        </section>
        <section className="grow"><header>Décisions</header><div className="log">{air.log.slice(0, 40).map((l) => <div key={l.at}><time>{hms(l.at)}</time><b title={named(w, l.cam)}>{named(w, l.cam)}</b><span>{l.why}</span></div>)}</div></section>
        {w.roll && (files.length > 0 || w.outputs.some((o) => o.on)) && (
          <section><header>En cours</header>
            <div className="run">
              {files.length > 0 && <div title={[...lost.map((f) => `${f.name} : ${f.error || 'terminé'}`), ...files.filter((f) => f.lost).map((f) => `${f.name} : ${f.lost} images manquantes`)].join('\n') || undefined}><Circle size={11} fill={lost.length || missed ? '#fb923c' : '#ff3b5c'} stroke="none" />Enregistrement<b className={lost.length || missed ? 'warn' : ''}>{lost.length ? `${files.length - lost.length} sur ${files.length}` : missed ? 'Images manquantes' : `${files.length} fichier${files.length > 1 ? 's' : ''}`}</b></div>}
              {w.outputs.filter((o) => o.on || (o.cast && s.send.includes(o.id))).map((o) => <div key={o.id}><Circle size={11} fill={o.on && o.enabled ? '#22c55e' : '#fb923c'} stroke="none" /><span>{o.name}</span><b>{!o.enabled ? 'Sortie coupée' : o.on ? '' : 'En attente'}</b></div>)}
            </div>
          </section>
        )}
        {can('studio.run') && <footer>{w.roll
          ? <button type="button" className="btn red" disabled={!airs} onClick={() => void run(false)}><Square size={14} fill="currentColor" />Terminer</button>
          : <button type="button" className="btn pri" disabled={!airs || !w.programme.format} onClick={() => void run(true)}><Play size={15} fill="currentColor" />Lancer le tournage</button>}</footer>}
      </aside>
    </>
  );
}
