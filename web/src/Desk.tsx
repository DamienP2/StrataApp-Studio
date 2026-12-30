// La régie, les enregistrements, les réglages.
import '@strata/ui/styles.css';
import './studio.css';
import './regie.css';
import { ContextMenuHost, DialogHost, Toasts, installEscape, installTooltips, setLang } from '@strata/ui';
import { App } from './App';

setLang('fr');
installTooltips();
installEscape();

export const Desk = () => <><App /><Toasts /><DialogHost /><ContextMenuHost /></>;
