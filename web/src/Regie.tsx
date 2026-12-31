// La régie d'un studio : une seule page, avant et pendant le tournage. Ce que fait l'IA, tous les réglages de l'émission
// ouverte ; à droite, la vérification et l'essai, puis le temps, les micros et les enregistreurs.
import { useEffect, useRef, useState } from 'react';
import { Dropdown, Segmented, Switch, confirmDialog, openContextMenu, promptDialog, type MenuEntry } from '@strata/ui';
import { ArrowDown, ArrowUp, Check, ChevronDown, Clapperboard, CloudUpload, Database, EllipsisVertical, Hand, LogIn, LogOut, Mic, Music, Pencil, Phone, Play, Plus, Power, Server, SlidersHorizontal, Sparkles, Square, Trash2, TriangleAlert, Tv, Users, Volume2, VolumeX } from 'lucide-react';
import type { Props } from './App';
import { api, here, report, upload } from './api';
import { Box, Face, Mood, Picture, Vu, first, hasPicture, named, short, short2 } from './bits';
import { Chip, CopyDialog, DecksDialog, DressDialog, NEW, PersonDialog, PickDialog, seated, ShowDialog } from './Dialogs';
import { minutes, mmss } from './guide/parts';
import { turnOff } from './guide/Power';
import { listen, useSolo } from './live';
import { KIND, kinds, launch, playing, remains, right, useBeat } from './Media';
import { placedLamps } from './plateau/set';
import { sign, useElements } from './touch/dress';
import { title } from './touch/flow';
import { decksFor, flowName, flows, goesTo, lampName } from './touch/kit';
import type { Element1, How, Input, Jingle, Kind, Pace, Person, Show, State } from './types';
import { day, hms, now, useNow } from './util';

type Often = 'often' | 'rare' | 'never';
const OFTEN: { value: Often; label: string }[] = [{ value: 'often', label: 'Souvent' }, { value: 'rare', label: 'Parfois' }, { value: 'never', label: 'Jamais' }];
const HOW: { value: How | ''; label: string }[] = [{ value: '', label: 'Jamais' }, { value: 'full', label: 'En grand' }, { value: 'side', label: 'À côté' }];
const PACE: { value: Pace; label: string }[] = [{ value: 'calm', label: 'Rythme posé' }, { value: 'normal', label: 'Rythme normal' }, { value: 'fast', label: 'Rythme vif' }];
const RECORD = [['pgm', 'PGM'], ['clean', 'CLEAN'], ['cams', 'Chaque caméra'], ['mics', 'Chaque micro'], ['mp3', 'MP3'], ['vertical', 'Version 9:16']] as const;
const mixer = (w: State) => (w.mixer ? (w.mixer.kind === 'atem' ? 'l’ATEM' : 'vMix') : '');
const send = (m: string, p: string, b?: unknown) => void api(m, p, b).catch(report);
type Set1 = (b: Partial<Show>) => Promise<boolean>;
interface Part extends Pick<Props, 'w' | 'can' | 'airs'> { s: Show; set: Set1 }

/** Qui réalise, et le basculement entre l'IA et la main. */
function Who({ w, s, can, airs, set }: Part) {
  const t = useNow();
  const m = mixer(w);
  // L'IA ne réalise pas dans ce studio : seule la main reste.
  const hand = s.manual || !!w.lead || !w.ai.direct;
  const p = s.people.find((x) => x.id === w.air.speaker);
  const since = w.air.since ? `, à l’antenne depuis ${mmss(t - w.air.since)}` : '';
  const down = w.mixer && !w.mixer.online;
  const says = down ? `${m === 'vMix' ? 'vMix' : 'L’ATEM'} ne répond pas` : w.lead ? `Depuis ${hms(w.lead.at)}, sur ${w.lead.on}` : hand ? 'Touchez une image pour la mettre à l’antenne' : w.insert.jingle ? `${w.insert.jingle.name}, à l’antenne` : p ? `${first(p)} parle${since}` : w.air.cam ? `${named(w, w.air.cam)}${since}` : 'En attente d’une image';
  return (
    <div className="dir">
      <span className={hand ? 'ph' : ''}>{hand ? <Hand size={17} /> : <Sparkles size={17} />}</span>
      <div><b>{hand ? 'Vous réalisez' : 'L’IA réalise'}{m && `, sur ${m}`}</b><small className={down ? 'warn' : ''}>{says}</small></div>
      <fieldset disabled={!airs || !can('studio.pace') || !w.ai.direct}><Segmented value={hand ? 'main' : 'ia'} onChange={(x) => (x === 'ia' ? send('POST', '/api/auto') : void set({ manual: true }))} options={[{ value: 'ia', label: 'IA' }, { value: 'main', label: 'À la main' }]} /></fieldset>
    </div>
  );
}

