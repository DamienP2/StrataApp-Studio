import { useEffect, useRef, useState } from 'react';
import { Dropdown, StatusPill, TopBar, UserMenu, confirmDialog, nameTab, toast } from '@strata/ui';
import { Clapperboard, Film, Power as PowerIcon, Settings, SlidersHorizontal, Tablet, Video } from 'lucide-react';
import { api, follow, report, setRoom } from './api';
import { Direct } from './Direct';
import { Journey } from './guide/Journey';
import { Soon, act } from './guide/Power';
import { connect } from './live';
import { Prepare } from './Prepare';
import { Setup } from './Setup';
import { Takes } from './Takes';
import type { Me, Right, State } from './types';
import { clock, hms, useNow } from './util';

const PAGES = [['preparer', 'Préparer', Clapperboard], ['direct', 'Direct', Video], ['enregistrements', 'Enregistrements', Film]] as const;
/** `''` : le parcours du journaliste, la page d'accueil. */
type Page = (typeof PAGES)[number][0] | '';
const here = (): Page => PAGES.find((p) => p[0] === location.hash.slice(1))?.[0] ?? '';
const Clock = () => <span className="clk">{hms(useNow())}</span>;
const Since = ({ at }: { at: number }) => <span className="tcb">{clock(useNow() - at)}</span>;

export interface Props { w: State; can: (r: Right) => boolean; airs: boolean; run: (on: boolean) => Promise<void>; go: (p: Page) => void }

export function App() {
  const [me, setMe] = useState<Me | null>(null);
  const [w, setW] = useState<State | null>(null);
  const [up, setUp] = useState(true);
  const [page, setPage] = useState<Page>(here);
  const [setup, setSetup] = useState(false);
  useEffect(() => {
    nameTab('strata-studio');
    let off = () => {};
    let on = true;
    // D'abord son studio : tout le reste en dépend.
    const ask = () =>
      void api<Me>('GET', '/api/me').then(
        (m) => {
          if (!on) return;
          setRoom(m.studio);
          setMe(m);
          connect();
          off = follow(setW, setUp);
        },
        (e) => (report(e), on && setTimeout(ask, 3000)),
      );
    ask();
    const back = () => setPanel();
    const setPanel = () => setPage(here());
    addEventListener('hashchange', back);
    return () => ((on = false), off(), removeEventListener('hashchange', back));
  }, []);
  // Ce qui n'a pas marché côté serveur, une fois.
  const told = useRef<number | null>(null);
  useEffect(() => {
    if (!w) return;
    const last = w.told.at(-1)?.[0] ?? 0;
    if (told.current !== null) w.told.filter((t) => t[0] > told.current!).forEach((t) => toast(t[1], 'error'));
    told.current = Math.max(last, told.current ?? 0);
  }, [w]);
  const go = (p: Page) => void (location.hash = p);
  const can = (r: Right) => !!me?.rights.includes(r);
  const run = async (on: boolean) => {
    if (!w?.show) return;
    if (!on && !(await confirmDialog({ title: 'Terminer le tournage ?', message: 'Les enregistrements et la diffusion s’arrêtent.', confirm: 'Terminer', danger: true }))) return;
    try {
      await api('POST', '/api/run', { on });
    } catch (e) {
      if ((e as Error).message !== 'the server is busy') return report(e);
      if (!(await confirmDialog({ title: 'Serveur très chargé', message: 'Lancer le tournage peut gêner ce qui tourne déjà.', confirm: 'Lancer quand même' }))) return;
      await api('POST', '/api/run', { on, force: true }).catch(report);
    }
    if (on) go('direct');
  };
  const c = me?.cockpit;
  const files = can('studio.files');
  const at = page === 'enregistrements' && me && !files ? 'preparer' : page;
  const props = w && { w, can, airs: !!me?.airs, run, go };
  const mode = w?.power.mode ?? 'on';
  const power = async () => {
    if (mode === 'off') return act('on');
    if (mode === 'on' && (await confirmDialog({ title: 'Éteindre le studio ?', message: 'Les lumières, les caméras et le mélangeur reviennent à leur état de base.', confirm: 'Éteindre' }))) act('off');
  };
  const says = mode === 'off' ? 'Allumer le studio' : mode === 'on' ? 'Éteindre le studio' : mode === 'starting' ? 'Le studio s’allume' : 'Le studio s’éteint';
  const switch1 = (z: number, c = '') => can('studio.power') && <button type="button" className={`${c} pw p-${mode}`} title={says} aria-label={says} disabled={!me?.airs || !!w?.roll || (mode !== 'off' && mode !== 'on')} onClick={() => void power()}><PowerIcon size={z} /></button>;
  const soon = w?.power.offAt ? <Soon at={w.power.offAt} may={!!me?.airs && can('studio.power')} /> : null;
  const user = me && <UserMenu name={me.user.display || me.user.name} role={me.user.admin ? 'Administrateur des serveurs' : undefined} onSignOut={() => (location.href = c ? `${c}?logout=1` : '/')} />;
  const pick = (id: string) => void (location.href = `/s/${id}/${location.hash.startsWith('#relire') ? '' : location.hash}`);
  // La tablette d'un studio n'en change pas.
  const rooms = me && me.studios.length > 1 && (me.own && !me.user.admin ? <span className="stsel">{me.studios.find((s) => s.id === me.studio)?.name}</span> : <Dropdown className="stsel" title="Studio" value={me.studio} options={me.studios.map((s) => ({ value: s.id, label: s.name }))} onChange={pick} />);
  if (!at) return w && me && <><Journey w={w} can={can} airs={me.airs} place={me.studios.find((s) => s.id === me.studio)?.name ?? 'Studio'} end={<>{rooms}{!up && <StatusPill connected={false} />}<button type="button" className="ib" title="Régie" aria-label="Régie" onClick={() => go(w.roll ? 'direct' : 'preparer')}><SlidersHorizontal size={18} /></button>{mode === 'on' && !w.roll && switch1(18, 'ib')}<span className="clk"><Clock /></span>{user}</>} />{soon}</>;
  return (
    <div className="ex amb">
      <TopBar
        module="Studio"
        end={me && (
          <>
            {rooms}
            {!up && <StatusPill connected={false} />}
            <Clock />
            {user}
          </>
        )}
      >
        {w?.roll && <div className="onair"><span className="pil air"><i />Tournage</span><b>{w.show?.name}</b><Since at={w.roll.at} /></div>}
      </TopBar>
      <div className="st3">
        <nav className="rail">
          <button type="button" title="Parcours du journaliste" aria-label="Parcours du journaliste" onClick={() => go('')}><Tablet size={19} /></button>
          {PAGES.filter((p) => p[0] !== 'enregistrements' || files).map(([k, n, I]) => <button key={k} type="button" className={at === k ? 'on' : ''} title={n} aria-label={n} onClick={() => go(k)}><I size={19} /></button>)}
          <span className="sp" />
          {w && switch1(18)}
          {can('studio.setup') && <button type="button" title="Réglages" aria-label="Réglages" onClick={() => setSetup(true)}><Settings size={18} /></button>}
        </nav>
        {props && me && (at === 'direct' ? <Direct {...props} /> : at === 'enregistrements' ? <Takes {...props} /> : <Prepare {...props} />)}
      </div>
      {setup && w && <Setup w={w} onClose={() => setSetup(false)} />}
      {soon}
    </div>
  );
}
