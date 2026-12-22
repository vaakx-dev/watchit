const TITLE_ID = /^tt\d{7,12}(?::\d{1,5}:\d{1,5})?$/;
const IMDB_ID = /^tt\d{7,12}$/;

interface EpisodeIdParts {
  series_id: string;
  season: number;
  episode: number;
}

function series_id_of(title_id: string): string {
  return title_id.split(':')[0] ?? title_id;
}

function parse_episode_id(title_id: string): EpisodeIdParts | null {
  const parts = title_id.split(':');
  if (parts.length !== 3) return null;
  const [series_id, season_raw, episode_raw] = parts;
  if (!series_id || !season_raw || !episode_raw) return null;
  if (!/^\d+$/.test(season_raw) || !/^\d+$/.test(episode_raw)) return null;
  return {
    series_id,
    season: Number(season_raw),
    episode: Number(episode_raw),
  };
}

export {
  IMDB_ID,
  parse_episode_id,
  series_id_of,
  TITLE_ID,
  type EpisodeIdParts,
};