/** Toutes les images : on touche, elle passe à l'antenne ; dessous, combien l'IA s'en sert. */
function Sources({ w, s, can, airs, set }: Part) {
  const over = w.insert.doc === 'full' || !!w.insert.jingle;
  const cut = airs && can('studio.cut');
  const place = can('studio.people');
  // Un canal de Call sans invité n'est pas une image de l'émission.
  const cams = w.inputs.filter((i) => i.video && (i.kind === 'camera' || s.people.some((p) => p.cam === i.id)));
  const more = w.inputs.filter((i) => i.kind === 'source' && i.video && !cams.includes(i));
  const often = (cam: string, v: Often) => void set({ off: v === 'never' ? [...s.off.filter((x) => x !== cam), cam] : s.off.filter((x) => x !== cam), rare: v === 'rare' ? [...s.rare.filter((x) => x !== cam), cam] : s.rare.filter((x) => x !== cam) });
  const card = (i: Input) => {
    const l = s.people.filter((p) => p.cam === i.id);
    const v: Often = s.off.includes(i.id) ? 'never' : s.rare.includes(i.id) ? 'rare' : 'often';
    const far = l.find((p) => p.remote);
    const n = far ? first(far) : short(w, i);
    return <div key={i.id} className={!over && w.air.cam === i.id ? 'on' : v === 'never' ? 'no' : ''}><button type="button" disabled={!cut || !i.ok} title={`Mettre ${n} à l’antenne`} aria-label={`Mettre ${n} à l’antenne`} onClick={() => send('POST', '/api/cut', { cam: i.id })}><Picture id={i.id} ok={i.ok} /></button><span><b>{n}</b><small>{far ? 'À distance' : l.map(first).join(', ') || 'Plan large'}</small></span><Dropdown<Often> value={v} disabled={!place} options={OFTEN} onChange={(x) => often(i.id, x)} /></div>;
  };
  const other = (i: Input) => {
    const how = s.sources[i.id] ?? '';
    const on = w.insert.source === i.id && !!w.insert.doc;
    return <div key={i.id} className={on ? 'on' : how ? '' : 'no'}><button type="button" disabled={!airs || !can('studio.computer') || !how || (!on && !i.ok)} title={on ? 'Retirer' : 'Montrer'} aria-label={`${on ? 'Retirer' : 'Montrer'} ${short(w, i)}`} onClick={() => send('POST', '/api/source', { id: i.id, how: on ? '' : how })}><Picture id={i.id} ok={i.ok} /></button><span><b>{short(w, i)}</b><small>{on ? 'À l’antenne' : 'Autre source'}</small></span><Dropdown<How | ''> value={how} disabled={!place} options={HOW} onChange={(h) => { const { [i.id]: _, ...l } = s.sources; void set({ sources: h ? { ...l, [i.id]: h } : l }); }} /></div>;
  };
  if (!cams.length && !more.length) return <p className="muted">Aucune image. Elles se relient à Studio dans le Routage.</p>;
  return <div className="srcs">{cams.map(card)}{more.map(other)}</div>;
}

function Table({ w, s, can, airs, set }: Part) {
  const [person, setPerson] = useState<Person | null>(null);
  const place = can('studio.people');
  const add = (e: React.MouseEvent) => openContextMenu(e, [{ label: 'Au plateau', icon: <Users size={16} />, onClick: () => setPerson({ ...NEW, ...seated(w, s) }) }, { label: 'À distance', icon: <Phone size={16} />, onClick: () => setPerson({ ...NEW, remote: true }) }]);
  return (
    <Box t="Autour de la table" r={place && <button type="button" className="btn sm" onClick={add}><Plus size={13} />Personne</button>}>
      {s.people.length ? <div className="tb4">{s.people.map((p) => <button key={p.id} type="button" disabled={!place} onClick={() => setPerson(p)}><Face s={s} p={p} z={42} /><b>{p.name}</b><small>{p.role || (p.remote ? 'À distance' : named(w, p.cam) || 'Plan large')}</small></button>)}</div> : <p className="muted pad">Personne</p>}
      {w.guests.list.length > 0 && <div className="jl gst">{w.guests.list.map((g) => <div key={g.id}><i><Phone size={16} /></i><b>{g.name}<small>{g.person ? 'Dans l’émission' : 'En attente'}</small></b><button type="button" className="btn sm" disabled={!airs || !can('studio.guests')} onClick={() => send('POST', `/api/guests/${g.id}`, { in: !g.person })}>{g.person ? <><LogOut size={13} />Faire sortir</> : <><LogIn size={13} />Faire entrer</>}</button></div>)}</div>}
      {person && <PersonDialog key={person.id} w={w} s={s} p={person} save={(people) => set({ people })} onClose={() => setPerson(null)} />}
    </Box>
  );
}

