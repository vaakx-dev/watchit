import { useState } from 'react';
import { Bell, BellRing } from 'lucide-react';
import { AHEAD_COUNTS, follow_label, use_followed_show } from '../../torrents/follow';

export function FollowButton({ series_id }: { series_id: string }) {
  const { followed, busy, follow, unfollow } = use_followed_show(series_id);
  const [open, set_open] = useState(false);

  return <div className="follow-control">
    <button type="button" className="title-action" disabled={busy} aria-pressed={followed !== null}
      aria-expanded={followed ? open : undefined}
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
    {followed && open && <div className="follow-popover" role="dialog" aria-label="Auto-download ahead">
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
    </div>}
  </div>;
}
