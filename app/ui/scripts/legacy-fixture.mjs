import fs from 'node:fs';
import path from 'node:path';

export function copyOldDraft(source, target) {
  const root = path.resolve(source);
  if (!fs.lstatSync(root).isDirectory()) throw new Error('旧草稿必须是普通目录');
  fs.cpSync(root, target, {
    recursive: true,
    force: false,
    errorOnExist: true,
    filter(file) {
      if (file === path.join(root, '.openfilm')) return false;
      const st = fs.lstatSync(file);
      if (!st.isDirectory() && !st.isFile()) throw new Error('旧草稿只接受普通文件和目录');
      return true;
    },
  });
  const meta = path.join(target, '.openfilm');
  fs.mkdirSync(meta);
  const settings = { fps: 29.97, motionBlur: { enabled: true, samples: 16, shutter: 0.5 } };
  fs.writeFileSync(path.join(meta, 'settings.json'), JSON.stringify(settings, null, 2) + '\n', { flag: 'wx' });
}