/** Les questions préparées par l'IA, à relire : une par ligne. */
function Questions({ w, s, can, set }: Part) {
  const may = can('studio.shows');
  const [text, setText] = useState(s.questions.join('\n'));
  const typing = useRef(false);
  useEffect(() => {
    if (!typing.current) setText(s.questions.join('\n'));
  }, [s.questions]);
  const { busy, error } = w.ai.work;
  const make = async () => {
    const subject = await promptDialog({ title: 'Préparer les questions', label: 'Sujet', value: s.name, confirm: 'Préparer' });
    if (subject === null || (s.questions.length > 0 && !(await confirmDialog({ title: 'Remplacer les questions ?', confirm: 'Remplacer', danger: true })))) return;
    send('POST', `/api/shows/${s.id}/questions`, { subject });
  };
  return (
    <Box t="Questions" r={may && <button type="button" className="btn sm" disabled={busy} onClick={() => void make()}><Sparkles size={13} />{busy ? 'En préparation…' : 'Préparer'}</button>}>
      {error && <p className="warn pad">{error}</p>}
      <textarea className="qst" aria-label="Questions" placeholder="Une question par ligne" rows={Math.min(14, Math.max(3, s.questions.length + 1))} disabled={!may || busy} value={text} onFocus={() => (typing.current = true)} onChange={(e) => setText(e.target.value)} onBlur={() => ((typing.current = false), text !== s.questions.join('\n') && void set({ questions: text.split('\n') }))} />
    </Box>
  );
}

/** Les médias de l'émission : les lancer, leur genre, en prendre d'autres. */
function Medias({ w, s, can, airs, set }: Part) {
  const may = can('studio.jingles');
  const [busy, setBusy] = useState<number | null>(null);
  const [from, setFrom] = useState<'mam' | 'files' | ''>('');
  const pick = useRef<HTMLInputElement>(null);
  const wall = (j: Jingle) => (j.place.startsWith('wall:') ? j.place.slice(5) : 'air');
  const runs = (j: Jingle) => { const p = playing(w, wall(j)); return p?.id === j.id ? p : null; };
  useBeat(s.jingles.some(runs));
  const load = async (l: File[]) => {
    try {
      for (const f of l) {
        setBusy(0);
        await upload(`/api/shows/${s.id}/jingles?name=${encodeURIComponent(f.name)}`, f, setBusy);
      }
    } catch (e) {
      report(e);
    }
    setBusy(null);
  };
  const put = (id: string, b: Partial<Jingle>) => void set({ jingles: s.jingles.map((j) => (j.id === id ? { ...j, ...b } : j)) });
  const move = (i: number, d: number) => {
    const l = [...s.jingles];
    [l[i], l[i + d]] = [l[i + d], l[i]];
    void set({ jingles: l });
  };
  const more = (j: Jingle, i: number) => (e: React.MouseEvent) =>
    openContextMenu(e, [
      ...(j.still ? [] : [...kinds(j).map((k: Kind): MenuEntry => ({ label: KIND[k].name, side: j.kind === k ? 'Choisi' : undefined, disabled: j.kind === k, onClick: () => put(j.id, { kind: k }) })), 'sep' as const]),
      { label: 'Renommer', icon: <Pencil size={16} />, onClick: () => void promptDialog({ title: 'Renommer le média', label: 'Nom', value: j.name, confirm: 'Renommer' }).then((n) => n?.trim() && put(j.id, { name: n })) },
      { label: 'Monter', icon: <ArrowUp size={16} />, disabled: !i, onClick: () => move(i, -1) },
      { label: 'Descendre', icon: <ArrowDown size={16} />, disabled: i === s.jingles.length - 1, onClick: () => move(i, 1) },
      'sep',
      { label: 'Supprimer', icon: <Trash2 size={16} />, danger: true, onClick: () => void confirmDialog({ title: `Supprimer ${j.name} ?`, confirm: 'Supprimer', danger: true }).then((ok) => ok && set({ jingles: s.jingles.filter((x) => x.id !== j.id) })) },
    ]);
  const add = (e: React.MouseEvent) =>
    openContextMenu(e, [
      { label: 'Depuis cet ordinateur', icon: <CloudUpload size={16} />, onClick: () => pick.current?.click() },
      { label: 'Depuis le MAM', icon: <Database size={16} />, onClick: () => setFrom('mam') },
      { label: 'Depuis un serveur', icon: <Server size={16} />, onClick: () => setFrom('files') },
    ]);
  return (
    <Box t="Médias" r={may && <button type="button" className="btn sm" disabled={busy !== null} onClick={add}>{busy === null ? <><Plus size={13} />Média</> : busy < 100 ? `Envoi ${busy} %` : 'Lecture…'}</button>}>
      <input ref={pick} type="file" accept="video/*,audio/*,image/*,.mxf" multiple hidden onChange={(e) => (void load([...(e.target.files ?? [])]), (e.target.value = ''))} />
      {s.jingles.length ? <div className="jl">{s.jingles.map((j, i) => {
        const to = wall(j);
        const p = runs(j);
        const state = j.player ? w.loads?.[j.id] : undefined;
        // Un fond tourne sur les écrans : il ne se lance pas à l'antenne.
        const runs1 = j.kind !== 'back' || to !== 'air';
        return <div key={j.id} className={p ? 'on' : ''}><span className="th">{j.video && !j.clip ? <img src={here(`/api/media/${j.id}/thumb`)} alt="" loading="lazy" /> : <Music size={16} />}</span><b title={j.name}>{j.name}<small>{KIND[j.kind].name}{state && state !== 'ok' && (state === 'busy' ? ', part sur le lecteur' : `, ${state}`)}</small></b><small>{p ? remains(p) : j.still ? '' : j.repeat ? 'En boucle' : short2(j.ms)}</small>{runs1 && <button type="button" className="ib" disabled={!airs || !can(right(to)) || (!!state && state !== 'ok')} title={p ? 'Arrêter' : 'Lancer'} aria-label={`${p ? 'Arrêter' : 'Lancer'} ${j.name}`} onClick={() => void launch(to, p ? '' : j.id, j.repeat).catch(report)}>{p ? <Square size={13} fill="currentColor" /> : <Play size={15} />}</button>}{may && <button type="button" className="ib" title="Plus" aria-label={`Plus, ${j.name}`} onClick={more(j, i)}><EllipsisVertical size={15} /></button>}</div>;
      })}</div> : <p className="muted pad">Aucun</p>}
      {from && <PickDialog s={s} place={from} onClose={() => setFrom('')} />}
    </Box>
  );
}

