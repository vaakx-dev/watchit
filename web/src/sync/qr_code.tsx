import { useMemo } from 'react';
import { encode_qr, qr_svg_path } from './qr';

const QUIET_ZONE = 4;

export function QrCode({ value, label }: { value: string; label: string }) {
  const { view_box, path } = useMemo(() => {
    const matrix = encode_qr(value);
    const total = matrix.length + QUIET_ZONE * 2;
    return { view_box: `0 0 ${total} ${total}`, path: qr_svg_path(matrix, QUIET_ZONE) };
  }, [value]);

  return <svg className="sync-qr" viewBox={view_box} role="img" aria-label={label} shapeRendering="crispEdges">
    <rect className="sync-qr-bg" width="100%" height="100%" />
    <path className="sync-qr-fg" d={path} />
  </svg>;
}
