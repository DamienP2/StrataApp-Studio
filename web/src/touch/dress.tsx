// L'habillage, préparé dans Graphics : lequel, quels éléments, la fonction de chacun, les titres, qui l'affiche.
import { useEffect, useState } from 'react';
import { Badge, Ban, Captions, Hand, IdCard, Layers, Plus, QrCode, Sparkles, X } from './icons';
import { api } from '../api';
import type { Dress as Doc, Element1, State } from '../types';
import { Band, called, cx, first, Img, Page, Pick, Tile, unnamed, useChoice, useShow, useTry } from './kit';

export const sign = (e: { kind: string; name: string }) => (e.kind === 'name' ? IdCard : e.kind === 'title' ? Captions : /qr/i.test(e.name) ? QrCode : /logo|badge/i.test(e.name) ? Badge : Layers);
/** Les éléments que Graphics propose. */
export function useElements(on = true) {
  const [l, set] = useState<{ items: Element1[]; error: string; wait: boolean }>({ items: [], error: '', wait: true });
  useEffect(() => {
    if (on) void api<{ items: Element1[]; error?: string }>('GET', '/api/dress').then((r) => set({ items: r.items, error: r.error ?? '', wait: false }), (e: Error) => set({ items: [], error: e.message, wait: false }));
  }, [on]);
  return l;
}
export const inputs = (w: State) => w.inputs.filter((i) => i.kind === 'dress');
const usePut = () => {
  const x = useShow();
  return { ...x, d: x.s.dress, dress: (b: Partial<Doc>) => x.put({ dress: { ...x.s.dress, ...b } }) };
};

export function Dressed() {
  const { w, d, dress } = usePut();
  const l = inputs(w);
  const { v, set, go } = useChoice(d.on, (on) => dress({ on, input: d.input || l[0]?.id || '' }));
  return <Page t="Un habillage à l’image ?" s="Le logo, les noms, les titres, préparés dans Graphics." {...go} c="mid"><Pick v={v} l={[{ v: true, t: 'Oui', s: l.length ? undefined : 'Aucune voie de Graphics reliée', i: <Layers />, off: !l.length }, { v: false, t: 'Non', i: <Ban /> }]} on={set} /></Page>;
}
export function Look() {
  const { w, d, dress } = usePut();
  const { v, set, go } = useChoice(d.input || undefined, (input) => dress({ input }));
  return <Page t="Lequel ?" {...go} c="mid"><div className={cx('wh', v && 'has1')}>{inputs(w).map((i) => <Tile key={i.id} on={v === i.id} tap={() => set(i.id)}><span className="im"><Img id={i.id} /></span><b>{called(w, i.id)}</b></Tile>)}</div></Page>;
}
/** Le nom part tout seul avec chacun ; le titre a sa liste ; le reste s'affiche comme il est. */
export function Els() {
  const { d: real, dress, nil, did } = usePut();
  const d = nil ? { ...real, names: false, items: [], title: '' } : real;
  const { items, error, wait } = useElements();
  const has = (e: Element1) => (e.kind === 'name' ? d.names && d.item === e.id : d.items.includes(e.id));
  const flip = (e: Element1) => {
    const on = has(e);
    const { names, items: l, title } = d;
    did();
    if (e.kind === 'name') return void dress({ items: l, title, names: !on, item: on ? d.item : e.id });
    void dress({ names, title, items: on ? d.items.filter((x) => x !== e.id) : [...d.items, e.id], ...(e.kind === 'title' ? { title: on ? '' : e.id } : {}) });
  };
  return <Page t="Que faut-il afficher ?" off={!wait && !error && items.length > 0 && !items.some(has)} c="ch0">{items.length ? <div className="wh els">{items.map((e) => { const I = sign(e); return <Tile key={e.id} on={has(e)} tap={() => flip(e)}><span className="ic1"><I /></span><b>{e.name}</b><small>{e.kind === 'name' ? 'Le nom et la fonction de chacun' : e.kind === 'title' ? 'Les titres de l’émission' : 'Tel quel'}</small></Tile>; })}</div> : <p className="emp">{wait ? 'Lecture…' : error ? 'Graphics ne répond pas' : 'Aucun élément dans Graphics'}</p>}</Page>;
}
export function Role({ i }: { i: number }) {
  const { w, s, who, next } = useShow();
  const p = s.people[i];
  const [v, setV] = useState(p?.role ?? '');
  useTry(p, 'fonction');
  if (!p) return null;
  const used = [...new Set([...w.known.map((k) => k.role), 'Journaliste', 'Rédactrice en chef', 'Rédacteur en chef', 'Économiste', 'Avocat', 'Autrice'])].filter(Boolean).slice(0, 5);
  const save = () => void (v.trim() === p.role ? next() : who(p.id, { role: v.trim() }).then((ok) => ok && next()));
  return <Page t={`Comment présenter ${first(p, i)} ?`} next={v.trim() ? 'Continuer' : 'Sans fonction'} on={save} c="cam rol"><div className="big"><Img key={p.cam} id={p.cam} big />{s.tall && <Band />}<span className={cx('dr lk3', s.tall && 'tall')}><span><span className="bas"><span className="nm"><b>{unnamed(p.name) ? first(p, i) : p.name}</b>{v && <small>{v}</small>}</span></span></span></span></div>
    <div className="side"><input className="inp" value={v} maxLength={80} placeholder="Sa fonction" aria-label="Fonction" onChange={(e) => setV(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && save()} />{used.map((r) => <button key={r} type="button" className={v === r ? 'on' : ''} onClick={() => setV(r)}>{r}</button>)}</div></Page>;
}
export function Titles() {
  const { d, dress } = usePut();
  const [t, setT] = useState('');
  const add = () => void (t.trim() && dress({ titles: [...d.titles, t.trim()] }).then((ok) => ok && setT('')));
  return <Page t="Quels titres ?" s="Un par sujet, dans l’ordre de l’émission." next={d.titles.length ? 'Continuer' : 'Sans titre'} c="ask"><div className="inp row"><input value={t} maxLength={120} placeholder="Nouveau titre" aria-label="Nouveau titre" onChange={(e) => setT(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && add()} /><button type="button" className="go" disabled={!t.trim()} onClick={add}>Ajouter<Plus /></button></div>
    <ol className="tts">{d.titles.map((x, k) => <li key={x + k}><em>{k + 1}</em><b>{x}</b><button type="button" aria-label={`Retirer ${x}`} onClick={() => void dress({ titles: d.titles.filter((_, j) => j !== k) })}><X /></button></li>)}</ol></Page>;
}
export function Passing() {
  const { d, dress } = usePut();
  const { v, set, go } = useChoice(!d.hand, (ia) => dress({ hand: !ia }));
  return <Page t="Qui l’affiche ?" s="Vous pourrez toujours le faire d’une touche." {...go} c="mid"><Pick v={v} l={[{ v: true, t: 'L’IA', s: 'Le nom quand la personne parle, le titre quand le sujet est annoncé', i: <Sparkles /> }, { v: false, t: 'Vous', s: 'Rien ne s’affiche sans vous', i: <Hand /> }]} on={set} /></Page>;
}