function Dressing({ w, s, can, airs, set }: Part) {
  const [edit, setEdit] = useState(false);
  const may = can('studio.dress');
  const d = s.dress;
  const n = useRef(0);
  const l = w.inputs.filter((i) => i.kind === 'dress');
  const { items } = useElements(d.on);
  const all: Element1[] = d.on ? [...(d.item && d.names ? [d.item] : []), ...new Set([...d.items, ...(d.title ? [d.title] : [])])].map((id) => items.find((x) => x.id === id) ?? { id, name: id === d.item ? 'Nom' : (id.split('/').pop() ?? id), kind: id === d.item ? 'name' : id === d.title ? 'title' : 'plain' }) : [];
  const who = s.people.find((p) => p.cam && p.cam === w.air.cam);
  const show = (e: Element1) => {
    const on = e.id in (w.elements ?? {});
    // Le titre passe au suivant une fois retiré.
    const body = on ? {} : e.kind === 'name' ? { who: who?.id ?? '' } : e.kind === 'title' ? { text: d.titles[n.current % Math.max(1, d.titles.length)] ?? '' } : {};
    if (on && e.kind === 'title') n.current++;
    send('POST', '/api/dress', { id: e.id, on: !on, ...body });
  };
  return (
    <Box t="Habillage" r={l.length > 0 && <Dropdown className="ddr" disabled={!may} value={d.on ? d.input : ''} options={[{ value: '', label: 'Aucun' }, ...l.map((i) => ({ value: i.id, label: short(w, i) }))]} onChange={(v) => void set({ dress: { ...d, on: !!v, input: v || d.input } })} />}>
      {!l.length ? <p className="muted pad">À relier à Studio dans le Routage</p> : d.on && <>
        <div className="swl"><div><span>Affiché par l’IA<small>Le nom de qui parle, le titre annoncé</small></span><fieldset disabled={!may}><Switch checked={!d.hand} onChange={(v) => void set({ dress: { ...d, hand: !v } })} /></fieldset></div></div>
        <div className="chs">{all.map((e) => { const I = sign(e); const on = e.id in (w.elements ?? {}); return <Chip key={e.id} on={on} off={!airs || !may || (e.kind === 'name' && !on && !who)} icon={<I />} title={on ? 'Retirer de l’image' : 'Afficher'} onClick={() => show(e)}>{e.kind === 'name' ? 'Nom' : e.kind === 'title' ? 'Titre' : e.name}</Chip>; })}{may && <button type="button" className="ib" title="Choisir les éléments" aria-label="Choisir les éléments" onClick={() => setEdit(true)}><Pencil size={15} /></button>}</div>
      </>}
      {edit && <DressDialog s={s} onClose={() => setEdit(false)} />}
    </Box>
  );
}

