// Le studio de cette tablette, ce qu'elle peut, et de quoi changer l'émission.
import { useEffect, useMemo, useRef, useState } from 'react';
import { api, follow, report, setRoom, whyNot } from '../api';
import { connect } from '../live';
import type { Me, Person, Right, Show, State } from '../types';
import { setClock } from '../util';
import type { Ctx } from './kit';

export function useStudio() {
  const [me, setMe] = useState<Me | null>(null);
  const [w, show] = useState<State | null>(null);
  const [up, setUp] = useState(true);
  const [why, setWhy] = useState('');
  const cur = useRef<State | null>(null);
  const setW = (s: State) => ((cur.current = s), show(s));
  useEffect(() => {
    let off = () => {};
    let on = true;
    const ask = () => void api<Me>('GET', '/api/me').then((m) => {
      if (!on) return;
      setRoom(m.studio);
      setMe(m);
      connect();
      off = follow(setW, setUp);
    }, (e: Error) => on && (setUp(false), setWhy(whyNot(e.message)), setTimeout(ask, 2500)));
    ask();
    return () => ((on = false), off());
  }, []);
  // Ce qui n'a pas marché côté serveur, une fois.
  const told = useRef<number | null>(null);
  useEffect(() => {
    if (!w) return;
    if (told.current !== null) w.told.filter((t) => t[0] > told.current!).forEach((t) => report(new Error(t[1])));
    told.current = Math.max(w.told.at(-1)?.[0] ?? 0, told.current ?? 0);
  }, [w?.told]);
  const does = useMemo(() => {
    /** Le dernier changement parti : la suite l'attend. */
    let sent: Promise<unknown> = Promise.resolve();
    /** L'état de cet instant : après un changement, la page suivante en dépend. */
    const fresh = async () => {
      await sent;
      const r = await api<{ now: number; state: State }>('GET', '/api/state?v=');
      setClock(r.now, r.state.zone);
      setW(r.state);
      return r.state;
    };
    const put = async (b: Partial<Show>) => {
      const s = cur.current?.show;
      if (!s) return false;
      setW({ ...cur.current!, show: { ...s, ...b } });
      try {
        const p = api('PATCH', `/api/shows/${s.id}`, b);
        sent = p.catch(() => {});
        await p;
        return true;
      } catch (e) {
        report(e);
        void fresh().catch(() => {});
        return false;
      }
    };
    const who = (id: string, b: Partial<Person>) => put({ people: cur.current!.show!.people.map((p) => (p.id === id ? { ...p, ...b } : p)) });
    return { fresh, put, who };
  }, []);
  const can = (r: Right) => !!me?.rights.includes(r);
  const room = me?.studios.find((s) => s.id === me.studio);
  const place = room?.name ?? 'Studio';
  const base = w && me && ({ w, s: w.show, airs: me.airs, can, place, number: room?.number ?? 0, put: does.put, who: does.who } satisfies Partial<Ctx>);
  return { me, w, up, why, can, place, cur, base, ...does };
}
