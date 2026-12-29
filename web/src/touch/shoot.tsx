// L'enregistrement puis le tournage : quoi, où, qui réalise ; le départ, l'antenne, la fin, les fichiers.
import { useEffect, useRef, useState, type ReactNode } from 'react';
import { ArrowLeft, Check, Clapperboard, FastForward, Globe, Hand, HardDrive, Layers, Lightbulb, Lock, Pause, Play, Plus, Power, Radio, RectangleVertical, Rewind, RotateCcw, ScrollText, Server, Sparkles, Square, Star, Timer, Users, Video, X } from 'lucide-react';
import { api, report } from '../api';
import { remains, useBeat } from '../Media';
import type { Element1, State, Take } from '../types';
import { minutes, mmss } from '../guide/parts';
import { useNow } from '../util';
import { act } from './begin';
import { sign, useElements } from './dress';
import { ask, Av, Band, called, cameras, cx, decksFor, first, flipDeck, flowName, flows, goesTo, holder, Img, Meter, Page, Pick, send, Tile, use, useShow, wides } from './kit';
import { Thumb } from './videos';

export function Flux() {
  const { w, s, put } = useShow();
  const has = (k: string) => s.record.includes(k);
  const flip = (k: string) => void put({ record: has(k) ? s.record.filter((x) => x !== k) : [...s.record, k] });
  const cam = s.people.find((p) => p.cam)?.cam ?? wides(w, s)[0]?.id;
  return <Page t="Que faut-il enregistrer ?" c="mid"><div className="wh fx"><Tile on c="lk"><span className="im"><Img id={cam} />{s.tall && <Band />}</span><b>PGM</b><small><Lock />{s.tall ? 'L’émission montée, en 16:9 et en 9:16' : 'L’émission montée, toujours enregistrée'}</small></Tile><Tile on={has('clean')} tap={() => flip('clean')}><span className="im"><Img id={cam} /></span><b>CLEAN</b><small>Sans titres ni habillage</small></Tile><Tile on={has('cams')} tap={() => flip('cams')}><span className="im qd">{(w.cams ?? []).slice(0, 4).map((c) => <span key={c}><Img id={c} /></span>)}</span><b>ISO</b><small>Chaque caméra à part, pour le montage</small></Tile></div></Page>;
}
export function Isos() {
  const { w, s, put } = useShow();
  const l = w.cams ?? [];
  const off = s.noiso;
  return <Page t="Quelles caméras ?" s="Retirez celles dont vous n’avez pas besoin." off={l.every((c) => off.includes(c))} c="mid"><div className="vids">{l.map((c) => { const p = holder(s, c); return <Tile key={c} c="vd" on={!off.includes(c)} tap={() => void put({ noiso: off.includes(c) ? off.filter((x) => x !== c) : [...off, c] })}><span className="im"><Img id={c} /></span><b>{called(w, c)}</b><small>{p ? first(p, s.people.indexOf(p)) : 'Plan large'}</small></Tile>; })}</div></Page>;
}
export function Decks() {
  const { w, s, put } = useShow();
  const l = flows(w, s);
  return <Page t="Où enregistrer ?" s="Un flux peut aller à plusieurs endroits à la fois." c="dk"><div className={cx('dks', l.length > 4 && 'xs', l.length > 6 && 'xxs')}>{l.map((f) => { const on = goesTo(w, s, f); return <div key={f}><b>{flowName(w, f)}</b><div className="sg">{decksFor(w, f).map((k) => <button key={k.id} type="button" aria-pressed={on.includes(k.id)} className={on.includes(k.id) ? 'on' : ''} onClick={() => { const b = flipDeck(w, s, f, k.id); if (b) void put(b); }}>{on.includes(k.id) && <Check strokeWidth={3} />}{k.name}</button>)}</div></div>; })}</div></Page>;
}
export function Send() {
  const { w, s, put, next } = useShow();
  const pick = (server: string) => void put({ copy: { ...s.copy, server, all: true } }).then((ok) => ok && next());
  return <Page t="Où envoyer les fichiers ?" s="Une fois l’émission terminée." none c="mid"><div className="wh sv">{w.servers.map((x) => <Tile key={x.id} on={s.copy.server === x.id} tap={() => pick(x.id)}><span className="ic"><Server /></span><b>{x.name}</b></Tile>)}<Tile on={!s.copy.server} tap={() => pick('')}><span className="ic"><HardDrive /></span><b>{w.store ? w.store.name : 'Serveur Strata'}</b><small>{w.store ? 'Celui du studio' : 'Ils restent là où ils sont enregistrés'}</small></Tile></div></Page>;
}
export function By() {
  const { w, s, put, next } = useShow();
  const m = w.mixer?.kind === 'atem' ? 'l’ATEM' : w.mixer ? 'vMix' : '';
  return <Page t="Qui réalise ?" s="Vous pourrez reprendre la main à tout moment." none c="mid"><Pick v={s.manual} l={[{ v: false, t: 'L’IA', s: m ? `L’IA choisit les plans et pilote ${m}` : 'L’IA choisit les plans', i: <Sparkles /> }, { v: true, t: 'À la main', s: m ? `Quelqu’un choisit les plans, ici ou sur ${m}` : 'Quelqu’un choisit les plans', i: <Hand /> }]} on={(v) => void put({ manual: v }).then((ok) => ok && next())} /></Page>;
}
const casts = (w: State) => w.outputs.filter((o) => o.cast);
export const live = (w: State) => casts(w).filter((o) => w.show?.send.includes(o.id));
export function Live() {
  const { w, s, f, say, put, next } = useShow();
  const l = casts(w);
  const on = (v: boolean) => void (v ? Promise.resolve(true) : put({ send: s.send.filter((x) => !l.some((o) => o.id === x)) })).then((ok) => ok && (say('live', v), next()));
  return <Page t="Un direct en plus ?" none c="mid"><Pick v={f.said.live ?? (live(w).length ? true : undefined)} l={[{ v: false, t: 'Non, on enregistre', i: <Square /> }, { v: true, t: 'Oui, en direct', s: l.length ? undefined : 'Aucune destination reliée à ce studio', off: !l.length, i: <Radio /> }]} on={on} /></Page>;
}
export function Dests() {
  const { w, s, put } = useShow();
  return <Page t="En direct où ?" off={!live(w).length} c="mid"><div className="wh sv">{casts(w).map((o) => { const on = s.send.includes(o.id); return <Tile key={o.id} on={on} tap={() => void put({ send: on ? s.send.filter((x) => x !== o.id) : [...s.send, o.id] })}><span className="ic"><Globe /></span><b>{o.name}</b></Tile>; })}</div></Page>;
}
export function Keep() {
  const { s, f, say, next } = useShow();
  const on = (v: boolean) => void (v && !f.said.keep ? send('POST', `/api/shows/${s.id}/keep`, { name: s.name }) : Promise.resolve(true)).then((ok) => ok && (say('keep', v), next()));
  return <Page t="La retrouver la prochaine fois ?" s="Le studio garde vos réglages, pas les personnes ni les vidéos." none c="mid"><Pick v={f.said.keep} l={[{ v: true, t: 'Oui, dans les habituelles', i: <Star /> }, { v: false, t: 'Non, juste cette fois', i: <X /> }]} on={on} /></Page>;
}

