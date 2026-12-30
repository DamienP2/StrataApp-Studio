// Allumer, éteindre ; et l'extinction toute seule, annoncée.
import { Power as Off } from 'lucide-react';
import { confirmDialog } from '@strata/ui';
import { api, report } from '../api';
import { useNow } from '../util';
import { mmss } from './parts';

export const act = (what: 'on' | 'again' | 'skip' | 'off' | 'stay') => void api('POST', '/api/power', { what }).catch(report);

export const turnOff = async () => (await confirmDialog({ title: 'Éteindre le studio ?', message: 'Les lumières, les caméras et le mélangeur reviennent à leur état de base.', confirm: 'Éteindre' })) && act('off');

/** Il va s'éteindre : un geste le garde allumé. */
export function Soon({ at, may }: { at: number; may: boolean }) {
  const t = useNow();
  return <div className="soon1" role="status"><Off size={17} /><span>Le studio s’éteint dans <b>{mmss(at - t)}</b></span>{may && <button type="button" onClick={() => act('stay')}>Rester allumé</button>}</div>;
}
