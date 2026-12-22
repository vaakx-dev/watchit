import { useRef, type CSSProperties } from 'react';
import { Volume1, Volume2, VolumeX } from 'lucide-react';
import { PlayerButton } from './player_button';

function VolumeIcon({ level }: { level: number }) {
  if (level <= 0) return <VolumeX />;
  return level < 50 ? <Volume1 /> : <Volume2 />;
}

export function Volume({
  volume,
  max = 100,
  muted,
  expanded = false,
  on_volume,
  on_mute,
}: {
  volume: number;
  max?: number;
  muted: boolean;
  expanded?: boolean;
  on_volume: (volume: number) => void;
  on_mute: (muted: boolean) => void;
}) {
  const level = muted ? 0 : volume;
  const percent = max > 0 ? Math.min(100, (level / max) * 100) : 0;
  const slider = useRef<HTMLInputElement>(null);
  const reveal = useRef(false);

  function activate() {
    if (!reveal.current) return on_mute(!muted);
    reveal.current = false;
    slider.current?.focus();
  }

  return <div className="volume" data-expanded={expanded || undefined}>
    <PlayerButton label={muted ? 'Unmute' : 'Mute'} shortcut="m" on_click={activate}
      onPointerDown={event => {
        reveal.current = !expanded && event.pointerType === 'touch' && !event.currentTarget.closest(':focus-within.volume');
      }}>
      <VolumeIcon level={level} />
    </PlayerButton>
    <div className="volume-panel">
      <input ref={slider} type="range" className="volume-slider" min={0} max={max} step={1} value={level} aria-label="Volume" aria-valuetext={`${level}%`}
        style={{ '--level': `${percent}%` } as CSSProperties} onChange={event => on_volume(Number(event.target.value))} />
      {level > 100 && <span className="volume-boost-badge" aria-hidden="true">{level}%</span>}
    </div>
  </div>;
}
