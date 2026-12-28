// Le direct : l'antenne, le plan suivant, les caméras, et ce que décide la réalisation.
import { useEffect, useState } from 'react';
import { Segmented } from '@strata/ui';
import { Circle, Headphones, Phone, PhoneOff, Play, Sparkles, Square } from 'lucide-react';
import { api, report } from './api';
import type { Props } from './App';
import { Box, Face, Mood, Picture, Vu, color, first, frames, hasPicture, named, post, short, short2 } from './bits';
import { Far, enter, waits } from './guide/Journey';
import { listen, useSolo } from './live';
import { KIND, launch, playing, remains, right, useBeat } from './Media';
import { Room, label as tag, overCams, sitsOf } from './Room';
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
      {w.mixer && <><span>Qui réalise</span><div className="cut hnd"><i style={{ left: 0, width: w.lead ? `calc(${at(w.lead.at)}% - 2px)` : '100%' }}>{at(w.lead?.at ?? t) > 14 && (s.manual ? 'Manuel' : 'Automatique')}</i>{w.lead && <i className="h" style={{ left: `${at(w.lead.at)}%`, width: `${100 - at(w.lead.at)}%` }}>{at(w.lead.at) < 80 ? `Réalisation, sur ${w.lead.on}` : ''}</i>}</div></>}
      {s.people.map((p) => [
        <span key={p.id}><Face s={s} p={p} z={20} /><em>{first(p)}</em></span>,
        <div key={`${p.id}t`} className="tk">{(w.air.talk?.[p.id] ?? []).map(([a, b]) => <i key={a} style={{ left: `${at(a)}%`, width: `${at(b || t) - at(a)}%` }} />)}</div>,
      ])}
    </div>
  );
}

