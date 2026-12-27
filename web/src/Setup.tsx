// Les réglages : les profils d'encodage du Core.
import { useState } from 'react';
import { Dropdown, Modal } from '@strata/ui';
import { api, report } from './api';
import type { State } from './types';

export function Setup({ w, onClose }: { w: State; onClose: () => void }) {
  const [video, setVideo] = useState(w.setup.video ?? '');
  const [audio, setAudio] = useState(w.setup.audio ?? '');
  const save = () => api('PATCH', '/api/setup', { video, audio }).then(onClose, report);
  return (
    <Modal title="Réglages" onClose={onClose} onSubmit={save} footer={<><span className="sp" /><button type="button" className="btn" onClick={onClose}>Annuler</button><button type="button" className="btn pri" disabled={!!w.roll} title={w.roll ? 'Impossible pendant le tournage' : undefined} onClick={save}>Enregistrer</button></>}>
      <div className="mdl">
        <div className="fl"><span>Profil des vidéos</span><Dropdown value={video} options={w.setup.videos.map((p) => ({ value: p.id, label: p.name, sub: p.summary }))} onChange={setVideo} /></div>
        <div className="fl"><span>Profil des micros</span><Dropdown value={audio} options={[{ value: '', label: 'WAV 24 bits' }, ...w.setup.audios.map((p) => ({ value: p.id, label: p.name, sub: p.summary }))]} onChange={setAudio} /></div>
        <p className="muted">{w.programme.format ? `Programme en ${w.programme.format}, le format de la première caméra. ` : ''}Les profils se créent dans le Core.</p>
      </div>
    </Modal>
  );
}
