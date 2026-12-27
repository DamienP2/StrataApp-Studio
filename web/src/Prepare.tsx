// Préparer : qui est à table et avec quelle caméra, ce qui s'enregistre et se diffuse ; puis vérifier et lancer.
import { useEffect, useState } from 'react';
import { Dropdown, Modal, Switch, confirmDialog, openContextMenu, promptDialog, type MenuEntry } from '@strata/ui';
import { Check, ChevronDown, Clapperboard, Layers, Mic, Pencil, Play, Plus, Server, Trash2, TriangleAlert } from 'lucide-react';
import { api, report } from './api';
import type { Props } from './App';
import { Box, Face, Picture, Vu, first, frames, hasPicture, named, short } from './bits';
import type { Dress, Person, Show, State } from './types';
import { day } from './util';

const NEW: Person = { id: '', name: '', role: '', host: false, remote: false, cam: '', mic: '', channel: 0, invite: '' };

function PersonDialog({ w, s, p, save, onClose }: { w: State; s: Show; p: Person; save: (l: Person[]) => Promise<boolean>; onClose: () => void }) {
  const [v, setV] = useState(p);
  const set = (b: Partial<Person>) => setV((x) => ({ ...x, ...b }));
  const cams = w.inputs.filter((i) => i.video && i.app !== 'graphics');
  const mics = w.inputs.filter((i) => i.audio);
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
            <div className="fl"><span>Caméra</span><Dropdown value={v.cam} options={[{ value: '', label: 'Aucune : vue sur le plan large' }, ...cams.map((i) => ({ value: i.id, label: i.name }))]} onChange={(cam) => set({ cam })} /></div>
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
        <div className="fl"><span>Bandeau des noms</span>{items === null ? <span className="muted">Lecture de Graphics…</span> : items.length ? <Dropdown value={v.item} options={[{ value: '', label: 'Aucun' }, ...items.map((i) => ({ value: i.id, label: i.name }))]} onChange={(item) => setV({ ...v, item, names: !!item })} /> : <span className="muted">{error ? 'Graphics ne répond pas, ou n’est pas ouvert à ton groupe' : 'Aucun habillage avec un texte dans les projets chargés'}</span>}</div>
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

const RECORD = [['pgm', 'Émission finie'], ['clean', 'Sans habillage'], ['cams', 'Chaque caméra'], ['mics', 'Chaque micro'], ['vertical', 'Version 9:16']] as const;

/** Les places autour de la table : la première en haut. */
const seat = (i: number, n: number) => {
  const a = -Math.PI / 2 + (i / n) * 2 * Math.PI;
  return { left: `${50 + 35 * Math.cos(a)}%`, top: `${50 + 36 * Math.sin(a)}%` };
};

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
  const [table, away] = [s.people.filter((p) => !p.remote), s.people.filter((p) => p.remote)];
  const place = can('studio.people');
  const seats = table.length + (place ? 1 : 0);
  const cams = w.inputs.filter((i) => i.video && i.app !== 'graphics');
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
    ...(s.dress.on ? [['Habillage', gfx ? (gfx.ok ? 'Prêt' : 'Pas de signal') : 'Non relié', !!gfx?.ok] as [string, string, boolean]] : []),
    ...w.outputs.filter((o) => !o.enabled && !o.cast).map((o) => [o.name, 'Sortie coupée', false] as [string, string, boolean]),
    ...(s.record.length ? [['Espace disque', w.disk.full ? 'Plein' : h === null ? '' : h < 1 ? 'Moins d’une heure' : `${Math.floor(h) >= 100 ? 'Plus de 100' : Math.floor(h)} h`, !w.disk.full && (h === null || h >= 3)] as [string, string, boolean]] : []),
    ...(w.disk.busy ? [['Serveur', 'Très chargé', false] as [string, string, boolean]] : []),
  ];
  return (
    <>
      <main className="stm pre">
        <div className="hd2"><h1>{s.name}</h1>{s.last > 0 && <span className="muted">Dernier tournage {day(s.last)}</span>}<span className="sp" />{shows && <button type="button" className="btn" onClick={others}>Autre émission<ChevronDown size={14} /></button>}</div>
        <div className="pg">
          <Box t="Autour de la table" c="tbl" r={place && <button type="button" className="btn sm" onClick={() => setPerson(NEW)}><Plus size={13} />Personne</button>}>
            <div className="round">
              <div className="disc" />
              {table.map((p, i) => <button key={p.id} type="button" className="seat" style={seat(i, seats)} disabled={!place} onClick={() => setPerson(p)}><Face s={s} p={p} z={58} /><b>{p.name}</b><small>{[p.role, named(w, p.cam)].filter(Boolean).join(' · ') || 'Plan large'}</small></button>)}
              {place && <button type="button" className="seat free2" style={seat(table.length, seats)} onClick={() => setPerson(NEW)}><span><Plus size={20} /></span><small>Place libre</small></button>}
            </div>
          </Box>
          <div className="colr">
            <Box t="Caméras" r={<small>{s.sound ? `Son : ${named(w, s.sound)}` : 'Son : micros mélangés'}{place && <button type="button" className="ib" title="Choisir le son de l’émission" aria-label="Choisir le son de l’émission" onClick={(e) => openContextMenu(e, [{ label: 'Micros mélangés', disabled: !s.sound, onClick: () => void set({ sound: '' }) }, 'sep', ...w.inputs.filter((i) => i.audio).map((i) => ({ label: i.name, disabled: i.id === s.sound, onClick: () => void set({ sound: i.id }) }))])}><ChevronDown size={14} /></button>}</small>}>
              <div className="chs">{cams.map((i) => <Chip key={i.id} on={!s.off.includes(i.id)} off={!place} title={s.off.includes(i.id) ? 'Écartée de la réalisation' : i.ok ? undefined : 'Pas d’image'} icon={s.off.includes(i.id) ? undefined : i.ok ? <Check size={14} /> : <TriangleAlert size={14} className="warn" />} onClick={() => void set({ off: flip(s.off, i.id) })}>{short(w, i)}<em>{s.off.includes(i.id) ? '' : frames(s, i.id)}</em></Chip>)}{!cams.length && <p className="muted">À relier à Studio dans le Routage</p>}</div>
            </Box>
            <Box t="À distance" r={place && <button type="button" className="btn sm" onClick={() => setPerson({ ...NEW, remote: true })}><Plus size={13} />Invité</button>}>
              {away.map((p) => <button key={p.id} type="button" className="rem" disabled={!place} onClick={() => setPerson(p)}><Face s={s} p={p} z={38} /><span><b>{p.name}</b><small>{named(w, p.cam) || 'Source à choisir'}</small></span>{hasPicture(w, p.cam) ? <span className="pil ok">En ligne</span> : <span className="pil">Pas d’image</span>}</button>)}
              {!away.length && <p className="muted pad">Personne</p>}
            </Box>
            <Box t="Enregistrer"><div className="chs">{RECORD.map(([k, l]) => <Chip key={k} on={s.record.includes(k)} off={!can('studio.record') || !free || (k === 'vertical' && !w.setup.vertical)} title={k === 'vertical' && !w.setup.vertical ? 'Demande un profil H.264 dans le Core' : undefined} onClick={() => void set({ record: flip(s.record, k) })}>{l}</Chip>)}</div></Box>
            <Box t="Diffuser">{casts.length ? <div className="chs">{casts.map((o) => <Chip key={o.id} on={s.send.includes(o.id)} off={!can('studio.broadcast')} title={o.channel === 'clean' ? 'Sans habillage' : undefined} onClick={() => void set({ send: flip(s.send, o.id) })}>{o.name}</Chip>)}</div> : <p className="muted pad">Aucune sortie réseau reliée au programme dans le Routage</p>}</Box>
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