function Fader({ v, off, on }: { v: number; off?: boolean; on: (n: number) => void }) {
  const [mine, set] = useState<number>();
  useEffect(() => set(undefined), [v]);
  const end = () => mine !== undefined && mine !== v && on(mine);
  return <label className="fdr"><input type="range" min={0} max={100} value={mine ?? v} disabled={off} aria-label="Niveau" onChange={(e) => set(+e.target.value)} onPointerUp={end} onKeyUp={end} onBlur={end} /><small>{mine ?? v} %</small></label>;
}
function Lights({ w, s, can, set }: Part) {
  const [each, setEach] = useState(false);
  if (!w.lights) return null;
  const may = can('studio.lights');
  const at = s.lights || w.lights.on;
  const look = w.looks[at];
  return (
    <Box t="Lumières" r={w.lights.each && <button type="button" className={`btn sm${each ? ' pri' : ''}`} aria-pressed={each} onClick={() => setEach(!each)}><SlidersHorizontal size={13} />Projecteurs</button>}>
      {w.lights.error && <p className="warn pad">{w.lights.error}</p>}
      {w.lights.scenes.length ? <div className="mds wide2">{w.lights.scenes.map((x, i) => <button key={x.id} type="button" className={at === x.id ? 'on' : ''} aria-pressed={at === x.id} disabled={!may} onClick={() => void set({ lights: x.id, levels: {} })}><Mood i={i} />{x.name}</button>)}</div> : <p className="muted pad">Aucune ambiance réglée dans ce studio</p>}
      {each && w.lights.each && <div className="jl lps">{placedLamps(w.set).map((l, i) => <div key={l.id}><b>{lampName(w, i)}</b><Fader off={!may} v={s.levels[l.id] ?? look?.find((x) => x.fixture === l.id)?.level ?? 0} on={(n) => void set({ levels: { ...s.levels, [l.id]: n } })} /></div>)}</div>}
    </Box>
  );
}

/** Ce que montre chaque écran du plateau au repos. */
function Walls({ w, s, can, set }: Part) {
  if (!w.walls.length) return null;
  const back = s.jingles.find((j) => j.kind === 'back');
  return (
    <Box t="Écrans du plateau"><div className="jl scs">{w.walls.map((x) => {
      const black = w.set.set.screens.find((y) => y.id === x.id)?.back === 'black';
      const v = s.screens[x.id] ?? '';
      const at = v === 'black' || s.jingles.some((j) => j.id === v) ? v : '';
      return <div key={x.id}><i><Tv size={16} /></i><b>{x.name}{x.on && !x.on.rest && <small>{x.on.name}</small>}</b><span className="kd wide"><Dropdown disabled={!can('studio.jingles')} value={at} options={[{ value: '', label: black ? 'Noir' : (back?.name ?? 'Fond du studio') }, ...(black ? [] : [{ value: 'black', label: 'Noir' }]), ...s.jingles.filter((j) => j.video && !j.clip && (j.id !== back?.id || black)).map((j) => ({ value: j.id, label: j.name }))]} onChange={(k) => { const { [x.id]: _, ...l } = s.screens; void set({ screens: k ? { ...l, [x.id]: k } : l }); }} /></span></div>;
    })}</div></Box>
  );
}

function Records({ w, s, can, set }: Part) {
  const [decks, setDecks] = useState(false);
  const [copy, setCopy] = useState(false);
  const free = !w.roll;
  const may = can('studio.record') && free;
  const flip = (l: string[], x: string) => (l.includes(x) ? l.filter((y) => y !== x) : [...l, x]);
  const casts = w.outputs.filter((o) => o.cast);
  const to = w.servers.find((x) => x.id === s.copy.server)?.name ?? w.store?.name ?? 'Serveur Strata';
  return (
    <>
      <Box t="Enregistrer" r={may && (w.decks.length > 0 || s.record.includes('cams')) && <button type="button" className="btn sm" onClick={() => setDecks(true)}>Enregistreurs</button>}>
        <div className="chs">{RECORD.map(([k, l]) => { const no = k === 'vertical' && !w.setup.vertical; return <Chip key={k} on={s.record.includes(k)} off={!may || no} title={no ? 'Demande un profil H.264 dans le Core' : undefined} onClick={() => void set({ record: flip(s.record, k) })}>{l}</Chip>; })}</div>
        <div className="jl rws">
          <div><b>Privilégier le 9:16</b><fieldset disabled={!may}><Switch checked={s.tall} onChange={(tall) => void set({ tall })} /></fieldset></div>
          <div><b>Son de l’émission</b><span className="kd wide"><Dropdown disabled={!can('studio.people')} value={s.sound} options={[{ value: '', label: 'Micros mélangés' }, ...w.inputs.filter((i) => i.audio && i.kind !== 'return').map((i) => ({ value: i.id, label: i.name }))]} onChange={(sound) => void set({ sound })} /></span></div>
          <div><b>Copie sur {to}</b>{can('studio.files.send') && w.servers.length > 0 && <button type="button" className="btn sm" onClick={() => setCopy(true)}>Changer</button>}</div>
        </div>
      </Box>
      <Box t="Diffuser">{casts.length ? <div className="chs">{casts.map((o) => <Chip key={o.id} on={s.send.includes(o.id)} off={!can('studio.broadcast')} title={o.channel === 'clean' ? 'CLEAN' : undefined} onClick={() => void set({ send: flip(s.send, o.id) })}>{o.name}</Chip>)}</div> : <p className="muted pad">Aucune sortie réseau reliée au programme dans le Routage</p>}</Box>
      {decks && <DecksDialog w={w} s={s} set={set} onClose={() => setDecks(false)} />}
      {copy && <CopyDialog w={w} s={s} onClose={() => setCopy(false)} />}
    </>
  );
}

