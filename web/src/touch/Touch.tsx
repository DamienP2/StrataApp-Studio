// Le contrôle et la régie, dans la même tenue.
import './touch.css';
import { Toasts } from '@strata/ui';
import { Control } from './Control';
import { Regie } from './Regie';

export const Touch = ({ page }: { page: 'control' | 'regie' }) => <>{page === 'control' ? <Control /> : <Regie />}<Toasts /></>;
