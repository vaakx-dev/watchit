const TONES = ['var(--surface)', 'var(--raised)'] as const;

export function genre_color(id: string) {
  let hash = 0;
  for (const char of id) hash = (hash * 31 + char.charCodeAt(0)) % TONES.length;
  return TONES[hash] ?? TONES[0];
}
