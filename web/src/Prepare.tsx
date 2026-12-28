// Préparer : qui est à table et avec quelle caméra, ce qui s'enregistre et se diffuse ; puis vérifier et lancer.
import { useEffect, useRef, useState } from 'react';
import { Dropdown, Modal, Segmented, Switch, confirmDialog, openContextMenu, promptDialog, type MenuEntry } from '@strata/ui';
import { ArrowDown, ArrowUp, Check, ChevronDown, Clapperboard, CloudUpload, Database, EllipsisVertical, Layers, Mic, Music, Pencil, Phone, Play, Plus, Server, Trash2, TriangleAlert, Tv, Users } from 'lucide-react';
import { api, here, report, upload } from './api';
import { Browse, KIND, kinds, take, type Item } from './Media';
import type { Props } from './App';
import { Box, Face, Mood, Picture, Vu, first, frames, hasPicture, named, short, short2 } from './bits';
import type { Dress, How, Jingle, Kind, Person, Show, State } from './types';
import { day } from './util';

const NEW: Person = { id: '', name: '', role: '', host: false, remote: false, cam: '', mic: '', channel: 0, invite: '' };

function PersonDialog({ w, s, p, save, onClose }: { w: State; s: Show; p: Person; save: (l: Person[]) => Promise<boolean>; onClose: () => void }) {
  const [v, setV] = useState(p);
  const set = (b: Partial<Person>) => setV((x) => ({ ...x, ...b }));
  const cams = w.inputs.filter((i) => i.video && (i.id === v.cam || (v.remote ? i.kind === 'call' || i.kind === 'source' : i.kind === 'camera')));
  const mics = w.inputs.filter((i) => i.audio && i.kind !== 'return');
  const src = v.remote ? w.inputs.find((i) => i.id === v.cam)?.name : '';
  const done = async () => {
    if (!v.name.trim()) return;
    const l = p.id ? s.people.map((x) => (x.id === p.id ? v : x)) : [...s.people, v];
    // Un seul mène l'émission.
    if (await save(v.host ? l.map((x) => (x === v ? x : { ...x, host: false })) : l)) onClose();
  };
  const drop = async () => {
    if (await confirmDialog({ title: `Retirer ${p.name} ?`, confirm: 'Retirer', danger: true }) && (await save(s.people.filter((x) => x.id !== p.id)))) onClose();
  };
  return (
    <Modal title={p.id ? p.name : v.remote ? 'Nouvel invité à distance' : 'Nouvelle personne'} onClose={onClose} onSubmit={() => void done()} footer={<>{p.id && <button type="button" className="btn red" onClick={() => void drop()}>Retirer</button>}<span className="sp" /><button type="button" className="btn" onClick={onClose}>Annuler</button><button type="button" className="btn pri" disabled={!v.name.trim()} onClick={() => void done()}>{p.id ? 'Enregistrer' : 'Ajouter'}</button></>}>
      <div className="mdl">
        <div className="fl"><span>Nom</span><input className="inp" autoFocus value={v.name} maxLength={60} onChange={(e) => set({ name: e.target.value })} /></div>
        <div className="fl"><span>Fonction</span><input className="inp" value={v.role} maxLength={80} placeholder="Animatrice, journaliste, invité…" onChange={(e) => set({ role: e.target.value })} /></div>
        {v.remote ? (
          <div className="fl"><span>Source</span><Dropdown value={v.cam} placeholder="Choisir une source" options={cams.filter((i) => i.audio).map((i) => ({ value: i.id, label: i.name }))} onChange={(cam) => set({ cam })} />{src && !v.name && <button type="button" className="btn sm" onClick={() => set({ name: src })}>Reprendre « {src} »</button>}</div>
        ) : (
          <>
            <div className="fl"><span>Caméra</span><Dropdown value={v.cam} options={[{ value: '', label: 'Aucune : vue sur le plan large' }, ...cams.map((i) => ({ value: i.id, label: i.name }))]} onChange={(cam) => set({ cam, frame: '', auto: false })} /></div>
            <div className="fl"><span>Micro</span><div className={v.mic ? 'duo' : 'one'}><Dropdown value={v.mic} options={[{ value: '', label: 'Aucun' }, ...mics.map((i) => ({ value: i.id, label: i.name }))]} onChange={(mic) => set({ mic, channel: 0 })} />{v.mic && <Dropdown value={String(v.channel)} options={['Tous les canaux', ...Array.from({ length: 8 }, (_, i) => `Canal ${i + 1}`)].map((label, i) => ({ value: String(i), label }))} onChange={(c) => set({ channel: +c })} />}</div>{v.mic && <Vu input={v.mic} channel={v.channel} />}</div>
          </>
        )}
        <Switch checked={v.host} onChange={(host) => set({ host })} label="Mène l’émission" />
      </div>
    </Modal>
  );
}

