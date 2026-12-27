import { invoke } from '@tauri-apps/api/core';
import { open } from '@tauri-apps/plugin-dialog';

export type JavaMode = 'automatic' | 'manual';
export type JavaInstallation = { major: number; path: string };

export async function chooseJavaExecutable(directory = false) {
  const path = await open({
    title: directory ? 'Choose an installed Java folder' : 'Choose java.exe or javaw.exe',
    directory,
    multiple: false,
    filters: directory ? undefined : [{ name: 'Java Executable', extensions: ['exe'] }],
  });
  return path ? invoke<string>('validate_java_path', { path }) : null;
}
