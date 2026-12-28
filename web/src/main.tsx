// Strata Studio : la réalisation automatique d'un plateau.
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import '@strata/ui/styles.css';
import './studio.css';
import { ContextMenuHost, DialogHost, Toasts, installEscape, installTooltips, setLang } from '@strata/ui';
import { App } from './App';
import { Stage } from './guide/Stage';

setLang('fr');
installTooltips();
installEscape();

// L'écran de contrôle : la même page, sans session, à son adresse.
const code = location.pathname.match(/^\/(?:e\/|ecran\/[\w-]*-)(\w+)\/?$/)?.[1];

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    {code ? <Stage code={code} /> : <App />}
    <Toasts />
    <DialogHost />
    <ContextMenuHost />
  </StrictMode>,
);