/** Lance le décompte ; un serveur très chargé demande une confirmation. */
export async function roll(live: boolean, force = false): Promise<void> {
  try {
    await api('POST', '/api/guide/count', { live, force });
  } catch (e) {
    if (!force && (e as Error).message === 'the server is busy') {
      if (await ask({ t: 'Le serveur est très chargé', s: 'Des images peuvent manquer à l’enregistrement.', yes: 'Enregistrer quand même' })) return roll(live, true);
    } else report(e);
  }
}
export function Ready() {
  const { w, s, go, back, airs, can } = useShow();
  const near = s.people.filter((p) => !p.remote && p.cam).length;
  const wide = wides(w, s).length;
  const l = flows(w, s);
  const iso = l.filter((f) => !['pgm', 'clean'].includes(f)).length;
  const clips = s.jingles.filter((j) => j.kind !== 'back');
  const at = Math.max(0, s.people.findIndex((p) => !p.remote));
  const casts1 = live(w);
  const words = s.script.trim() ? s.script.trim().split(/\s+/).length : 0;
  const L: [string, ReactNode, string, string][] = [
    ['Durée', <Timer key="1" />, minutes(s.minutes), 'duree'], ['Format', <RectangleVertical key="9" />, s.tall ? '9:16 privilégié' : '16:9', 'format'],
    ['Personnes', <Users key="2" />, s.people.map(first).join(', '), 'combien'],
    ...(w.lights?.scenes.length ? [['Lumière', <Lightbulb key="3" />, `${w.lights.scenes.find((x) => x.id === (s.lights || w.lights?.on))?.name ?? 'Telle quelle'}${Object.keys(s.levels).length ? ', modifiée' : ''}`, 'ambiance'] as [string, ReactNode, string, string]] : []),
    ['Images', <Video key="4" />, `${near} ${near > 1 ? 'gros plans' : 'gros plan'}, ${wide} ${wide > 1 ? 'larges' : 'large'}`, cameras(w).length ? `camera-${at}` : 'places'],
    ['Prompteur', <ScrollText key="11" />, words ? `${words} mots` : 'Aucun texte', 'prompteur'],
    ['Vidéos', <Clapperboard key="5" />, clips.map((c) => c.name).join(', ') || 'Aucune', 'videos'],
    ['Enregistrement', <HardDrive key="6" />, [...l.filter((f) => ['pgm', 'clean'].includes(f)).map((f) => flowName(w, f)), ...(iso ? [`${iso} ISO`] : [])].join(', '), 'flux'],
    ['Habillage', <Layers key="10" />, s.dress.on ? called(w, s.dress.input) || 'Oui' : 'Aucun', 'habillage'],
    ['Réalisation', <Sparkles key="7" />, s.manual ? 'À la main' : 'Par l’IA', 'realisation'], ['Direct', <Radio key="8" />, casts1.map((o) => o.name).join(', ') || 'Non', 'direct'],
  ];
  const may = airs && can('studio.run');
  const lost = !w.cams?.length;
  return <><main className="pg rdy"><header><h1>{s.name || 'Émission'}</h1><p className={w.disk.full || lost ? 'warn' : ''}>{w.disk.full ? 'Le disque est plein' : lost ? 'Aucune caméra n’a d’image' : 'Tout est prêt. Touchez une ligne pour la changer.'}</p></header><div className="rl">{L.map(([t, ic, v, to]) => <button key={t} type="button" onClick={() => go(to)}>{ic}<span><small>{t}</small><b>{v}</b></span></button>)}</div><button type="button" className="recb" disabled={!may || lost || w.disk.full} title={may ? undefined : 'Pas permis ici'} onClick={() => void roll(casts1.length > 0)}><i /><b>Enregistrer</b></button></main><footer className="ft">{back && <button type="button" className="rd" aria-label="Retour" onClick={back}><ArrowLeft /></button>}</footer></>;
}
export function Down() {
  const { w } = use();
  const t = useNow();
  const n = Math.max(0, Math.ceil(((w.guide.count?.at ?? 0) - t) / 1000));
  return <main className="pg cd"><svg viewBox="0 0 200 200"><circle cx="100" cy="100" r="92" /><circle cx="100" cy="100" r="92" className="k" /></svg><b key={n}>{n || ''}</b><p>Silence sur le plateau</p><button type="button" className="gh" onClick={() => void send('DELETE', '/api/guide/count')}>Annuler</button></main>;
}