/* — À droite — */
function Ear({ w, p, can }: { w: State; p: Person; can: Props['can'] }) {
  const { solo } = useSolo();
  if (!p.mic || w.ears === false || !can('studio.listen')) return null;
  const on = solo === p.mic;
  return <button type="button" className={`ib${on ? ' hear' : ''}`} title={on ? 'Ne plus écouter' : 'Écouter'} aria-label={`Écouter ${first(p)}`} aria-pressed={on} onClick={() => listen(on ? null : p.mic)}>{on ? <Volume2 size={15} /> : <VolumeX size={15} />}</button>;
}

function Verify({ w, s }: { w: State; s: Show }) {
  const used = w.cams ?? [];
  const dark = used.filter((c) => !hasPicture(w, c));
  const mics = s.people.filter((p) => p.mic);
  const deaf = s.people.filter((p) => !p.mic || !w.inputs.find((i) => i.id === p.mic)?.audio);
  const gfx = w.inputs.find((i) => i.id === s.dress.input);
  const h = w.disk.hours;
  const n = (k: number, one: string) => `${k} ${one}${k > 1 ? 's' : ''}`;
  type Line = [string, string, boolean];
  const l: Line[] = [
    [n(used.length, 'caméra'), !used.length ? 'À relier dans le Routage' : dark.length ? `Pas d’image : ${dark.map((c) => named(w, c)).join(', ')}` : 'Prêtes', used.length > 0 && !dark.length],
    [n(mics.length, 'micro'), deaf.length ? `Sans micro : ${deaf.map(first).join(', ')}` : mics.length ? 'Prêts' : 'Personne à table', mics.length > 0 && !deaf.length],
    ...(w.mixer ? [[w.mixer.name || 'Mélangeur', w.mixer.online ? 'Répond' : w.mixer.error || 'Ne répond pas', w.mixer.online] as Line] : []),
    ...w.inputs.filter((i) => s.sources[i.id]).map((i): Line => [short(w, i), i.ok ? 'Prête' : 'Pas d’image', i.ok]),
    ...(w.lights ? [['Lumières', w.lights.error || 'Prêtes', !w.lights.error] as Line] : []),
    ...w.decks.filter((d) => d.kind !== 'mixer').map((d): Line => {
      const short1 = d.left !== null && d.left < 3600;
      return [d.name, !d.online ? d.error || 'Ne répond pas' : d.error || (short1 ? `${Math.floor(d.left! / 60)} min libres` : 'Prêt'), d.online && !d.error && !short1];
    }),
    ...(s.dress.on ? [['Habillage', gfx ? (gfx.ok ? 'Prêt' : 'Pas de signal') : 'Non relié', !!gfx?.ok] as Line] : []),
    ...w.outputs.filter((o) => !o.enabled && !o.cast).map((o): Line => [o.name, 'Sortie coupée', false]),
    ...(s.record.length ? [['Espace disque', w.disk.full ? 'Plein' : h === null ? '' : h < 1 ? 'Moins d’une heure' : `${Math.floor(h) >= 100 ? 'Plus de 100' : Math.floor(h)} h`, !w.disk.full && (h === null || h >= 3)] as Line] : []),
    ...(w.disk.busy ? [['Serveur', 'Très chargé', false] as Line] : []),
  ];
  return <section className="grow chk"><header>Vérification</header>{l.map(([a, b, ok]) => <div key={a} className={ok ? '' : 'ko'}>{ok ? <Check size={16} /> : <TriangleAlert size={16} />}<b>{a}</b><span title={b}>{b}</span></div>)}</section>;
}
function Test({ w, s, can }: { w: State; s: Show; can: Props['can'] }) {
  const l = s.people.filter((p) => p.mic || p.cam);
  const [at, setAt] = useState(0);
  const p = l[at % Math.max(1, l.length)];
  if (!p) return null;
  const on = w.air.voices ?? [];
  const other = !on.includes(p.id) && s.people.find((x) => on.includes(x.id) && (x.mic !== p.mic || x.channel !== p.channel));
  const cam = p.cam || (w.cams ?? []).find((c) => !s.people.some((x) => x.cam === c)) || '';
  return (
    <section>
      <header>Essai</header>
      <div className="tst"><Picture id={cam} ok={hasPicture(w, cam)} /></div>
      <div className="mic"><Face s={s} p={p} z={26} /><b>{first(p)}</b>{p.mic ? <Vu input={p.mic} channel={p.channel} /> : <small>Pas de micro</small>}<Ear w={w} p={p} can={can} /></div>
      <p className={`say${other ? ' warn' : on.includes(p.id) ? ' ok' : ''}`}>{on.includes(p.id) ? 'Bien entendu' : other ? `C’est le micro de ${first(other)} qui réagit` : '« Dites votre nom et votre fonction »'}</p>
      {l.length > 1 && <button type="button" className="btn full" onClick={() => setAt((at + 1) % l.length)}><Mic size={14} />Personne suivante</button>}
    </section>
  );
}
function Timer({ w, s }: { w: State; s: Show }) {
  const t = useNow();
  const r = w.roll!;
  const run = Math.max(0, t - (r.zero || r.at));
  const all = s.minutes * 60000;
  return <section className="tmr"><header><i />{r.live ? 'En direct' : 'Enregistrement'}</header><strong>{mmss(run)}</strong>{all > 0 && <><p className={all - run < 120000 ? 'warn' : ''}>{run > all ? `Dépassé de ${mmss(run - all)}` : `Reste ${mmss(all - run)}`}</p><span className="lvl"><i style={{ clipPath: `inset(0 ${Math.max(0, 100 - (run / all) * 100)}% 0 0)` }} /></span></>}</section>;
}
function Mics({ w, s, can }: { w: State; s: Show; can: Props['can'] }) {
  const on = w.air.voices ?? [];
  const l = s.people.filter((p) => p.mic);
  if (!l.length) return null;
  return <section className="mics"><header>Micros</header>{l.map((p) => <div key={p.id} className={`mic${on.includes(p.id) ? ' on' : ''}`}><Face s={s} p={p} z={26} /><b>{first(p)}</b><Vu input={p.mic} channel={p.channel} /><Ear w={w} p={p} can={can} /></div>)}</section>;
}
/** Chaque fichier de ce serveur, et chaque enregistreur attendu. */
function Recorders({ w, s }: { w: State; s: Show }) {
  const files = w.roll!.files.map((f) => ({ k: `f ${f.name}`, a: f.name, b: f.error || (f.lost ? `${f.lost} ${f.lost > 1 ? 'images manquantes' : 'image manquante'}` : 'Strata'), ok: f.ok && !f.lost }));
  const decks = flows(w, s).flatMap((f) => goesTo(w, s, f).filter((id) => decksFor(w, f).some((d) => d.id === id)).flatMap((id) => { const d = w.decks.find((x) => x.id === id); return d ? [{ k: `${f} ${id}`, a: flowName(w, f), b: d.online ? (d.recording === false ? `${d.name} n’enregistre pas` : d.name) : `${d.name} ne répond pas`, ok: d.online && d.recording !== false }] : []; }));
  const l = [...files, ...decks];
  const ok = l.every((x) => x.ok);
  return <section className="grow chk"><header>Enregistreurs{l.length > 0 && <em className={ok ? '' : 'warn'}>{ok ? 'Tout enregistre' : 'À vérifier'}</em>}</header>{l.map((x) => <div key={x.k} className={x.ok ? '' : 'ko'}>{x.ok ? <Check size={16} /> : <TriangleAlert size={16} />}<b>{x.a}</b><span title={x.b}>{x.b}</span></div>)}</section>;
}
const giveUp = async (s: Show | null) => (await confirmDialog({ title: 'Annuler la préparation ?', message: s?.quick ? 'Les réglages de cette émission sont perdus. Le studio reste allumé.' : 'L’émission se ferme et garde ses réglages. Le studio reste allumé.', confirm: 'Annuler la préparation', cancel: 'Continuer', danger: !!s?.quick })) && send('DELETE', '/api/guide/show');
function TurnOff({ w, can, airs }: Pick<Props, 'w' | 'can' | 'airs'>) {
  return can('studio.power') && w.power.mode === 'on' ? <button type="button" className="btn" disabled={!airs} onClick={() => void turnOff()}><Power size={15} />Éteindre le studio</button> : null;
}
function Foot({ w, can, airs, run }: Omit<Props, 'go'>) {
  const t = useNow();
  if (!can('studio.run')) return null;
  const c = w.guide.count;
  if (c && !(w.roll && c.at <= now())) return <footer><button type="button" className="btn lg end1" disabled={!airs} onClick={() => send('DELETE', '/api/guide/count')}>Départ dans {Math.max(0, Math.ceil((c.at - t) / 1000))} s, annuler</button></footer>;
  if (w.roll) return <footer><button type="button" className="btn lg end1" disabled={!airs} onClick={() => void run(false)}><Square size={14} fill="currentColor" />Terminer</button></footer>;
  const no = !airs ? 'Ce poste n’a pas la main sur l’antenne' : w.disk.full ? 'Le disque est plein' : !w.programme.format || !w.cams?.length ? 'Aucune caméra n’a d’image' : undefined;
  return <footer><button type="button" className="btn pri lg" disabled={!!no} title={no} onClick={() => void run(true)}><Play size={15} fill="currentColor" />Lancer le tournage</button><button type="button" className="btn" disabled={!airs} onClick={() => void giveUp(w.show)}>Annuler la préparation</button><TurnOff w={w} can={can} airs={airs} /></footer>;
}