/** Les médias, sur des touches : vers l'antenne ou un écran du plateau. */
function Medias({ w, s, can, airs }: { w: State; s: Show } & Pick<Props, 'can' | 'airs'>) {
  const [to, setTo] = useState('air');
  const dest = w.walls.some((x) => x.id === to) ? to : 'air';
  const run = playing(w, dest);
  useBeat(!!run);
  const off = !airs || !can(right(dest));
  return (
    <section>
      <header>Médias</header>
      {w.walls.length > 0 && <div className="mto">{[{ id: 'air', name: 'Antenne' }, ...w.walls].map((x) => <button key={x.id} type="button" className={dest === x.id ? 'on' : ''} aria-pressed={dest === x.id} title={x.name} onClick={() => setTo(x.id)}>{x.name}</button>)}</div>}
      <div className="jgs">{s.jingles.filter((j) => dest === 'air' || j.video).map((j) => {
        const on = run?.id === j.id;
        const I = KIND[j.kind].icon;
        return <button key={j.id} type="button" className={on ? 'on' : ''} disabled={off} title={on ? 'Arrêter' : `${KIND[j.kind].name} : ${KIND[j.kind].does.toLowerCase()}`} onClick={() => void launch(dest, on ? '' : j.id, j.kind === 'back').catch(report)}><span>{j.name}</span><small>{on ? remains(run!) : j.still ? 'Image' : short2(j.ms)}<I size={11} /></small></button>;
      })}</div>
    </section>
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
  const { lead } = w;
  const more = w.inputs.filter((i) => s.sources[i.id]);
  const { doc, source } = w.insert;
  // Une autre source en grand, ou celle que prépare la réalisation.
  const other = (id: string) => w.inputs.find((i) => i.id === id && i.kind === 'source');
  // Le programme tel qu'il sort du mélangeur, s'il revient à Studio.
  const back = w.mixer && w.inputs.find((i) => i.kind === 'return' && i.ok && i.id.endsWith('mpgm'))?.id;
  // La réalisation a la main : ce qu'elle prépare ; sinon le plan suivant.
  const next = lead ? lead.next : air.next?.cam;
  const files = w.roll?.files ?? [];
  const lost = files.filter((f) => !f.ok);
  const missed = Math.max(0, ...files.map((f) => f.lost));
  return (
    <>
      <main className="stm">
        <div className="two">
          <div className="scr2">
            <Picture id={back || 'pgm'} big ok={!!back || (!!air.cam && w.programme.alive)} />
            <span className="lb"><span className="pil air"><i />Antenne</span>{w.insert.jingle ? w.insert.jingle.name : doc === 'full' ? named(w, source) : air.cam && label(air.cam)}{doc === 'side' && !w.insert.jingle && ` et ${named(w, source)}`}</span>
            {ears && <button type="button" className={`hp${solo === 'pgm' ? ' on' : ''}`} title="Écouter le programme" aria-label="Écouter le programme" aria-pressed={solo === 'pgm'} onClick={() => listen(solo === 'pgm' ? null : 'pgm')}><Headphones size={17} /></button>}
          </div>
          <button type="button" className="scr2" disabled={!hand || !next || !!lead} title={hand && !lead ? 'Passer à cette image (Espace)' : undefined} onClick={() => cut('')}>
            {next && <Picture id={next} big ok={hasPicture(w, next)} />}
            <span className="lb"><span className="pil nxt">{lead ? 'Préparation' : 'Ensuite'}</span>{next && (other(next) ? named(w, next) : label(next))}</span>
            {!lead && air.next?.why && <span className="why2">{air.next.why}</span>}
          </button>
        </div>
        <div className="cams" style={{ '--n': Math.max(5, Math.min(cams.length + more.length, 8)) } as React.CSSProperties}>
          {cams.map((id, i) => (
            <button key={id} type="button" disabled={!hand || !hasPicture(w, id)} title={hand && i < 9 ? `Mettre à l’antenne (${i + 1})` : undefined} onClick={() => cut(id)}>
              <div><Picture id={id} ok={hasPicture(w, id)} />{id === air.cam && doc !== 'full' ? <span className="pil air"><i />Antenne</span> : id === next && <span className="pil nxt">{lead ? 'Préparation' : 'Ensuite'}</span>}</div>
              <span><i style={{ background: color(w, id) }} /><b>{named(w, id)}</b><em>{frames(s, id)}</em></span>
            </button>
          ))}
          {more.map((i) => {
            const on = !!doc && source === i.id;
            return <button key={i.id} type="button" disabled={!airs || !can('studio.computer') || (!on && !i.ok)} title={on ? 'Retirer' : 'Montrer'} onClick={() => post('/api/source', { id: i.id, how: on ? '' : s.sources[i.id] })}><div><Picture id={i.id} ok={i.ok} />{on ? <span className="pil air"><i />Antenne</span> : next === i.id && <span className="pil nxt">Préparation</span>}</div><span><b>{short(w, i)}</b><em>{(on ? doc : s.sources[i.id]) === 'side' ? 'À côté' : 'En grand'}</em></span></button>;
          })}
        </div>
        <div className="rg3">
          <Room set={w.set} sits={sitsOf(s, w.set)} looks={w.lights?.on ? w.looks[w.lights.on] : null} walls={w.walls} fps={20} view={{ size: 5.2, tilt: 33, cx: 0, cy: 0.02 }} state={{ talks: air.voices ?? [], air: air.cam, lamps: false }}
            names={(id) => { const p = s.people.find((x) => x.id === id); return p && tag(false, first(p)); }}
            tags={overCams(w.set, (id) => { const i = cams.indexOf(id); return i >= 0 && <button type="button" className={`s3d-tag num${id === air.cam ? ' air' : ''}`} disabled={!hand || !hasPicture(w, id)} title={named(w, id)} onClick={() => cut(id)}><b>{i + 1}</b></button>; })} />
          <Box c="grow tl" t="Réalisation" r={<small>2 dernières minutes</small>}><Lanes w={w} s={s} /></Box>
        </div>
      </main>
      <aside className="side st4">
        {lead ? (
          <section className="who1"><p className="st1"><i className="dh" /><span><b>La réalisation a la main</b><small>Depuis {hms(lead.at)}, sur {lead.on}</small></span></p><button type="button" className="btn pri lg full" disabled={!pace} onClick={() => post('/api/auto')}><Sparkles size={17} />Reprendre en automatique</button></section>
        ) : <section>
          <fieldset disabled={!pace}>
            <Segmented value={s.manual ? 'm' : 'a'} onChange={(v) => set({ manual: v === 'm' })} options={[{ value: 'a', label: 'Automatique' }, { value: 'm', label: 'Manuel' }]} />
            {!s.manual && <div className="ed"><span>Rythme</span><Segmented<Pace> value={s.pace} onChange={(v) => set({ pace: v })} options={[{ value: 'calm', label: 'Posé' }, { value: 'normal', label: 'Normal' }, { value: 'fast', label: 'Vif' }]} /></div>}
          </fieldset>
          {w.mixer && <p className={`hint${w.mixer.online ? '' : ' warn'}`}>{w.mixer.online ? `Une coupe sur ${w.mixer.kind === 'vmix' ? 'vMix' : 'l’ATEM'} reprend la main` : `Le mélangeur ne répond pas${w.mixer.error ? ` : ${w.mixer.error}` : ''}`}</p>}
        </section>}
        <section>
          <header>Micros</header>
          <div className="mics">{s.people.map((p) => (
            <button key={p.id} type="button" className={`mic${air.voices?.includes(p.id) ? ' on' : ''}`} disabled={!ears || !p.mic} title={ears && p.mic ? 'Écouter ce micro' : undefined} aria-pressed={solo === p.mic && !!p.mic} onClick={() => listen(solo === p.mic ? null : p.mic)}>
              <Face s={s} p={p} z={26} /><b>{first(p)}</b>{p.mic ? <Vu input={p.mic} channel={p.channel} /> : <small>Pas de micro</small>}{solo === p.mic && p.mic && <Headphones size={14} />}
            </button>
          ))}</div>
        </section>
        {s.jingles.length > 0 && <Medias w={w} s={s} can={can} airs={airs} />}
        {w.guests.list.length > 0 && <section><header>À distance</header><div className="calls">{w.guests.list.map((g) => <div key={g.id}><span className="th"><Far w={w} g={g} /></span><span><b>{g.name}</b><small className={g.person ? 'airt' : ''}>{waits(g)}</small></span>{airs && can('studio.guests') && (g.person ? <button type="button" className="ib" title="Faire sortir" aria-label={`Faire sortir ${g.name}`} onClick={() => enter(g, false)}><PhoneOff size={16} /></button> : <button type="button" className="ib go" title="Faire entrer" aria-label={`Faire entrer ${g.name}`} disabled={!w.guests.linked} onClick={() => enter(g, true)}><Phone size={16} /></button>)}</div>)}</div></section>}
        {w.lights && w.lights.scenes.length > 0 && <section><header>Lumières</header><div className="mds">{w.lights.scenes.map((x, i) => <button key={x.id} type="button" className={w.lights!.on === x.id ? 'on' : ''} disabled={!airs || !can('studio.lights')} onClick={() => post('/api/lights', { id: x.id })}><Mood i={i} />{x.name}</button>)}</div>{w.lights.error && <p className="hint warn">{w.lights.error}</p>}</section>}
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
