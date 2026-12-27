// Les enregistrements : chaque tournage, ses fichiers ; lire, télécharger, envoyer vers un serveur, supprimer.
import { useEffect, useRef, useState } from 'react';
import { Dropdown, Modal, confirmDialog } from '@strata/ui';
import { AudioLines, Download, Film, Play, Scissors, Send, Trash2, TriangleAlert } from 'lucide-react';
import { api, here, report, said } from './api';
import type { Props } from './App';
import { Box } from './bits';
import type { File, State, Take } from './types';
import { clock, day, hm, now, size } from './util';

/** Le nom du dossier porte la date ; la page la dit déjà. */
const title = (t: Take) => t.name.replace(/ \d{4}-\d\d-\d\d$/, '');

function SendDialog({ w, t, items, onClose }: { w: State; t: Take; items: File[]; onClose: () => void }) {
  const [server, setServer] = useState(w.servers[0]?.id ?? '');
  const [dir, setDir] = useState('');
  const go = () => api('POST', `/api/takes/${t.id}/send`, { items: items.map((i) => i.id), server, dir }).then(onClose, report);
  return (
    <Modal title={items.length > 1 ? `Envoyer ${items.length} fichiers` : `Envoyer ${items[0]?.name}`} onClose={onClose} onSubmit={go} footer={<><span className="sp" /><button type="button" className="btn" onClick={onClose}>Annuler</button><button type="button" className="btn pri" disabled={!server} onClick={go}>Envoyer</button></>}>
      <div className="mdl">
        <div className="fl"><span>Serveur</span><Dropdown value={server} options={w.servers.map((s) => ({ value: s.id, label: s.name }))} onChange={setServer} /></div>
        <div className="fl"><span>Dossier</span><input className="inp" value={dir} placeholder="À la racine" onChange={(e) => setDir(e.target.value)} /></div>
      </div>
    </Modal>
  );
}

export function Takes({ w, can }: Props) {
  const [l, setL] = useState<Take[] | null>(null);
  const [at, setAt] = useState('');
  const [play, setPlay] = useState('');
  const [send, setSend] = useState<File[] | null>(null);
  const alive = useRef(true);
  const read = () => void api<{ takes: Take[] }>('GET', '/api/takes').then((r) => alive.current && setL(r.takes), () => {});
  useEffect(() => {
    alive.current = true;
    read();
    const t = setInterval(read, 2000);
    return () => ((alive.current = false), clearInterval(t));
  }, []);
  if (!l) return <main className="wide" />;
  const t = l.find((x) => x.id === at) ?? l[0];
  if (!t) return <main className="none wide"><div><Film size={40} /><p>Aucun enregistrement</p></div></main>;
  const ready = t.items.filter((i) => !i.busy && i.size);
  const cur = ready.find((i) => i.id === play) ?? ready.find((i) => /\.(mp4|m4a|wav)$/.test(i.file));
  const url = (i: File, k: string) => here(`/api/takes/${t.id}/${i.id}/${k}`);
  const drop = async () => {
    if (!(await confirmDialog({ title: `Supprimer ${title(t)} ?`, message: `${day(t.at)}, ${hm(t.at)} : ${t.items.length} fichiers, ${size(t.items.reduce((n, i) => n + i.size, 0))}`, confirm: 'Supprimer', danger: true }))) return;
    api('DELETE', `/api/takes/${t.id}`).then(read, report);
  };
  const plays = cur && /\.(mp4|m4a|wav)$/.test(cur.file);
  return (
    <>
      <main className="stm pre">
        <div className="hd2"><h1>{title(t)}</h1><span className="muted">{day(t.at)}, {hm(t.at)} · {clock((t.end || now()) - t.at)} · {t.by}</span><span className="sp" />
          {t.guided && t.end > 0 && can('studio.files.finish') && <button type="button" className={`btn ${t.made.state ? '' : 'pri'}`} onClick={() => (history.replaceState(null, '', `${location.pathname}#relire=${t.id}`), dispatchEvent(new HashChangeEvent('hashchange')))}><Scissors size={14} />{t.made.state === 'ok' ? 'Revoir le montage' : 'Relire et valider'}</button>}
          {can('studio.files.send') && w.servers.length > 0 && ready.length > 0 && <button type="button" className="btn" onClick={() => setSend(ready)}><Send size={14} />Tout envoyer</button>}
          {can('studio.files.remove') && t.end > 0 && <button type="button" className="btn sq" title="Supprimer" aria-label="Supprimer" onClick={() => void drop()}><Trash2 size={15} /></button>}
        </div>
        <div className="ply">{cur ? plays ? /\.mp4$/.test(cur.file) ? <video key={cur.id} src={url(cur, 'play')} controls preload="metadata" className={['vertical', 'extract'].includes(cur.kind) ? 'tall' : ''} /> : <div className="snd"><AudioLines size={40} /><b>{cur.name}</b><audio key={cur.id} src={url(cur, 'play')} controls /></div> : <p className="muted">Ce format ne se lit pas dans la page</p> : <p className="muted">{t.end ? 'Rien à lire' : 'Tournage en cours'}</p>}</div>
        <Box c="fls">
          {t.items.map((i) => (
            <div key={i.id} className={i.id === cur?.id ? 'on' : ''}>
              <button type="button" className="pk" disabled={i.busy || !i.size} onClick={() => setPlay(i.id)}><Play size={14} /><b>{i.name}</b></button>
              {i.busy ? <span className="pil air"><i />{t.end ? 'Fermeture' : 'En cours'}</span> : i.error ? <span className="err" title={i.error}><TriangleAlert size={14} />{said(i.error)}</span> : i.lost > 0 && <span className="err" title="La précédente est répétée à leur place"><TriangleAlert size={14} />{i.lost} image{i.lost > 1 ? 's' : ''} manquante{i.lost > 1 ? 's' : ''}</span>}
              {i.sent.map((s) => <span key={s.server} className={s.state === 'ok' ? 'pil ok' : s.state === 'wait' ? 'pil' : 'err'} title={s.error ? said(s.error) : undefined}>{s.state === 'error' ? `${s.name} : échec` : s.state === 'wait' ? `Vers ${s.name}…` : s.name}</span>)}
              <span className="ext">{i.file.split('.').pop()!.toUpperCase()}</span><span className="oct">{size(i.size)}</span>
              {can('studio.files.send') && w.servers.length > 0 && <button type="button" className="ib" title="Envoyer vers un serveur" aria-label="Envoyer vers un serveur" disabled={i.busy || !i.size} onClick={() => setSend([i])}><Send size={15} /></button>}
              {can('studio.files.download') && !i.busy && i.size > 0 && <a className="ib" title="Télécharger" aria-label="Télécharger" href={url(i, 'file')} download><Download size={15} /></a>}
            </div>
          ))}
        </Box>
      </main>
      <aside className="side tks">
        {l.map((x) => <button key={x.id} type="button" className={x.id === t.id ? 'on' : ''} onClick={() => (setAt(x.id), setPlay(''))}><b>{title(x)}</b><small>{day(x.at)}, {hm(x.at)}</small><span>{x.end ? clock(x.end - x.at) : <span className="pil air"><i />Tournage</span>}</span></button>)}
      </aside>
      {send && <SendDialog w={w} t={t} items={send} onClose={() => setSend(null)} />}
    </>
  );
}
