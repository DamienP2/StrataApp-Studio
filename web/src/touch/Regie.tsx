// La régie d'un studio (`/regie/<nom>`) : ce que fait l'IA, et tous les réglages de l'émission ouverte.
import { useEffect, useState, type ReactNode } from 'react';
import { Check, CircleAlert, Clapperboard, Film, Hand, HardDrive, Lightbulb, LogIn, LogOut, Mic, Monitor, MonitorPlay, Phone, Power, Radio, Settings, SlidersHorizontal, Sparkles, Square, Tablet, Video, Volume2, VolumeX } from 'lucide-react';
import { minutes, mmss } from '../guide/parts';
import { listen, useSolo } from '../live';
import { placedLamps } from '../plateau/set';
import type { How, Pace, Person } from '../types';
import { hms, useNow } from '../util';
import { act } from './begin';
import { inputs, sign, useElements } from './dress';
import { START, title } from './flow';
import { giveCam, lampAt } from './image';
import { ask, Asking, Band, C, called, cameras, cx, decksFor, first, flipDeck, flowName, flows, goesTo, holder, Img, Meter, mics, micKey, send, use, useShow, type Ctx } from './kit';
import { Clips, Graphics, live, Moments, Over, Prompt, roll } from './shoot';
import { useStudio } from './studio';

const Sw = ({ on, t, tap, off }: { on: boolean; t: string; tap: () => void; off?: boolean }) => <button type="button" role="switch" aria-checked={on} aria-label={t} disabled={off} className={cx('sw', on && 'on')} onClick={tap}><i /></button>;
const Row = ({ i, t, s, c, children }: { i?: ReactNode; t: string; s?: string; c?: string; children?: ReactNode }) => <div className={cx('rw', c)}>{i}<span><b>{t}</b>{s && <small>{s}</small>}</span>{children}</div>;
const Seg = <T extends string>({ l, v, on, off }: { l: [T, string][]; v: T; on: (v: T) => void; off?: boolean }) => <div className="sg">{l.map(([k, t]) => <button key={k} type="button" disabled={off} className={k === v ? 'on' : ''} onClick={() => on(k)}>{t}</button>)}</div>;
const Sel = ({ l, v, on, t, off }: { l: [string, string][]; v: string; on: (v: string) => void; t: string; off?: boolean }) => <select aria-label={t} value={v} disabled={off} onChange={(e) => on(e.target.value)}>{!l.some((x) => x[0] === v) && <option value={v}>Aucun</option>}{l.map(([k, n]) => <option key={k} value={k}>{n}</option>)}</select>;

