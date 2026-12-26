import { open } from '@tauri-apps/plugin-dialog';

export type JavaMode = 'automatic' | 'manual';
export type JavaInstallation = { major: number; path: string };

export async function chooseJavaExecutable() {
  const path = await open({
    title: 'Choose the Java executable',
    directory: false,
    multiple: false,
    filters: [{ name: 'Java Executable', extensions: ['exe'] }],
  });
  if (path && !/[\\/]java\.exe$/i.test(path)) throw new Error('Choose a file named java.exe.');
  return path;
}