/* — À l'antenne — */
/** Les médias de l'émission, chacun sur sa touche. */
export function Clips({ thumb = true }: { thumb?: boolean }) {
  const { w, s, airs, can } = useShow();
  const l = s.jingles.filter((j) => j.kind !== 'back');
  const on = (id: string) => (w.insert.jingle?.id === id ? w.insert.jingle : (w.walls.find((x) => x.on?.id === id && !x.on.rest)?.on ?? null));
  useBeat(l.some((j) => on(j.id)));
  if (!l.length) return null;
  return <div className="cl">{l.map((j) => {
    const p = on(j.id);
    const wall = j.place.startsWith('wall:') ? j.place.slice(5) : '';
    const load = j.player ? w.loads?.[j.id] : undefined;
    const go = () => void (p && wall ? send('POST', `/api/walls/${wall}`, { id: '', repeat: false }) : send('POST', '/api/jingle', { id: p ? '' : j.id, repeat: j.repeat }));
    return <button key={j.id} type="button" className={p ? 'on' : ''} disabled={!airs || !can(wall ? 'studio.screens' : 'studio.jingle') || (!!load && load !== 'ok')} onClick={go}>{thumb && <Thumb j={j} />}<b>{j.name}</b>{p ? <><small>{remains(p)}</small><Square fill="currentColor" /></> : <Play fill="currentColor" />}</button>;
  })}</div>;
}
/** Une touche par élément de l'habillage ; le titre passe au suivant une fois retiré. */
export function Graphics({ c = 'gx' }: { c?: string }) {
  const { w, s, airs, can } = useShow();
  const d = s.dress;
  const { items } = useElements(d.on);
  const n = useRef(0);
  if (!d.on) return null;
  const all: Element1[] = [...(d.item && d.names ? [d.item] : []), ...new Set([...d.items, ...(d.title ? [d.title] : [])])].map((id) => items.find((x) => x.id === id) ?? { id, name: id === d.item ? 'Nom' : (id.split('/').pop() ?? id), kind: id === d.item ? 'name' : id === d.title ? 'title' : 'plain' });
  const who = s.people.find((p) => p.cam && p.cam === w.air.cam);
  return <div className={c}>{all.map((e) => {
    const on = e.id in (w.elements ?? {});
    const I = sign(e);
    const tap = () => {
      const body = e.kind === 'name' ? { who: who?.id ?? '' } : e.kind === 'title' ? { text: d.titles[n.current % Math.max(1, d.titles.length)] ?? '' } : {};
      if (on && e.kind === 'title') n.current++;
      void send('POST', '/api/dress', { id: e.id, on: !on, ...(on ? {} : body) });
    };
    return <button key={e.id} type="button" aria-pressed={on} className={on ? 'on' : ''} disabled={!airs || !can('studio.dress') || (e.kind === 'name' && !on && !who)} onClick={tap}><I />{e.kind === 'name' ? 'Nom' : e.kind === 'title' ? 'Titre' : e.name}</button>;
  })}</div>;
}
/** Le prompteur : montré, qui défile, plus vite, moins vite. */
export function Prompt() {
  const { w, s, can } = useShow();
  const p = w.prompt;
  if (!s.script.trim() || !can('studio.people')) return null;
  const go = (b: object) => void send('POST', '/api/prompt', b);
  return <div className="prm"><button type="button" className={p.show ? 'on' : ''} title="Prompteur" aria-label="Montrer le prompteur" aria-pressed={p.show} onClick={() => go({ show: !p.show })}><ScrollText /></button><button type="button" aria-label="Reculer" disabled={!p.show} onClick={() => go({ by: -12 })}><Rewind /></button><button type="button" className={p.on ? 'on' : ''} aria-label={p.on ? 'Arrêter le texte' : 'Faire défiler'} disabled={!p.show} onClick={() => go({ on: !p.on })}>{p.on ? <Pause /> : <Play />}</button><button type="button" aria-label="Avancer" disabled={!p.show} onClick={() => go({ by: 12 })}><FastForward /></button><button type="button" aria-label="Moins vite" disabled={!p.show} onClick={() => go({ wpm: Math.max(60, p.wpm - 10) })}>−</button><small>{p.wpm}</small><button type="button" aria-label="Plus vite" disabled={!p.show} onClick={() => go({ wpm: Math.min(300, p.wpm + 10) })}>+</button></div>;
}
/** Refaire, garder un bon moment, faire une pause. */
export function Moments() {
  const { airs, can } = use();
  const [hit, setHit] = useState(false);
  const good = () => void send('POST', '/api/guide/mark', { kind: 'good' }).then((ok) => { if (ok) { setHit(true); setTimeout(() => setHit(false), 1400); } });
  const may = airs && can('studio.redo');
  return <div className="qk" style={{ gridTemplateColumns: 'repeat(3, 1fr)' }}><button type="button" disabled={!may} onClick={() => void send('POST', '/api/guide/mark', { kind: 'redo' })}><RotateCcw />On la refait</button><button type="button" className={hit ? 'on' : ''} disabled={!may} onClick={good}>{hit ? <Check /> : <Star />}{hit ? 'Noté' : 'Bon moment'}</button><button type="button" disabled={!airs || !can('studio.hold')} onClick={() => void send('POST', '/api/guide/hold', { on: true })}><Pause />Pause</button></div>;
}
/** Ce qui se passe par-dessus le tournage : on refait, ou on attend. */
export function Over() {
  const { w, s } = useShow();
  const { redo, hold } = w.guide;
  if (hold) return <div className="ovr"><h1>Pause</h1><p>{w.roll?.live ? 'L’image d’attente est à l’antenne' : 'Ce passage sera coupé au montage'}</p><button type="button" className="go" onClick={() => void send('POST', '/api/guide/hold', { on: false })}>Reprendre<Play /></button></div>;
  if (!redo) return null;
  const p = s.people.find((x) => x.id === redo.who);
  return <div className="ovr"><p>{p ? `On reprend, à ${first(p, s.people.indexOf(p))}` : 'On reprend'}</p><h1>{redo.text ? `« ${redo.text} »` : redo.question ? 'Reposez la question' : 'Reprenez votre phrase'}</h1><button type="button" onClick={() => void send('DELETE', '/api/guide/redo')}>Annuler</button></div>;
}
/** Qui réalise : une seule touche, dans les deux sens. */
export function Mode() {
  const { w, s, put, airs, can } = useShow();
  const hand = s.manual || !!w.lead;
  const p = s.people.find((x) => x.id === w.air.speaker);
  const says = w.lead ? `La main est sur ${w.lead.on}` : hand ? 'Touchez pour rendre la main à l’IA' : w.insert.jingle ? w.insert.jingle.name : p ? `${first(p, s.people.indexOf(p))} parle` : w.air.cam ? called(w, w.air.cam) : '';
  return <button type="button" className={cx('md', hand && 'on')} disabled={!airs || !can('studio.pace')} onClick={() => void (hand ? send('POST', '/api/auto') : put({ manual: true }))}>{hand ? <Hand /> : <Sparkles className="iac" />}<span><b>{hand ? 'Vous réalisez' : 'L’IA réalise'}</b><small>{says}</small></span></button>;
}
/** Demander un plan : chacun, et les plans larges. */
export function Shots() {
  const { w, s, airs, can } = useShow();
  const take = (cam: string) => void send('POST', '/api/cut', { cam });
  const over = w.insert.doc === 'full' || !!w.insert.jingle;
  const no = !airs || !can('studio.cut');
  const ok = (id: string) => !!w.inputs.find((i) => i.id === id)?.ok;
  return <>{s.people.filter((p) => p.cam).map((p) => { const i = s.people.indexOf(p); return <button key={p.id} type="button" className={!over && w.air.cam === p.cam ? 'on' : ''} disabled={no || !ok(p.cam)} onClick={() => take(p.cam)}><Av n={p.name} i={i} /><b>{first(p, i)}</b></button>; })}{wides(w, s).map((c, _, a) => <button key={c.id} type="button" className={!over && w.air.cam === c.id ? 'on' : ''} disabled={no || !c.ok} onClick={() => take(c.id)}><span className="av gp"><Users /></span><b>{a.length > 1 ? called(w, c.id) : 'Plan large'}</b></button>)}</>;
}
export function Clock() {
  const { w, s } = useShow();
  const t = useNow();
  const r = w.roll!;
  const run = t - (r.zero || r.at);
  const left = s.minutes * 60000 - run;
  return <div className="tm"><span><i />Enregistrement{r.live && <em>En direct</em>}</span><b>{mmss(run)}</b>{s.minutes > 0 && <small className={left < 120000 ? 'hot' : ''}>{left < 0 ? `Dépassé de ${mmss(-left)}` : `Reste ${mmss(left)}`}</small>}</div>;
}
export function Air({ stop }: { stop: () => void }) {
  const { w, s, airs, can } = useShow();
  const from = w.mixer ? (w.mixer.kind === 'atem' ? 'PGM, retour de l’ATEM' : 'PGM, retour de vMix') : 'PGM';
  return <main className="air"><section className="pgm"><div className="scr"><Img id="pgm" big />{s.tall && <Band />}<span className="tag">{from}</span><Over /></div><Meter id="pgm" n={48} /></section>
    <aside><Clock /><Mode /><Clips /><Graphics /><Prompt /><Moments /><button type="button" className="stop" disabled={!airs || !can('studio.run')} onClick={stop}><Square fill="currentColor" />Terminer</button></aside>
    <nav><small>Demander un plan</small><Shots /></nav></main>;
}
export function Stop({ no }: { no: () => void }) {
  const { w } = use();
  const t = useNow();
  const r = w.roll!;
  const [busy, setBusy] = useState(false);
  const end = () => (setBusy(true), void send('POST', '/api/run', { on: false }).then(() => setBusy(false)));
  return <main className="pg mid ask2"><header><h1>Terminer l’émission ?</h1><p>{mmss(t - (r.zero || r.at))} enregistrées. L’enregistrement continue tant que vous n’avez pas confirmé.</p></header><div className="duo"><Tile tap={no}><span className="ic"><Play /></span><b>Non, on continue</b></Tile><Tile c="rd2" off={busy} tap={end}><span className="ic"><Square fill="currentColor" /></span><b>Oui, terminer</b></Tile></div></main>;
}

