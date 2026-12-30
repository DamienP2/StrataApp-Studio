// Les fenêtres de la régie : une personne, une émission, l'habillage, les enregistreurs, la copie, un média à prendre.
import { useState } from 'react';
import { Dropdown, Modal, Segmented, Switch, confirmDialog } from '@strata/ui';
import { Check, Plus } from 'lucide-react';
import { api, report } from './api';
import { Browse, KIND, kinds, take, type Item } from './Media';
import { Vu } from './bits';
import { useElements } from './touch/dress';
import { HERE, decksFor, flipDeck, flowName, flows, goesTo } from './touch/kit';
import type { Dress, Element1, Kind, Person, Show, State } from './types';

export const Chip = ({ on, off, icon, title, onClick, children }: { on?: boolean; off?: boolean; icon?: React.ReactNode; title?: string; onClick: () => void; children: React.ReactNode }) => <button type="button" className={`chp${on ? ' on' : ''}`} aria-pressed={!!on} disabled={off} title={title} onClick={onClick}>{icon ?? (on ? <Check size={14} /> : <Plus size={14} />)}<span>{children}</span></button>;

export const NEW: Person = { id: '', name: '', role: '', host: false, remote: false, cam: '', mic: '', channel: 0, invite: '' };

/** La première place libre et le micro réglé pour elle dans le Core. */
export function seated(w: State, s: Show): Partial<Person> {
  const seat = Array.from({ length: w.seats }, (_, i) => i + 1).find((n) => !s.people.some((p) => p.seat === n));
  const m = seat ? w.mics[seat - 1] : null;
  return m ? { seat, mic: m.input, channel: m.channel } : {};
}

