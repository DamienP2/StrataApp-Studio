import { useEffect, useRef, useState } from 'react';
import { StatusPill, TopBar, UserMenu, confirmDialog, nameTab, toast } from '@strata/ui';
import { Film, Power as PowerIcon, Settings, Video } from 'lucide-react';
import { api, follow, nameRoom, report, setRoom } from './api';
import { Soon, act } from './guide/Power';
import { connect } from './live';
import { Regie } from './Regie';
import { Setup } from './Setup';
import { Takes } from './Takes';
import type { Me, Right, State } from './types';
import { hms, useNow } from './util';

/** `''` : la régie. */
type Page = '' | 'enregistrements';
const here = (): Page => (location.hash === '#enregistrements' ? 'enregistrements' : '');
const Clock = () => <span className="clk">{hms(useNow())}</span>;

export interface Props { w: State; can: (r: Right) => boolean; airs: boolean; run: (on: boolean) => Promise<void> }

export function App() {
  const [me, setMe] = useState<Me | null>(null);
  const [w, setW] = useState<State | null>(null);
  const [up, setUp] = useState(true);
  const [page, setPage] = useState<Page>(here);
  const [setup, setSetup] = useState(location.hash === '#reglages');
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
          nameRoom(m);
          setMe(m);
          connect();
          off = follow(setW, setUp, true);
        },
        (e) => (report(e), on && setTimeout(ask, 3000)),
      );
    ask();
    const back = () => setPanel();
    const setPanel = () => (setPage(here()), location.hash === '#reglages' && setSetup(true));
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
    if (!on) return void api('POST', '/api/run', { on }).catch(report);
    // Le décompte part aussi sur l'écran de retour.
    const live = w.outputs.some((o) => o.cast && w.show!.send.includes(o.id));
    try {
      await api('POST', '/api/guide/count', { live });
    } catch (e) {
      if ((e as Error).message !== 'the server is busy') return report(e);
      if (!(await confirmDialog({ title: 'Serveur très chargé', message: 'Des images peuvent manquer à l’enregistrement.', confirm: 'Lancer quand même' }))) return;
      await api('POST', '/api/guide/count', { live, force: true }).catch(report);
    }
  };
  const c = me?.cockpit;
  const files = can('studio.files');
  const at = files ? page : '';
  const props = w && { w, can, airs: !!me?.airs, run };
  const mode = w?.power.mode ?? 'on';
  const power = async () => {
    if (mode === 'off') return act('on');
    if (mode === 'on' && (await confirmDialog({ title: 'Éteindre le studio ?', message: 'Les lumières, les caméras et le mélangeur reviennent à leur état de base.', confirm: 'Éteindre' }))) act('off');
  };
  const says = mode === 'off' ? 'Allumer le studio' : mode === 'on' ? 'Éteindre le studio' : mode === 'starting' ? 'Le studio s’allume' : 'Le studio s’éteint';
  const switch1 = (z: number, c = '') => can('studio.power') && <button type="button" className={`${c} pw p-${mode}`} title={says} aria-label={says} disabled={!me?.airs || !!w?.roll || (mode !== 'off' && mode !== 'on')} onClick={() => void power()}><PowerIcon size={z} /></button>;
  const soon = w?.power.offAt ? <Soon at={w.power.offAt} may={!!me?.airs && can('studio.power')} /> : null;
  const user = me && <UserMenu name={me.user.display || me.user.name} role={me.user.admin ? 'Administrateur des serveurs' : undefined} onSignOut={() => (location.href = c ? `${c}?logout=1` : '/')} />;
  const place = me?.studios.find((x) => x.id === me.studio)?.name;
  useEffect(() => void (place && (document.title = `${place}, régie`)), [place]);
  return (
    <div className="ex amb">
      <TopBar
        module="Studio"
        end={me && (
          <>
            <b className="plc">{place}</b>
            {!up && <StatusPill connected={false} />}
            <Clock />
            {user}
          </>
        )}
      />
      <div className="st3">
        <nav className="rail">
          {([['', 'Régie', Video], ...(files ? [['enregistrements', 'Enregistrements', Film] as const] : [])] as const).map(([k, n, I]) => <button key={k} type="button" className={at === k ? 'on' : ''} title={n} aria-label={n} onClick={() => go(k)}><I size={19} /></button>)}
          <span className="sp" />
          {w && switch1(18)}
          {can('studio.setup') && <button type="button" title="Réglages" aria-label="Réglages" onClick={() => setSetup(true)}><Settings size={18} /></button>}
        </nav>
        {props && me && (at === 'enregistrements' ? <Takes {...props} /> : <Regie {...props} />)}
      </div>
      {setup && w && <Setup w={w} onClose={() => (setSetup(false), location.hash === '#reglages' && go(''))} />}
      {soon}
    </div>
  );
}
