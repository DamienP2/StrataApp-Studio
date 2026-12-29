// Strata Studio : l'adresse dit la page. Chaque famille a sa tenue, chargée avec elle.
//   /studio/<nom>   le contrôle, une page par action        /regie/<nom>, /  la régie
//   /retour/<nom>, /e/<code>  l'écran de retour             #preparer, #enregistrements, #reglages  les autres pages
import { StrictMode, type ReactNode } from 'react';
import { createRoot } from 'react-dom/client';

const show = (n: ReactNode) => createRoot(document.getElementById('root')!).render(<StrictMode>{n}</StrictMode>);
const { pathname: at } = location;
const code = at.match(/^\/(?:e\/|ecran\/[\w-]*-)(\w+)\/?$/)?.[1];
const room = at.match(/^\/retour\/([\w-]+)\/?$/)?.[1];
const desk = /^#(preparer|enregistrements|reglages|relire)/;

if (code || room) void import('./Screens').then((m) => show(<m.Screen code={code} room={room} />));
else if (at.startsWith('/studio/')) void import('./touch/Touch').then((m) => show(<m.Touch page="control" />));
else {
  const old = desk.test(location.hash);
  // D'une famille à l'autre, la page se recharge : leurs tenues ne vont pas ensemble.
  addEventListener('hashchange', () => desk.test(location.hash) !== old && location.reload());
  if (old) void import('./Desk').then((m) => show(<m.Desk />));
  else void import('./touch/Touch').then((m) => show(<m.Touch page="regie" />));
}
