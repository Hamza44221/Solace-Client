import articles from './news.json';
import { formatReleaseVersion } from './release';

export type NewsArticle = {
  id: string;
  category: string;
  title: string;
  description: string;
  image: string;
  body: string[];
  releaseVersion?: string;
};

export const newsTones: Record<string, string> = {
  'gradient-1': 'bg-accent-brass/45',
  'gradient-2': 'bg-subtle',
  'gradient-3': 'bg-accent-emerald/35',
  'gradient-4': 'bg-accent-brass/45',
};

export function newsForVersion(version: string): NewsArticle[] {
  const displayVersion = formatReleaseVersion(version);
  if (articles.some((article) => article.releaseVersion === displayVersion)) return articles;

  // Every actual release has a headline even while its editorial notes are pending.
  return [{
    id: `release-${version}`,
    releaseVersion: version,
    category: 'Update',
    title: `Solace ${displayVersion} Released`,
    description: `This launcher is running Solace ${displayVersion}.`,
    image: 'gradient-4',
    body: [`This installation is running Solace ${displayVersion}. Version-specific release notes have yet to be published.`],
  }, ...articles];
}