export function ShowDialog({ w, onClose }: { w: State; onClose: () => void }) {
  const [name, setName] = useState('');
  const [like, setLike] = useState(w.show?.id ?? '');
  const add = () => name.trim() && api('POST', '/api/shows', { name, like }).then(onClose, report);
  return (
    <Modal title="Nouvelle émission" onClose={onClose} onSubmit={add} footer={<><span className="sp" /><button type="button" className="btn" onClick={onClose}>Annuler</button><button type="button" className="btn pri" disabled={!name.trim()} onClick={add}>Créer</button></>}>
      <div className="mdl">
        <div className="fl"><span>Nom</span><input className="inp" autoFocus maxLength={60} value={name} onChange={(e) => setName(e.target.value)} /></div>
        {w.shows.length > 0 && <div className="fl"><span>Réglée comme</span><Dropdown value={like} options={[{ value: '', label: 'Aucune : tout à régler' }, ...w.shows.map((s) => ({ value: s.id, label: s.name }))]} onChange={setLike} /></div>}
      </div>
    </Modal>
  );
}

function DressDialog({ w, s, onClose }: { w: State; s: Show; onClose: () => void }) {
  const [v, setV] = useState<Dress>(s.dress);
  const [items, setItems] = useState<{ id: string; name: string }[] | null>(null);
  const [error, setError] = useState('');
  useEffect(() => void api<{ items: { id: string; name: string }[]; error?: string }>('GET', '/api/dress').then((r) => (setItems(r.items), setError(r.error ?? '')), (e) => (setItems([]), setError(String(e.message)))), []);
  const save = () => api('PATCH', `/api/shows/${s.id}`, { dress: { ...v, on: !!v.input && (v.on || !s.dress.input), names: v.names && !!v.item } }).then(onClose, report);
  const src = w.inputs.filter((i) => i.app === 'graphics');
  return (
    <Modal title="Habillage" onClose={onClose} onSubmit={save} footer={<><span className="sp" /><button type="button" className="btn" onClick={onClose}>Annuler</button><button type="button" className="btn pri" onClick={save}>Enregistrer</button></>}>
      <div className="mdl">
        <div className="fl"><span>Image de Graphics</span>{src.length ? <Dropdown value={v.input} options={[{ value: '', label: 'Aucune' }, ...src.map((i) => ({ value: i.id, label: i.name }))]} onChange={(input) => setV({ ...v, input })} /> : <span className="muted">À relier à Studio dans le Routage</span>}</div>
        <div className="fl"><span>Bandeau des noms</span>{items === null ? <span className="muted">Lecture de Graphics…</span> : items.length ? <Dropdown value={v.item} options={[{ value: '', label: 'Aucun' }, ...items.map((i) => ({ value: i.id, label: i.name }))]} onChange={(item) => setV({ ...v, item, names: !!item })} /> : <span className="muted">{error ? 'Graphics ne répond pas, ou n’est pas ouvert à votre groupe' : 'Aucun habillage avec un texte dans les projets chargés'}</span>}</div>
      </div>
    </Modal>
  );
}

