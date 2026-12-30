// Strata Studio : l'adresse dit le studio, puis la page. Chaque famille a sa tenue, chargée avec elle.
//   /<studio>/control  le contrôle, une page par action      /<studio>/regie, /  la régie
//   /<studio>/retour   l'écran de retour (/<studio>/retour/<code>, /e/<code> : sans poste déclaré)
//   /<studio>/regie#enregistrements, #reglages
import { StrictMode, type ReactNode } from 'react';
import { createRoot } from 'react-dom/client';

const show = (n: ReactNode) => createRoot(document.getElementById('root')!).render(<StrictMode>{n}</StrictMode>);
const { pathname: at } = location;
const [, room, page, code = at.match(/^\/e\/(\w+)\/?$/)?.[1]] = at.match(/^\/([\w-]+)\/(control|regie|retour)(?:\/(\w+))?\/?$/) ?? [];

if (code || page === 'retour') void import('./Screens').then((m) => show(<m.Screen code={code} room={room} />));
else if (page === 'control') void import('./touch/Touch').then((m) => show(<m.Touch />));
else void import('./Desk').then((m) => show(<m.Desk />));
