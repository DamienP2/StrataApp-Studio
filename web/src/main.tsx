// Strata Studio : l'adresse dit le studio, puis la page. Chaque famille a sa tenue, chargée avec elle.
//   /<studio>/control  le contrôle, une page par action      /<studio>/regie, /  la régie
//   /<studio>/retour   l'écran de retour (/<studio>/retour/<code>, /e/<code> : sans poste déclaré)
//   /<studio>/regie#preparer, #enregistrements, #reglages  les autres pages
import { StrictMode, type ReactNode } from 'react';
import { createRoot } from 'react-dom/client';

const show = (n: ReactNode) => createRoot(document.getElementById('root')!).render(<StrictMode>{n}</StrictMode>);
const { pathname: at } = location;
const [, room, page, code = at.match(/^\/e\/(\w+)\/?$/)?.[1]] = at.match(/^\/([\w-]+)\/(control|regie|retour)(?:\/(\w+))?\/?$/) ?? [];
const desk = /^#(preparer|enregistrements|reglages)/;

if (code || page === 'retour') void import('./Screens').then((m) => show(<m.Screen code={code} room={room} />));
else if (page === 'control') void import('./touch/Touch').then((m) => show(<m.Touch page="control" />));
else {
  const old = desk.test(location.hash);
  // D'une famille à l'autre, la page se recharge : leurs tenues ne vont pas ensemble.
  addEventListener('hashchange', () => desk.test(location.hash) !== old && location.reload());
  if (old) void import('./Desk').then((m) => show(<m.Desk />));
  else void import('./touch/Touch').then((m) => show(<m.Touch page="regie" />));
}