function CopyDialog({ w, s, onClose }: { w: State; s: Show; onClose: () => void }) {
  const [v, setV] = useState(s.copy);
  const save = () => api('PATCH', `/api/shows/${s.id}`, { copy: v }).then(onClose, report);
  return (
    <Modal title="Copie automatique" onClose={onClose} onSubmit={save} footer={<><span className="sp" /><button type="button" className="btn" onClick={onClose}>Annuler</button><button type="button" className="btn pri" onClick={save}>Enregistrer</button></>}>
      <div className="mdl">
        <div className="fl"><span>Serveur</span><Dropdown value={v.server} options={[{ value: '', label: 'Aucun' }, ...w.servers.map((x) => ({ value: x.id, label: x.name }))]} onChange={(server) => setV({ ...v, server })} /></div>
        {v.server && <><div className="fl"><span>Dossier</span><input className="inp" value={v.dir} placeholder="À la racine" onChange={(e) => setV({ ...v, dir: e.target.value })} /></div>
          <Switch checked={v.all} onChange={(all) => setV({ ...v, all })} label="Copier aussi chaque caméra et chaque micro" /></>}
        <p className="muted">Quand l’émission est validée : l’émission montée et ses extraits.</p>
      </div>
    </Modal>
  );
}

const Chip = ({ on, off, icon, title, onClick, children }: { on?: boolean; off?: boolean; icon?: React.ReactNode; title?: string; onClick: () => void; children: React.ReactNode }) => <button type="button" className={`chp${on ? ' on' : ''}`} aria-pressed={!!on} disabled={off} title={title} onClick={onClick}>{icon ?? (on ? <Check size={14} /> : <Plus size={14} />)}<span>{children}</span></button>;

const RECORD = [['pgm', 'PGM'], ['mp3', 'MP3'], ['clean', 'CLEAN'], ['cams', 'Chaque caméra'], ['mics', 'Chaque micro'], ['vertical', 'Version 9:16']] as const;

type Often = 'often' | 'rare' | 'never';
const OFTEN: { value: Often; label: string }[] = [{ value: 'often', label: 'Souvent' }, { value: 'rare', label: 'Parfois' }, { value: 'never', label: 'Jamais' }];

/** Prendre des médias dans le MAM ou sur un serveur : ils se copient dans l'émission. */
function PickDialog({ s, place, onClose }: { s: Show; place: 'mam' | 'files'; onClose: () => void }) {
  const [on, setOn] = useState<Item | null>(null);
  const [kind, setKind] = useState<Kind>('in');
  const [busy, setBusy] = useState(false);
  const go = async () => {
    if (!on || busy) return;
    setBusy(true);
    await take(s, on, kind).then(onClose, report);
    setBusy(false);
  };
  return (
    <Modal title={place === 'mam' ? 'Prendre dans le MAM' : 'Prendre sur un serveur'} wide onClose={onClose} onSubmit={() => void go()} footer={<>{on && !on.still && <Segmented<Kind> value={kind} onChange={setKind} options={kinds(on).map((k) => ({ value: k, label: KIND[k].name }))} />}<span className="sp" /><button type="button" className="btn" onClick={onClose}>Annuler</button><button type="button" className="btn pri" disabled={!on || busy} onClick={() => void go()}>{busy ? 'Copie en cours' : 'Ajouter'}</button></>}>
      <div className="mpk"><Browse s={s} places={[place]} on={on?.id ?? ''} pick={(i) => (setOn(i), setKind(i.kind))} /></div>
    </Modal>
  );
}