export function Regie({ w, can, airs, run }: Props) {
  const s = w.show;
  const [fresh, setFresh] = useState(false);
  const shows = can('studio.shows') && !w.roll && !w.guide.count;
  const rename = async () => {
    const name = await promptDialog({ title: 'Renommer l’émission', label: 'Nom', value: s!.name, confirm: 'Renommer' });
    if (name?.trim()) send('PATCH', `/api/shows/${s!.id}`, { name });
  };
  const drop = async () => {
    if (await confirmDialog({ title: `Supprimer ${s!.name} ?`, message: 'Ses réglages sont perdus. Les enregistrements restent.', confirm: 'Supprimer', danger: true })) send('DELETE', `/api/shows/${s!.id}`);
  };
  const others = (e: React.MouseEvent) => {
    const l: MenuEntry[] = [...w.shows].sort((a, b) => b.last - a.last || a.name.localeCompare(b.name)).filter((x) => x.id !== s?.id).map((x) => ({ label: x.name, side: x.last ? day(x.last) : undefined, icon: <Clapperboard size={16} />, onClick: () => send('POST', `/api/shows/${x.id}/open`) }));
    if (l.length) l.push('sep');
    l.push({ label: 'Nouvelle émission', icon: <Plus size={16} />, onClick: () => setFresh(true) });
    if (s) l.push({ label: 'Renommer', icon: <Pencil size={16} />, onClick: () => void rename() });
    if (s && can('studio.shows.remove')) l.push({ label: 'Supprimer', icon: <Trash2 size={16} />, danger: true, onClick: () => void drop() });
    openContextMenu(e, l);
  };
  if (!s) return (
    <main className="none wide">
      <div><Clapperboard size={40} /><p>Aucune émission en préparation</p><div className="acts">{shows && w.shows.length > 0 && <button type="button" className="btn pri" onClick={others}>Choisir une émission<ChevronDown size={15} /></button>}{shows && !w.shows.length && <button type="button" className="btn pri" onClick={() => setFresh(true)}><Plus size={16} />Créer une émission</button>}<TurnOff w={w} can={can} airs={airs} /></div></div>
      {fresh && <ShowDialog w={w} onClose={() => setFresh(false)} />}
    </main>
  );
  const set: Set1 = (b) => api('PATCH', `/api/shows/${s.id}`, b).then(() => true, (e) => (report(e), false));
  const x: Part = { w, s, can, airs, set };
  const tests = s.people.find((p) => p.id === w.guide.who);
  const log = [...w.air.log].sort((a, b) => b.at - a.at);
  return (
    <>
      <main className="stm">
        <div className="hd2"><h1>{s.name}</h1><span className="muted">{minutes(s.minutes)}, {s.people.length} {s.people.length > 1 ? 'personnes' : 'personne'}</span>{tests && <span className="muted">Au contrôle : {(w.guide.page ? title(w.guide.page) : 'Essai').toLowerCase()}, {first(tests)}</span>}<span className="sp" />{can('studio.shows') && <button type="button" className="btn" disabled={!shows} onClick={others}>Autre émission<ChevronDown size={15} /></button>}</div>
        <div className="rg">
          <div className="lft">
            <div className="mon"><Picture id="pgm" big ok={w.programme.alive} />{s.tall && <span className="g916" />}</div>
            <Who {...x} />
            <Sources {...x} />
            <Box t="Dernières décisions" c="grow dec" r={<Dropdown<Pace> className="ddr" disabled={!can('studio.pace')} value={s.pace} options={PACE} onChange={(pace) => void set({ pace })} />}>{log.length ? <div className="log">{log.map((l) => <div key={l.at}><time>{hms(l.at)}</time><b>{named(w, l.cam)}</b><span>{l.why}{l.hand && ', demandé en régie'}</span></div>)}</div> : <p className="muted pad">Aucune pour le moment</p>}</Box>
          </div>
          <div className="colr"><Table {...x} />{w.ai.questions && <Questions {...x} />}<Medias {...x} /><Dressing {...x} /><Lights {...x} /><Walls {...x} /><Records {...x} /></div>
        </div>
      </main>
      <aside className="side st4">
        {w.roll ? <><Timer w={w} s={s} /><Mics w={w} s={s} can={can} /><Recorders w={w} s={s} /></> : <><Verify w={w} s={s} /><Test w={w} s={s} can={can} /></>}
        <Foot w={w} can={can} airs={airs} run={run} />
      </aside>
      {fresh && <ShowDialog w={w} onClose={() => setFresh(false)} />}
    </>
  );
}
