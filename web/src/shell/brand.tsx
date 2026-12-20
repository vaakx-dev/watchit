import { Eye } from '../ui/eye';

export function Brand({ icon_only = false }: { icon_only?: boolean }) {
  return <span className="brand" role="img" aria-label="Watchit">
    {!icon_only && <span aria-hidden="true">WATCH</span>}<Eye pupil="it-b" />
  </span>;
}
