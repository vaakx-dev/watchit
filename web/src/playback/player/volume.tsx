import type { CSSProperties } from 'react';
import { Volume1, Volume2, VolumeX } from 'lucide-react';
import { PlayerButton } from './player_button';

function VolumeIcon({ level }: { level: number }) {
  if (level <= 0) return <VolumeX />;
  return level < 50 ? <Volume1 /> : <Volume2 />;
}

export function Volume({ volume, max = 100, muted, on_volume, on_mute }: { volume: number; max?: number; muted: boolean; on_volume: (volume: number) => void; on_mute: (muted: boolean) => void }) {
  const level = muted ? 0 : volume;
  const percent = max > 0 ? Math.min(100, (level / max) * 100) : 0;
  return <div className="volume" data-boosted={level > 100 || undefined}>
    <PlayerButton label={muted ? 'Unmute' : 'Mute'} shortcut="m" on_click={() => on_mute(!muted)}><VolumeIcon level={level} /></PlayerButton>
    <div className="volume-panel">
      <input type="range" className="volume-slider" min={0} max={max} step={1} value={level} aria-label="Volume"
        style={{ '--level': `${percent}%` } as CSSProperties} onChange={event => on_volume(Number(event.target.value))} />
      {level > 100 && <span className="volume-boost-badge" aria-hidden="true">{level}%</span>}
    </div>
  </div>;
}