export function Regie() {
  const x = useStudio(true);
  const { me, w, up, base } = x;
  const [tab, setTab] = useState(0);
  useEffect(() => void (base && (document.title = `${base.place}, régie`)), [base?.place]);
  if (!w || !me || !base) return <div className="app"><p className="wait1">{up ? '' : 'Studio ne répond pas'}</p></div>;
  const ctx: Ctx = { ...base, f: START, set: () => {}, say: () => {}, go: () => {}, next: () => {} };
  const s = w.show;
  const { mode } = w.power;
  const may = me.airs && base.can('studio.power');
  const off = async () => (await ask({ t: 'Éteindre le studio ?', s: 'Les lumières, les caméras et le mélangeur reviennent à leur état de base.', yes: 'Éteindre' })) && act('off');
  const tests = s?.people.find((p) => p.id === w.guide.who);
  const page = (h: string) => { location.hash = h; };
  return (
    <C.Provider value={ctx}>
      <div className="reg">
        <header><span className="lg">{me.studios.length > 1 && !me.own ? <select aria-label="Studio" value={me.studio} onChange={(e) => void (location.href = `/s/${e.target.value}/`)}>{me.studios.map((y) => <option key={y.id} value={y.id}>{y.name}</option>)}</select> : <b>{base.place}</b>}<small>Régie</small></span>
          <span className="em"><b>{s?.name || 'Aucune émission'}</b><small>{s && `${minutes(s.minutes)}, ${s.people.length} ${s.people.length > 1 ? 'personnes' : 'personne'}`}</small></span>
          <span className="wt">{tests && <><Tablet /><small>{w.guide.page ? title(w.guide.page) : 'Essai'}</small><b>{first(tests, s!.people.indexOf(tests))}</b></>}</span>
          <State1 />
          <nav className="lk1"><button type="button" className="ib" title="Préparer" aria-label="Préparer" onClick={() => page('preparer')}><Clapperboard /></button>{base.can('studio.files') && <button type="button" className="ib" title="Enregistrements" aria-label="Enregistrements" onClick={() => page('enregistrements')}><Film /></button>}{base.can('studio.setup') && <button type="button" className="ib" title="Réglages" aria-label="Réglages" onClick={() => page('reglages')}><Settings /></button>}
            <button type="button" className={cx('ib', mode === 'off' && 'dim1')} title={mode === 'off' ? 'Allumer le studio' : 'Éteindre le studio'} aria-label={mode === 'off' ? 'Allumer le studio' : 'Éteindre le studio'} disabled={!may || !!w.roll || !['on', 'off'].includes(mode)} onClick={() => (mode === 'off' ? act('on') : void off())}><Power /></button></nav></header>
        <section className="lf"><div className="scr"><Img id="pgm" big />{s?.tall && <Band />}<span className="tag">{w.mixer ? `PGM, retour de ${w.mixer.kind === 'atem' ? 'l’ATEM' : 'vMix'}` : 'PGM'}</span>{s && w.roll && <Over />}</div><Meter id="pgm" n={60} /><Cams /><Ai /></section>
        <section className="rt"><nav>{['Réalisation', 'Émission', 'Équipements', 'Enregistrement'].map((t, i) => <button key={t} type="button" className={tab === i ? 'on' : ''} onClick={() => setTab(i)}>{t}</button>)}</nav>
          <div className="bd">{tab === 2 ? <Gear /> : !s ? <p className="no">Aucune émission ouverte. Elle se crée au contrôle, ou dans Préparer.</p> : tab === 0 ? <Style /> : tab === 1 ? <Doc /> : <Rec />}</div>
          {s && w.roll && <Moments />}
          {s && (w.roll ? <button type="button" className="stop" disabled={!me.airs || !base.can('studio.run')} onClick={() => void ask({ t: 'Terminer l’émission ?', s: 'Les enregistrements et le direct s’arrêtent.', yes: 'Terminer' }).then((ok) => ok && send('POST', '/api/run', { on: false }))}><Square fill="currentColor" />Terminer l’émission</button>
            : w.guide.count ? <button type="button" className="stop" onClick={() => void send('DELETE', '/api/guide/count')}>Annuler le départ</button>
            : <button type="button" className="stop" disabled={!me.airs || !base.can('studio.run') || !w.cams?.length || w.disk.full} onClick={() => void roll(live(w).length > 0)}><i className="rd1" />Enregistrer</button>)}</section>
        {!up && <p className="lost1">Studio ne répond pas</p>}
        <Asking />
      </div>
    </C.Provider>
  );
}
function State1() {
  const { w } = use();
  const t = useNow();
  const r = w.roll;
  const m = w.power.mode;
  return <span className={cx('st', r && 'on')}><i />{r ? (r.live ? 'En direct' : 'Enregistrement') : m === 'off' ? 'Éteint' : m === 'starting' ? 'S’allume' : m === 'ending' ? 'S’éteint' : 'Prêt'}{r && <b>{mmss(t - (r.zero || r.at))}</b>}</span>;
}
function Cams() {
  const { w, s, airs, can } = use();
  const may = airs && can('studio.cut');
  const over = w.insert.doc === 'full' || !!w.insert.jingle;
  const calls = (s?.people ?? []).filter((p) => p.remote && p.cam).map((p) => p.cam);
  const l = [...cameras(w).map((c) => c.id), ...calls];
  return <div className="cs">{l.slice(0, 8).map((id) => { const p = s && holder(s, id); return <button key={id} type="button" className={!over && w.air.cam === id ? 'on' : ''} disabled={!may} title="Demander ce plan" onClick={() => void send('POST', '/api/cut', { cam: id })}><Img id={id} /><b>{called(w, id)}</b><small>{p ? first(p, s.people.indexOf(p)) : s?.off.includes(id) ? 'Écartée' : 'Plan large'}</small></button>; })}</div>;
}
/** Qui réalise, et ses dernières décisions. */
function Ai() {
  const { w, s, put, airs, can } = use();
  const m = w.mixer ? (w.mixer.kind === 'atem' ? 'l’ATEM' : 'vMix') : '';
  const hand = !!s?.manual || !!w.lead;
  const says = w.mixer && !w.mixer.online ? `${m === 'vMix' ? 'vMix' : 'L’ATEM'} ne répond pas` : w.lead ? `Depuis ${hms(w.lead.at)}, sur ${w.lead.on}` : hand ? 'L’IA propose, sans rien envoyer' : m ? `Une touche sur ${m} suffit à reprendre la main` : 'Touchez une caméra pour demander un plan';
  const log = [...w.air.log].sort((a, b) => b.at - a.at).slice(0, 3);
  return <div className="ai"><div className={cx('who', hand && 'on')}>{hand ? <Hand /> : <Sparkles className="iac" />}<span><b>{hand ? `La régie a la main${m && ` sur ${m}`}` : m ? `L’IA pilote ${m}` : 'L’IA réalise'}</b><small className={w.mixer && !w.mixer.online ? 'warn' : ''}>{says}</small></span><button type="button" className="sb" disabled={!s || !airs || !can('studio.pace')} onClick={() => void (hand ? send('POST', '/api/auto') : put({ manual: true }))}>{hand ? 'Rendre à l’IA' : 'Prendre la main'}</button></div>
    <ol>{log.map((x, k) => <li key={x.at} className={k ? '' : 'on'}><time>{hms(x.at)}</time><b>{x.why}</b><span>{called(w, x.cam)}</span><small>{x.hand ? 'Régie' : m ? `Envoyé à ${m}` : 'IA'}</small></li>)}</ol></div>;
}
function Style() {
  const { w, s, put, airs, can } = useShow();
  const pace = can('studio.pace');
  const people = can('studio.people');
  const how = (id: string) => (s.off.includes(id) ? 'no' : s.rare.includes(id) ? 'rare' : 'yes');
  const give = (id: string, v: string) => void put({ off: v === 'no' ? [...s.off.filter((x) => x !== id), id] : s.off.filter((x) => x !== id), rare: v === 'rare' ? [...s.rare.filter((x) => x !== id), id] : s.rare.filter((x) => x !== id) });
  const look = w.looks[s.lights || w.lights?.on || ''];
  const more = w.inputs.filter((i) => i.kind === 'source' && i.video);
  return <><Row i={<SlidersHorizontal />} t="Rythme"><Seg<Pace> l={[['calm', 'Posé'], ['normal', 'Normal'], ['fast', 'Vif']]} v={s.pace} off={!pace} on={(v) => void put({ pace: v })} /></Row>
    {(w.guests.list.length > 0) && <><h4>À distance</h4>{w.guests.list.map((g) => <Row key={g.id} i={<Phone />} t={g.name} s={g.person ? 'Dans l’émission' : 'En attente'}><button type="button" className="sb" disabled={!airs || !can('studio.guests')} onClick={() => void send('POST', `/api/guests/${g.id}`, { in: !g.person })}>{g.person ? <LogOut /> : <LogIn />}{g.person ? 'Faire sortir' : 'Faire entrer'}</button></Row>)}</>}
    <h4>Caméras</h4>{cameras(w).map((c) => <Row key={c.id} t={called(w, c.id)}><Seg l={[['yes', 'Normal'], ['rare', 'Rarement'], ['no', 'Jamais']]} v={how(c.id)} off={!people} on={(v) => give(c.id, v)} /></Row>)}
    {more.length > 0 && <><h4>Autres sources</h4>{more.map((i) => { const on = w.insert.source === i.id && !!w.insert.doc; return <Row key={i.id} i={<Monitor />} t={called(w, i.id)} s={i.ok ? undefined : 'Sans image'}><Sel t="Comment la montrer" v={s.sources[i.id] ?? ''} l={[['', 'Pas dans l’émission'], ['full', 'En grand'], ['side', 'À côté']]} on={(v) => { const { [i.id]: _, ...rest } = s.sources; void put({ sources: v ? { ...rest, [i.id]: v as How } : rest }); }} />{s.sources[i.id] && <button type="button" className="sb" disabled={!airs || !can('studio.computer') || (!on && !i.ok)} onClick={() => void send('POST', '/api/source', { id: i.id, how: on ? '' : s.sources[i.id] })}>{on ? 'Retirer' : 'Montrer'}</button>}</Row>; })}</>}
    {w.lights && w.lights.scenes.length > 0 && <><h4>Lumière</h4><Row i={<Lightbulb />} t="Ambiance" s={w.lights.error || undefined}><Sel t="Ambiance" off={!can('studio.lights')} v={s.lights || w.lights.on} l={w.lights.scenes.map((x) => [x.id, x.name])} on={(v) => void put({ lights: v, levels: {} })} /></Row>{w.lights.each && placedLamps(w.set).map((l, i) => { const v = lampAt(s, look, l.id); return <Row key={l.id} t={w.set.lights.fixtures[i]?.model || `Projecteur ${i + 1}`}><Fader v={v} off={!can('studio.lights')} on={(n) => void put({ levels: { ...s.levels, [l.id]: n } })} /></Row>; })}</>}</>;
}
function Fader({ v, on, off }: { v: number; on: (n: number) => void; off?: boolean }) {
  const [mine, set] = useState<number>();
  useEffect(() => set(undefined), [v]);
  const end = () => mine !== undefined && mine !== v && on(mine);
  return <label className="fd1"><input type="range" min={0} max={100} value={mine ?? v} disabled={off} aria-label="Niveau" onChange={(e) => set(+e.target.value)} onPointerUp={end} onKeyUp={end} onBlur={end} /><small>{mine ?? v} %</small></label>;
}
function Doc() {
  const { w, s, put, airs, can } = useShow();
  const ok = can('studio.people');
  const { solo } = useSolo();
  const { items } = useElements(s.dress.on);
  const d = s.dress;
  const cams = cameras(w).map((c): [string, string] => [c.id, called(w, c.id)]);
  const ears = can('studio.listen') && w.ears !== false;
  const mic = (p: Person, key: string) => { const m = mics(w).find((x) => x.key === key); const had = s.people.find((x) => x !== p && !x.remote && micKey(x) === key); if (m) void put({ people: s.people.map((x) => (x === p ? { ...x, mic: m.mic, channel: m.channel } : x === had ? { ...x, mic: p.mic, channel: p.channel } : x)) }); };
  return <>{s.people.map((p, i) => <Row key={p.id} t={first(p, i) === p.name ? p.name : p.name.startsWith('Place ') ? first(p, i) : p.name} s={[p.host && 'Anime', p.remote ? 'À distance' : 'Sur place', p.role].filter(Boolean).join(', ')}>{ears && p.mic && <button type="button" className="sb sq1" title="Écouter" aria-label={`Écouter ${p.name}`} aria-pressed={solo === p.mic} onClick={() => listen(solo === p.mic ? null : p.mic)}>{solo === p.mic ? <Volume2 /> : <VolumeX />}</button>}{!p.remote && <><Sel t="Caméra" off={!ok} l={cams} v={p.cam} on={(c) => void put(giveCam(s, p, c))} /><Sel t="Micro" off={!ok} l={mics(w).map((m) => [m.key, m.name])} v={micKey(p)} on={(k) => mic(p, k)} /></>}</Row>)}
    <h4>Vidéos</h4>{s.jingles.some((j) => j.kind !== 'back') ? <Clips thumb={false} /> : <p className="no">Aucune vidéo.</p>}
    {w.walls.length > 0 && <><h4>Écrans du plateau</h4>{w.walls.map((x) => { const l = s.jingles.filter((j) => j.video && !j.clip); return <Row key={x.id} i={<MonitorPlay />} t={x.name} s={x.on && !x.on.rest ? x.on.name : undefined}><Sel t={x.name} off={!can('studio.jingles')} v={s.screens[x.id] ?? ''} l={[['', 'Fond du studio'], ...l.map((j): [string, string] => [j.id, j.name]), ['black', 'Éteint']]} on={(v) => { const { [x.id]: _, ...rest } = s.screens; void put({ screens: v ? { ...rest, [x.id]: v } : rest }); }} /></Row>; })}</>}
    <h4>Habillage</h4><Row t="Graphics" s={d.on ? (d.hand ? 'Vous l’affichez' : 'L’IA l’affiche') : 'Aucun'}>{d.on && inputs(w).length > 1 && <Sel t="Habillage" v={d.input} l={inputs(w).map((i) => [i.id, called(w, i.id)])} on={(v) => void put({ dress: { ...d, input: v } })} />}<Sw t="Habillage" on={d.on} off={!can('studio.dress') || !inputs(w).length} tap={() => void put({ dress: { ...d, on: !d.on, input: d.input || inputs(w)[0]?.id || '' } })} /></Row>
    {d.on && <><Row t="Affiché par l’IA" s="Le nom de qui parle, le titre annoncé"><Sw t="Affiché par l’IA" on={!d.hand} off={!can('studio.dress')} tap={() => void put({ dress: { ...d, hand: !d.hand } })} /></Row>{items.map((e) => { const I = sign(e); const on = e.kind === 'name' ? d.names && d.item === e.id : d.items.includes(e.id); return <Row key={e.id} i={<I />} t={e.name}><Sw t={e.name} on={on} off={!can('studio.dress')} tap={() => void put({ dress: e.kind === 'name' ? { ...d, names: !on, item: e.id } : { ...d, items: on ? d.items.filter((y) => y !== e.id) : [...d.items, e.id], ...(e.kind === 'title' ? { title: on ? '' : e.id } : {}) } })} /></Row>; })}{airs && <Graphics c="gx g1" />}</>}
    <h4>Image</h4><Row t="Privilégier le 9:16"><Sw t="Privilégier le 9:16" on={s.tall} off={!can('studio.record') || !!w.roll} tap={() => void put({ tall: !s.tall })} /></Row>
    {s.script.trim() && <><h4>Prompteur</h4><Prompt /></>}</>;
}
function Gear() {
  const { w } = use();
  const cams = cameras(w);
  const dead = cams.filter((c) => !c.ok);
  const m = [...new Set(mics(w).map((x) => x.mic))];
  const mute = m.filter((id) => !w.inputs.find((i) => i.id === id)?.ok);
  const L: [ReactNode, string, string, boolean][] = [
    [<Video key="a" />, 'Caméras', dead.length ? `Sans image : ${dead.map((c) => called(w, c.id)).join(', ')}` : `${cams.length} ${cams.length > 1 ? 'images reçues' : 'image reçue'}`, !dead.length && cams.length > 0],
    [<Mic key="b" />, 'Micros', mute.length ? `Sans son : ${mute.map((c) => called(w, c)).join(', ')}` : `${m.length} ${m.length > 1 ? 'micros' : 'micro'}`, !mute.length && m.length > 0],
    ...(w.mixer ? [[<Clapperboard key="c" />, 'Mélangeur', w.mixer.online ? `${w.mixer.name || (w.mixer.kind === 'atem' ? 'ATEM' : 'vMix')}, relié` : w.mixer.error || 'Ne répond pas', w.mixer.online] as [ReactNode, string, string, boolean]] : []),
    ...w.decks.filter((d) => d.kind !== 'mixer').map((d): [ReactNode, string, string, boolean] => [<HardDrive key={d.id} />, d.name, !d.online ? d.error || 'Ne répond pas' : d.recording ? 'Enregistre' : d.left !== null && d.left < 3600 ? 'Moins d’une heure libre' : 'Prêt', d.online && (d.left === null || d.left >= 3600)]),
    ...(w.lights ? [[<Lightbulb key="e" />, 'Lumières', w.lights.error || `${w.set.lights.fixtures.length} projecteurs`, !w.lights.error] as [ReactNode, string, string, boolean]] : []),
    ...(w.walls.length ? [[<MonitorPlay key="f" />, 'Écrans du plateau', w.walls.map((x) => x.name).join(', '), true] as [ReactNode, string, string, boolean]] : []),
    [<HardDrive key="g" />, 'Serveur Strata', w.disk.full ? 'Disque plein' : w.disk.hours === null ? 'Prêt' : `${Math.floor(w.disk.hours)} h libres`, !w.disk.full],
  ];
  return <>{L.map(([ic, t, d, ok]) => <Row key={t} i={ic} t={t} s={d}>{ok ? <Check className="gn" /> : <CircleAlert className="or" />}</Row>)}</>;
}
function Rec() {
  const { w, s, put, can } = useShow();
  const ok = can('studio.record') && !w.roll;
  const iso = s.record.includes('cams');
  const has = (k: string) => s.record.includes(k);
  const flip = (k: string) => void put({ record: has(k) ? s.record.filter((x) => x !== k) : [...s.record, k] });
  const casts = w.outputs.filter((o) => o.cast);
  const files = w.roll?.files ?? [];
  return <><Row t="CLEAN" s="Sans titres ni habillage"><Sw t="CLEAN" on={has('clean')} off={!ok} tap={() => flip('clean')} /></Row><Row t="ISO" s="Chaque caméra à part"><Sw t="ISO" on={iso} off={!ok} tap={() => flip('cams')} /></Row>
    {iso && (w.cams ?? []).map((c) => <Row key={c} t={`ISO ${called(w, c)}`}><Sw t={`ISO ${called(w, c)}`} on={!s.noiso.includes(c)} off={!ok} tap={() => void put({ noiso: s.noiso.includes(c) ? s.noiso.filter((x) => x !== c) : [...s.noiso, c] })} /></Row>)}
    <h4>Enregistreurs</h4>{flows(w, s).map((f) => { const on = goesTo(w, s, f); return <Row key={f} t={flowName(w, f)} c="wr"><div className="mul">{decksFor(w, f).map((k) => <button key={k.id} type="button" disabled={!ok} aria-pressed={on.includes(k.id)} className={on.includes(k.id) ? 'on' : ''} onClick={() => { const b = flipDeck(w, s, f, k.id); if (b) void put(b); }}>{k.name}</button>)}</div></Row>; })}
    {files.length > 0 && <><h4>En cours</h4>{files.map((f) => <Row key={f.name} t={f.name} s={f.error || (f.lost ? `${f.lost} images manquantes` : undefined)}>{f.ok && !f.lost ? <Check className="gn" /> : <CircleAlert className="or" />}</Row>)}</>}
    <h4>Ensuite</h4><Row i={<HardDrive />} t="Envoyer sur"><Sel t="Envoyer sur" off={!can('studio.files.send')} v={s.copy.server} l={[['', w.store?.name ?? 'Serveur Strata'], ...w.servers.map((x): [string, string] => [x.id, x.name])]} on={(v) => void put({ copy: { ...s.copy, server: v, all: true } })} /></Row>
    <h4>Direct</h4>{casts.length ? casts.map((o) => <Row key={o.id} i={<Radio />} t={o.name} s={o.on && w.roll ? 'En cours' : undefined}><Sw t={o.name} on={s.send.includes(o.id)} off={!can('studio.broadcast') || !!w.roll} tap={() => void put({ send: s.send.includes(o.id) ? s.send.filter((x) => x !== o.id) : [...s.send, o.id] })} /></Row>) : <p className="no">Aucune destination reliée à ce studio dans le Routage.</p>}</>;
}