/** Les médias de l'émission, leur genre, et ce que montrent les écrans du plateau au repos. */
function Medias({ w, s, may, set }: { w: State; s: Show; may: boolean; set: (b: Partial<Show>) => Promise<boolean> }) {
  const [busy, setBusy] = useState<number | null>(null);
  const [from, setFrom] = useState<'mam' | 'files' | ''>('');
  const pick = useRef<HTMLInputElement>(null);
  const send = async (l: File[]) => {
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
  const back = s.jingles.find((j) => j.kind === 'back');
  const rest = (black: boolean) => (black ? 'Noir' : back ? `Fond : ${back.name}` : 'Noir, sans fond');
  return (
    <>
      <Box t="Médias" r={may && <button type="button" className="btn sm" disabled={busy !== null} onClick={add}>{busy === null ? <><Plus size={13} />Média</> : busy < 100 ? `Envoi ${busy} %` : 'Lecture…'}</button>}>
        <input ref={pick} type="file" accept="video/*,audio/*,image/*,.mxf" multiple hidden onChange={(e) => (void send([...(e.target.files ?? [])]), (e.target.value = ''))} />
        {s.jingles.length ? <div className="jl">{s.jingles.map((j, i) => <div key={j.id}><span className="th">{j.video ? <img src={here(`/api/media/${j.id}/thumb`)} alt="" loading="lazy" /> : <Music size={16} />}</span><b title={j.name}>{j.name}</b><small>{j.still ? '' : short2(j.ms)}</small><span className="kd" title={KIND[j.kind].does}>{j.still || !may ? KIND[j.kind].name : <Dropdown<Kind> value={j.kind} options={kinds(j).map((k) => ({ value: k, label: KIND[k].name }))} onChange={(kind) => put(j.id, { kind })} />}</span>{may && <button type="button" className="ib" title="Plus" aria-label={`Plus, ${j.name}`} onClick={more(j, i)}><EllipsisVertical size={15} /></button>}</div>)}</div> : <p className="muted pad">Aucun</p>}
      </Box>
      {w.set.set.screens.length > 0 && <Box t="Écrans du plateau" r={<small>Au repos</small>}><div className="jl scs">{w.set.set.screens.map((x) => {
        const v = s.screens[x.id];
        const now1 = v === 'black' || s.jingles.some((j) => j.id === v) ? v : '';
        return <div key={x.id}><i><Tv size={16} /></i><b>{x.name}</b><span className="kd wide">{may ? <Dropdown value={now1} options={[{ value: '', label: rest(x.back === 'black') }, ...(x.back === 'black' ? [] : [{ value: 'black', label: 'Noir' }]), ...s.jingles.filter((j) => j.video && (j.id !== back?.id || x.back === 'black')).map((j) => ({ value: j.id, label: j.name }))]} onChange={(k) => { const l = { ...s.screens }; if (k) l[x.id] = k; else delete l[x.id]; void set({ screens: l }); }} /> : now1 === 'black' ? 'Noir' : (s.jingles.find((j) => j.id === now1)?.name ?? rest(x.back === 'black'))}</span></div>;
      })}</div></Box>}
      {from && <PickDialog s={s} place={from} onClose={() => setFrom('')} />}
    </>
  );
}

function Test({ w, s }: { w: State; s: Show }) {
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
      <div className="scr2 sm4"><Picture id={cam} ok={hasPicture(w, cam)} /></div>
      <div className="mic"><Face s={s} p={p} z={26} /><b>{first(p)}</b>{p.mic ? <Vu input={p.mic} channel={p.channel} /> : <small>Pas de micro</small>}</div>
      <p className={`say${other ? ' warn' : on.includes(p.id) ? ' ok' : ''}`}>{on.includes(p.id) ? 'Bien entendu' : other ? `C’est le micro de ${first(other)} qui réagit` : '« Dites votre nom et votre fonction »'}</p>
      {l.length > 1 && <button type="button" className="btn full" onClick={() => setAt((at + 1) % l.length)}><Mic size={14} />Personne suivante</button>}
    </section>
  );
}