/* — Après — */
function useTake(id: string) {
  const [t, set] = useState<Take | null>();
  useEffect(() => {
    let on = true;
    const read = () => void api<Take>('GET', `/api/takes/${id}`).then((x) => on && set(x), (e: Error) => on && /no longer|404/.test(e.message) && set(null));
    read();
    const k = setInterval(read, 1500);
    return () => ((on = false), clearInterval(k));
  }, [id]);
  return t;
}
export function Files({ id }: { id: string }) {
  const { w, s, can } = use();
  const t = useTake(id);
  const r = w.review.find((x) => x.id === id);
  const asked = useRef(false);
  // L'émission est bien fermée : on la monte, puis elle part où elle doit.
  useEffect(() => {
    if (!r?.ready || r.state || asked.current || !can('studio.files.finish')) return;
    asked.current = true;
    void send('POST', `/api/takes/${id}/finish`);
  }, [r?.ready, r?.state]);
  const l = t?.items ?? [];
  const to = s?.copy.server ? w.servers.find((x) => x.id === s.copy.server)?.name : w.store?.name;
  const made = r?.state ?? '';
  const row = (i: Take['items'][number]) => {
    const g = i.sent[i.sent.length - 1];
    if (i.error) return { k: 'ko', v: 0, t: 'À vérifier' };
    if (i.busy || !i.size) return { k: '', v: 15, t: 'Fermeture' };
    if (g?.state === 'error') return { k: 'ko', v: 60, t: 'Envoi refusé' };
    if (g?.state === 'wait') return { k: '', v: 70, t: 'Envoi' };
    if (!g && to && made !== 'ok') return { k: '', v: 40, t: 'Vérifié' };
    return { k: 'ok', v: 100, t: g ? 'Arrivé' : 'Prêt' };
  };
  const st = l.map(row);
  const bad = st.some((x) => x.k === 'ko') || made === 'error';
  const end = l.length > 0 && st.every((x) => x.k) && (made === 'ok' || made === 'error' || !can('studio.files.finish'));
  return <Page t={!end ? 'On range les fichiers' : bad ? 'Des fichiers sont à vérifier' : 'Tous les fichiers sont arrivés'} s={made === 'busy' ? `Montage de l’émission${r?.progress ? `, ${Math.round(r.progress * (r.progress > 1 ? 1 : 100))} %` : ''}` : bad ? 'Ils restent dans les enregistrements de la régie.' : to ? `Vérifiés, puis envoyés sur ${to}. Vous pouvez quitter le plateau.` : 'Vérifiés un par un. Vous pouvez quitter le plateau.'} c="fl"><div className={cx('fls', l.length > 4 && 'two')}>{l.map((i, k) => <div key={i.id} className={st[k].k}><b>{i.name}<small>{i.file.split('.').pop()!.toUpperCase()}</small></b><span className="br"><i style={{ width: `${st[k].v}%` }} /></span><small>{st[k].t}</small><em><Check strokeWidth={3} /></em></div>)}</div></Page>;
}
export function End({ id, fresh }: { id: string; fresh: () => void }) {
  const { w, can, airs } = use();
  const t = useTake(id);
  const n = t?.items.length ?? 0;
  return <main className="pg mid end"><span className="done"><Check strokeWidth={2.4} /></span><header><h1>Émission terminée</h1>{t && <p>{t.name && `${t.name.replace(/ \d{4}-\d\d-\d\d$/, '')}, `}{mmss(t.end - t.at)}, {n} {n > 1 ? 'fichiers' : 'fichier'}.</p>}</header><div className="duo"><Tile tap={fresh}><span className="ic"><Plus /></span><b>Nouvelle émission</b></Tile><Tile off={!airs || !can('studio.power')} tap={() => (act('off'), fresh())}><span className="ic"><Power /></span><b>Éteindre le studio</b>{w.power.mode === 'off' && <small>Déjà éteint</small>}</Tile></div></main>;
}
