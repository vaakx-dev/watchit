import { useId, useRef, useState } from 'react';
import { Bell, BellRing } from 'lucide-react';
import { AHEAD_COUNTS, follow_label, use_followed_show } from '../../torrents/follow';
import { Sheet } from '../../ui/sheet/sheet';

export function FollowButton({ series_id }: { series_id: string }) {
  const { followed, busy, follow, unfollow } = use_followed_show(series_id);
  const [open, set_open] = useState(false);
  const anchor = useRef<HTMLButtonElement>(null);
  const sheet_id = useId();

  return <div className="follow-control">
    <button ref={anchor} type="button" className="title-action" disabled={busy} aria-pressed={followed !== null}
      aria-expanded={followed ? open : undefined} aria-controls={followed ? sheet_id : undefined}
      onClick={() => {
        if (!followed) {
          void follow();
          return;
        }
        set_open(current => !current);
      }}>
      {followed ? <BellRing /> : <Bell />}
      <span>{follow_label(followed)}</span>
    </button>
    {followed && <Sheet id={sheet_id} title="Auto-download ahead" open={open} anchor={anchor} on_close={() => set_open(false)} className="follow-sheet">
      <div className="follow-sheet-body">
        <p className="follow-popover-label">Keep episodes downloaded ahead</p>
        <div className="follow-counts" role="group" aria-label="Episodes ahead">
          {AHEAD_COUNTS.map(count => <button key={count} type="button" className="follow-count"
            aria-pressed={followed.ahead_count === count} disabled={busy}
            onClick={() => { void follow(count); }}>
            {count}
          </button>)}
        </div>
        <button type="button" className="button ghost small follow-unfollow" disabled={busy}
          onClick={() => { set_open(false); void unfollow(); }}>
          Unfollow
        </button>
      </div>
    </Sheet>}
  </div>;
}