export function Prepare({ w, can, airs, run }: Props) {
  const s = w.show;
  const [person, setPerson] = useState<Person | null>(null);
  const [fresh, setFresh] = useState(false);
  const [dress, setDress] = useState(false);
  const [copy, setCopy] = useState(false);
  const free = !w.roll;
  const shows = can('studio.shows') && free;
  const rename = async () => {
    const name = await promptDialog({ title: 'Renommer l’émission', label: 'Nom', value: s!.name, confirm: 'Renommer' });
    if (name?.trim()) api('PATCH', `/api/shows/${s!.id}`, { name }).catch(report);
  };
  const drop = async () => {
    if (await confirmDialog({ title: `Supprimer ${s!.name} ?`, message: 'Ses réglages sont perdus. Les enregistrements restent.', confirm: 'Supprimer', danger: true })) api('DELETE', `/api/shows/${s!.id}`).catch(report);
  };
  const others = (e: React.MouseEvent) => {
    const l: MenuEntry[] = [...w.shows].sort((a, b) => b.last - a.last || a.name.localeCompare(b.name)).filter((x) => x.id !== s?.id).map((x) => ({ label: x.name, side: x.last ? day(x.last) : undefined, icon: <Clapperboard size={16} />, onClick: () => void api('POST', `/api/shows/${x.id}/open`).catch(report) }));
    if (l.length) l.push('sep');
    l.push({ label: 'Nouvelle émission', icon: <Plus size={16} />, onClick: () => setFresh(true) }, { label: 'Renommer', icon: <Pencil size={16} />, onClick: () => void rename() });
    if (can('studio.shows.remove')) l.push({ label: 'Supprimer', icon: <Trash2 size={16} />, danger: true, onClick: () => void drop() });
    openContextMenu(e, l);
  };
  if (!s) return (
    <main className="none wide">
      <div><Clapperboard size={40} /><p>Aucune émission</p>{shows && <button type="button" className="btn pri" onClick={() => setFresh(true)}><Plus size={16} />Créer une émission</button>}</div>
      {fresh && <ShowDialog w={w} onClose={() => setFresh(false)} />}
    </main>
  );
  const set = (b: Partial<Show>) => api('PATCH', `/api/shows/${s.id}`, b).then(() => true, (e) => (report(e), false));
  const flip = (l: string[], x: string) => (l.includes(x) ? l.filter((y) => y !== x) : [...l, x]);
  const place = can('studio.people');
  const more = w.inputs.filter((i) => i.kind === 'source' && i.video && !s.people.some((p) => p.cam === i.id));
  const add = (e: React.MouseEvent) => openContextMenu(e, [{ label: 'Au plateau', icon: <Users size={16} />, onClick: () => setPerson(NEW) }, { label: 'À distance', icon: <Phone size={16} />, onClick: () => setPerson({ ...NEW, remote: true }) }]);
  const often = (cam: string, v: Often) => void set({ off: v === 'never' ? [...s.off.filter((x) => x !== cam), cam] : s.off.filter((x) => x !== cam), rare: v === 'rare' ? [...s.rare.filter((x) => x !== cam), cam] : s.rare.filter((x) => x !== cam) });
  // Un canal de Call sans invité n'est pas une caméra.
  const cams = w.inputs.filter((i) => i.video && (i.kind === 'camera' || s.people.some((p) => p.cam === i.id)));
  const used = w.cams ?? [];
  const dark = used.filter((c) => !hasPicture(w, c));
  const mics = s.people.filter((p) => p.mic);
  const deaf = s.people.filter((p) => !p.mic || !w.inputs.find((i) => i.id === p.mic)?.audio);
  const gfx = w.inputs.find((i) => i.id === s.dress.input);
  const casts = w.outputs.filter((o) => o.cast);
  const h = w.disk.hours;
  const n = (k: number, one: string) => `${k} ${one}${k > 1 ? 's' : ''}`;
  const checks: [string, string, boolean][] = [
    [n(used.length, 'caméra'), !used.length ? 'À relier dans le Routage' : dark.length ? `Pas d’image : ${dark.map((c) => named(w, c)).join(', ')}` : 'Prêtes', used.length > 0 && !dark.length],
    [n(mics.length, 'micro'), deaf.length ? `Sans micro : ${deaf.map(first).join(', ')}` : mics.length ? 'Prêts' : 'Personne à table', mics.length > 0 && !deaf.length],
    ...(w.mixer ? [[w.mixer.name || 'Mélangeur', w.mixer.online ? 'Répond' : w.mixer.error || 'Ne répond pas', w.mixer.online] as [string, string, boolean]] : []),
    ...more.filter((i) => s.sources[i.id]).map((i) => [short(w, i), i.ok ? 'Prête' : 'Pas d’image', i.ok] as [string, string, boolean]),
    ...(w.lights ? [['Lumières', w.lights.error || 'Prêtes', !w.lights.error] as [string, string, boolean]] : []),
    ...w.decks.map((d) => [d.name, d.online ? d.error || 'Répond' : d.error || 'Ne répond pas', d.online && !d.error] as [string, string, boolean]),
    ...(s.dress.on ? [['Habillage', gfx ? (gfx.ok ? 'Prêt' : 'Pas de signal') : 'Non relié', !!gfx?.ok] as [string, string, boolean]] : []),
    ...w.outputs.filter((o) => !o.enabled && !o.cast).map((o) => [o.name, 'Sortie coupée', false] as [string, string, boolean]),
    ...(s.record.length ? [['Espace disque', w.disk.full ? 'Plein' : h === null ? '' : h < 1 ? 'Moins d’une heure' : `${Math.floor(h) >= 100 ? 'Plus de 100' : Math.floor(h)} h`, !w.disk.full && (h === null || h >= 3)] as [string, string, boolean]] : []),
    ...(w.disk.busy ? [['Serveur', 'Très chargé', false] as [string, string, boolean]] : []),
  ];
  return (
    <>
      <main className="stm pre">
        <div className="hd2"><h1>{s.name}</h1>{s.last > 0 && <span className="muted">Dernier tournage {day(s.last)}</span>}<span className="sp" />{shows && <button type="button" className="btn" onClick={others}>Autre émission<ChevronDown size={14} /></button>}</div>
        <div className="pg pr2">
          <div className="colr">
            <Box t="Autour de la table" r={place && <button type="button" className="btn sm" onClick={add}><Plus size={13} />Personne</button>}>
              {s.people.length ? <div className="tb4">{s.people.map((p) => <button key={p.id} type="button" disabled={!place} onClick={() => setPerson(p)}><Face s={s} p={p} z={46} /><b>{p.name}</b><small>{p.remote ? ['À distance', named(w, p.cam)].filter(Boolean).join(', ') : named(w, p.cam) || 'Plan large'}</small></button>)}</div> : <p className="muted pad">Personne</p>}
            </Box>
            <Box t="Caméras" r={<small>{s.sound ? `Son : ${named(w, s.sound)}` : 'Son : micros mélangés'}{place && <button type="button" className="ib" title="Choisir le son de l’émission" aria-label="Choisir le son de l’émission" onClick={(e) => openContextMenu(e, [{ label: 'Micros mélangés', disabled: !s.sound, onClick: () => void set({ sound: '' }) }, 'sep', ...w.inputs.filter((i) => i.audio && i.kind !== 'return').map((i) => ({ label: i.name, disabled: i.id === s.sound, onClick: () => void set({ sound: i.id }) }))])}><ChevronDown size={14} /></button>}</small>}>
              {cams.length ? <div className="frq">{cams.map((i) => <div key={i.id}><span className="th"><Picture id={i.id} ok={i.ok} /></span><span><b>{short(w, i)}</b><small>{frames(s, i.id)}</small></span><fieldset disabled={!place}><Segmented<Often> value={s.off.includes(i.id) ? 'never' : s.rare.includes(i.id) ? 'rare' : 'often'} onChange={(v) => often(i.id, v)} options={OFTEN} /></fieldset></div>)}</div> : <p className="muted pad">À relier à Studio dans le Routage</p>}
            </Box>
            {more.length > 0 && <Box t="Autres sources"><div className="frq">{more.map((i) => <div key={i.id}><span className="th"><Picture id={i.id} ok={i.ok} /></span><span><b>{short(w, i)}</b><small>{!s.sources[i.id] ? 'Pas dans l’émission' : i.ok ? 'Dans l’émission' : 'Pas d’image'}</small></span><fieldset disabled={!place}><Segmented<How | ''> value={s.sources[i.id] ?? ''} onChange={(how) => { const { [i.id]: _, ...l } = s.sources; void set({ sources: how ? { ...l, [i.id]: how } : l }); }} options={[{ value: '', label: 'Sans' }, { value: 'full', label: 'En grand' }, { value: 'side', label: 'À côté' }]} /></fieldset></div>)}</div></Box>}
          </div>
          <div className="colr">
            <Medias w={w} s={s} may={can('studio.jingles')} set={set} />
            {w.lights && <Box t="Lumières">{w.lights.scenes.length ? <div className="mds wide2">{w.lights.scenes.map((x, i) => <button key={x.id} type="button" className={s.lights === x.id ? 'on' : ''} aria-pressed={s.lights === x.id} disabled={!place} onClick={() => void set({ lights: s.lights === x.id ? '' : x.id })}><Mood i={i} />{x.name}</button>)}</div> : <p className="muted pad">Aucune ambiance réglée dans ce studio</p>}</Box>}
            <Box t="Enregistrer"><div className="chs">{RECORD.map(([k, l]) => <Chip key={k} on={s.record.includes(k)} off={!can('studio.record') || !free || (k === 'vertical' && !w.setup.vertical)} title={k === 'vertical' && !w.setup.vertical ? 'Demande un profil H.264 dans le Core' : undefined} onClick={() => void set({ record: flip(s.record, k) })}>{l}</Chip>)}</div>{s.record.includes('cams') && s.record.includes('mics') && <p className="muted pad">Chaque caméra et chaque micro : le projet de montage Premiere et DaVinci est complet.</p>}</Box>
            <Box t="Diffuser">{casts.length ? <div className="chs">{casts.map((o) => <Chip key={o.id} on={s.send.includes(o.id)} off={!can('studio.broadcast')} title={o.channel === 'clean' ? 'CLEAN' : undefined} onClick={() => void set({ send: flip(s.send, o.id) })}>{o.name}</Chip>)}</div> : <p className="muted pad">Aucune sortie réseau reliée au programme dans le Routage</p>}</Box>
            {can('studio.files.send') && w.servers.length > 0 && <Box t="Copie automatique"><div className="chs"><Chip on={!!s.copy.server} icon={<Server size={14} />} onClick={() => setCopy(true)}>{w.servers.find((x) => x.id === s.copy.server)?.name ?? 'Choisir un serveur'}</Chip></div></Box>}
            <Box t="Habillage"><div className="chs">
              <Chip on={s.dress.on && !!gfx} off={!can('studio.dress')} icon={<Layers size={14} />} onClick={() => (gfx ? void set({ dress: { ...s.dress, on: !s.dress.on } }) : setDress(true))}>{gfx?.name ?? 'Choisir un habillage'}</Chip>
              {gfx && s.dress.on && <Chip on={s.dress.names} off={!can('studio.dress')} onClick={() => (s.dress.item ? void set({ dress: { ...s.dress, names: !s.dress.names } }) : setDress(true))}>Noms automatiques</Chip>}
              {gfx && can('studio.dress') && <button type="button" className="ib" title="Régler l’habillage" aria-label="Régler l’habillage" onClick={() => setDress(true)}><Pencil size={15} /></button>}
            </div></Box>
          </div>
        </div>
      </main>
      <aside className="side st4">
        <section className="grow"><header>Vérification</header><div className="chk">{checks.map(([a, b, ok]) => <div key={a} className={ok ? '' : 'ko'}>{ok ? <Check size={16} /> : <TriangleAlert size={16} />}<b>{a}</b><span title={b}>{b}</span></div>)}</div></section>
        <Test w={w} s={s} />
        {can('studio.run') && free && <footer><button type="button" className="btn pri lg" disabled={!airs || !w.programme.format} title={airs ? undefined : 'Ce poste n’a pas la main sur l’antenne'} onClick={() => void run(true)}><Play size={16} fill="currentColor" />Lancer le tournage</button></footer>}
      </aside>
      {person && <PersonDialog key={person.id} w={w} s={s} p={person} save={(people) => set({ people })} onClose={() => setPerson(null)} />}
      {fresh && <ShowDialog w={w} onClose={() => setFresh(false)} />}
      {copy && <CopyDialog w={w} s={s} onClose={() => setCopy(false)} />}
      {dress && <DressDialog w={w} s={s} onClose={() => setDress(false)} />}
    </>
  );
}
