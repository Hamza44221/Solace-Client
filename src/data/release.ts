export function formatReleaseVersion(version: string) {
  return version.replace(/^(\d+\.\d+)\.0(?=$|[-+])/, '$1');
}
