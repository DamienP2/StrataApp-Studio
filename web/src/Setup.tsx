// Les réglages : les profils d'encodage du Core, l'image d'attente, l'écran de contrôle.
import { useEffect, useRef, useState } from 'react';
import { Dropdown, Modal, confirmDialog, toast } from '@strata/ui';
import { Copy, ExternalLink, ImagePlus, RefreshCw, Trash2 } from 'lucide-react';
import { api, here, report } from './api';
import type { State } from './types';

export function Setup({ w, onClose }: { w: State; onClose: () => void }) {
  const [video, setVideo] = useState(w.setup.video ?? '');
  const [audio, setAudio] = useState(w.setup.audio ?? '');
  const [scr, setScr] = useState<{ path: string; still: boolean } | null>(null);
  const [turn, setTurn] = useState(0);
  const pick = useRef<HTMLInputElement>(null);
  const read = () => api<{ path: string; still: boolean }>('GET', '/api/screen').then(setScr, report);
  useEffect(() => void read(), []);
  const url = scr ? location.origin + scr.path : '';
  const put = async (f?: Blob) => {
    try {
      const r = await fetch(here('/api/still'), f ? { method: 'PUT', body: f, headers: { 'Content-Type': f.type } } : { method: 'DELETE' });
      if (!r.ok) throw new Error((await r.text()) || String(r.status));
      setTurn((n) => n + 1);
      await read();
    } catch (e) {
      report(e);
    }
  };
  const fresh = async () => {
    if (await confirmDialog({ title: 'Changer l’adresse ?', message: 'L’écran de contrôle s’arrête : il faudra y ouvrir la nouvelle adresse.', confirm: 'Changer', danger: true })) api<{ path: string; still: boolean }>('POST', '/api/screen').then(setScr, report);
  };
  const save = () => api('PATCH', '/api/setup', { video, audio }).then(onClose, report);
  return (
    <Modal title="Réglages" onClose={onClose} onSubmit={save} footer={<><span className="sp" /><button type="button" className="btn" onClick={onClose}>Annuler</button><button type="button" className="btn pri" disabled={!!w.roll} title={w.roll ? 'Impossible pendant le tournage' : undefined} onClick={save}>Enregistrer</button></>}>
      <div className="mdl">
        <div className="fl"><span>Profil des vidéos</span><Dropdown value={video} options={w.setup.videos.map((p) => ({ value: p.id, label: p.name, sub: p.summary }))} onChange={setVideo} /></div>
        <div className="fl"><span>Profil des micros</span><Dropdown value={audio} options={[{ value: '', label: 'WAV 24 bits' }, ...w.setup.audios.map((p) => ({ value: p.id, label: p.name, sub: p.summary }))]} onChange={setAudio} /></div>
        <p className="muted">{w.programme.format ? `Programme en ${w.programme.format}, le format de la première caméra. ` : ''}Les profils se créent dans le Core.</p>
        <div className="fl"><span>Image d’attente du direct</span><div className="stl">{scr?.still ? <img src={here(`/api/still?${turn}`)} alt="" /> : <i />}<button type="button" className="btn" onClick={() => pick.current?.click()}><ImagePlus size={15} />{scr?.still ? 'Remplacer' : 'Choisir une image'}</button>{scr?.still && <button type="button" className="btn sq" title="Retirer" aria-label="Retirer" onClick={async () => (await confirmDialog({ title: 'Retirer l’image d’attente ?', message: 'Un fond sombre la remplace.', confirm: 'Retirer', danger: true })) && void put()}><Trash2 size={15} /></button>}</div>
          <input ref={pick} type="file" accept="image/png,image/jpeg" hidden onChange={(e) => (e.target.files?.[0] && void put(e.target.files[0]), (e.target.value = ''))} /></div>
        <div className="fl"><span>Écran de contrôle</span><div className="stl"><input className="inp" readOnly value={url} onFocus={(e) => e.target.select()} /><button type="button" className="btn sq" title="Copier" aria-label="Copier" onClick={() => void navigator.clipboard.writeText(url).then(() => toast('Adresse copiée'), () => toast('Adresse à copier à la main', 'error'))}><Copy size={15} /></button><a className="btn sq" title="Ouvrir" aria-label="Ouvrir" href={url} target="_blank" rel="noreferrer"><ExternalLink size={15} /></a><button type="button" className="btn sq" title="Changer l’adresse" aria-label="Changer l’adresse" onClick={() => void fresh()}><RefreshCw size={15} /></button></div><p className="muted">À ouvrir en plein écran, sans se connecter.</p></div>
      </div>
    </Modal>
  );
}
