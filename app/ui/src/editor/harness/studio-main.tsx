import * as React from 'react';
import { createRoot } from 'react-dom/client';
import { applyLang } from '../../i18n/index.ts';
import { Studio } from '../../studio/Studio';
import { jumpTo, openStudio } from '../../studio/tools';
import { mock } from '../../api/mock';
import { call } from '../../api';
import { configureBrandScope } from '../../studio/brandKit';

const real = mock.call.bind(mock);
let made = 0;
Object.assign(mock, { call: (cmd: string, args: unknown) => (cmd === 'batch_create' ? Promise.resolve({ id: `made-${++made}`, name: '假草稿' }) : real(cmd as never, args)) });

applyLang('zh');
configureBrandScope(await call('app_info'));
let setDisabled: (on: boolean) => void = () => {};
function Root() {
  const [disabled, set] = React.useState(false);
  setDisabled = set;
  React.useEffect(() => { Object.assign(window, { __studio: { open: openStudio, jump: jumpTo, disable: (on: boolean) => setDisabled(on) } }); }, []);
  return <>
    <Studio disabled={disabled} />
    {disabled && <p data-testid="workspace-overlay">工作区遮罩</p>}
  </>;
}
createRoot(document.getElementById('root')!).render(<Root />);
