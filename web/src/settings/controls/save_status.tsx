import { LoaderCircle, TriangleAlert } from 'lucide-react';
import type { Saving } from './use_saving';

export function SaveStatus({ saving }: { saving: Saving }) {
  if (saving.state === 'idle' || saving.state === 'saved') return null;
  if (saving.state === 'failed') return <p className="save-status" data-state="failed" role="alert"><TriangleAlert />{saving.error}</p>;
  return <p className="save-status" data-state="saving" role="status"><LoaderCircle />Saving…</p>;
}