export function PersonDialog({ w, s, p, save, onClose }: { w: State; s: Show; p: Person; save: (l: Person[]) => Promise<boolean>; onClose: () => void }) {
  const [v, setV] = useState(p);
  const set = (b: Partial<Person>) => setV((x) => ({ ...x, ...b }));
  const cams = w.inputs.filter((i) => i.video && (i.id === v.cam || (v.remote ? i.kind === 'call' || i.kind === 'source' : i.kind === 'camera')));
  const mics = w.inputs.filter((i) => i.audio && i.kind !== 'return');
  const line = mics.find((i) => i.id === v.mic);
  const list = Array.from({ length: line?.first ? line.last - line.first + 1 : Math.max(8, line?.channels ?? 0) }, (_, i) => (line?.first || 1) + i);
  const voices = [...(line?.first ? [] : [{ value: '0', label: 'Toutes les voies' }]), ...list.map((n) => ({ value: String(n), label: `Voie ${n}` }))];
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
            <div className="fl"><span>Micro</span><div className={v.mic ? 'duo' : 'one'}><Dropdown value={v.mic} options={[{ value: '', label: 'Aucun' }, ...mics.map((i) => ({ value: i.id, label: i.name }))]} onChange={(mic) => set({ mic, channel: mics.find((i) => i.id === mic)?.first ?? 0 })} />{v.mic && <Dropdown value={String(v.channel)} options={voices} onChange={(c) => set({ channel: +c })} />}</div>{v.mic && <Vu input={v.mic} channel={v.channel} />}</div>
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

/** Ce que l'IA et la régie peuvent afficher : le nom de qui parle, les titres, le reste tel quel. */
export function DressDialog({ s, onClose }: { s: Show; onClose: () => void }) {
  const [v, setV] = useState<Dress>(s.dress);
  const [text, setText] = useState(s.dress.titles.join('\n'));
  const { items, error, wait } = useElements();
  const has = (e: Element1) => (e.kind === 'name' ? v.names && v.item === e.id : v.items.includes(e.id));
  const flip = (e: Element1) => {
    const on = has(e);
    setV(e.kind === 'name' ? { ...v, names: !on, item: e.id } : { ...v, items: on ? v.items.filter((x) => x !== e.id) : [...v.items, e.id], ...(e.kind === 'title' ? { title: on ? '' : e.id } : {}) });
  };
  const save = () => api('PATCH', `/api/shows/${s.id}`, { dress: { ...v, titles: text.split('\n').map((x) => x.trim()).filter(Boolean) } }).then(onClose, report);
  return (
    <Modal title="Éléments de l’habillage" onClose={onClose} onSubmit={save} footer={<><span className="sp" /><button type="button" className="btn" onClick={onClose}>Annuler</button><button type="button" className="btn pri" onClick={save}>Enregistrer</button></>}>
      <div className="mdl">
        {items.length ? items.map((e) => <Switch key={e.id} checked={has(e)} onChange={() => flip(e)} label={e.kind === 'name' ? `${e.name} : le nom et la fonction de chacun` : e.name} />) : <p className="muted">{wait ? 'Lecture de Graphics…' : error ? 'Graphics ne répond pas, ou n’est pas ouvert à votre groupe' : 'Aucun habillage dans les projets chargés'}</p>}
        {v.title && <div className="fl"><span>Titres, un par ligne</span><textarea className="inp" rows={4} value={text} onChange={(e) => setText(e.target.value)} /></div>}
      </div>
    </Modal>
  );
}

/** Où va chaque flux : un ou plusieurs enregistreurs, et les caméras à garder à part. */
export function DecksDialog({ w, s, set, onClose }: { w: State; s: Show; set: (b: Partial<Show>) => Promise<boolean>; onClose: () => void }) {
  const cams = s.record.includes('cams') ? (w.cams ?? []) : [];
  return (
    <Modal title="Enregistreurs" wide onClose={onClose} onSubmit={onClose} footer={<><span className="sp" /><button type="button" className="btn pri" onClick={onClose}>Fermer</button></>}>
      <div className="dkl">
        {[...flows(w, s).filter((f) => !cams.includes(f)), ...cams].map((f) => {
          const iso = cams.includes(f);
          const out = s.noiso.includes(f);
          const on = out ? [] : goesTo(w, s, f);
          return (
            <div key={f}>
              <b>{flowName(w, f)}</b>
              <div className="chs">{decksFor(w, f).map((k) => <Chip key={k.id} on={on.includes(k.id)} off={out || (f === 'pgm' && k.id === HERE)} title={f === 'pgm' && k.id === HERE ? 'L’émission montée reste toujours sur ce serveur' : undefined} onClick={() => { const b = flipDeck(w, s, f, k.id); if (b) void set(b); }}>{k.name}</Chip>)}</div>
              {iso && <Switch checked={!out} onChange={(v) => void set({ noiso: v ? s.noiso.filter((x) => x !== f) : [...s.noiso, f] })} label="" />}
            </div>
          );
        })}
      </div>
    </Modal>
  );
}

export function CopyDialog({ w, s, onClose }: { w: State; s: Show; onClose: () => void }) {
  const [v, setV] = useState(s.copy);
  const save = () => api('PATCH', `/api/shows/${s.id}`, { copy: v }).then(onClose, report);
  return (
    <Modal title="Copie automatique" onClose={onClose} onSubmit={save} footer={<><span className="sp" /><button type="button" className="btn" onClick={onClose}>Annuler</button><button type="button" className="btn pri" onClick={save}>Enregistrer</button></>}>
      <div className="mdl">
        <div className="fl"><span>Serveur</span><Dropdown value={v.server} options={[{ value: '', label: 'Aucun' }, ...w.servers.map((x) => ({ value: x.id, label: x.name }))]} onChange={(server) => setV({ ...v, server })} /></div>
        {v.server && <><div className="fl"><span>Dossier</span><input className="inp" value={v.dir} placeholder="À la racine" onChange={(e) => setV({ ...v, dir: e.target.value })} /></div></>}
        <p className="muted">À la fin du tournage, tout part ensemble : le programme, les caméras, les micros et le projet de montage, dans un dossier par émission et par jour.</p>
      </div>
    </Modal>
  );
}

/** Prendre des médias dans le MAM ou sur un serveur : ils se copient dans l'émission. */
export function PickDialog({ s, place, onClose }: { s: Show; place: 'mam' | 'files'; onClose: () => void }) {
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
