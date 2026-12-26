import { useRef, useState } from 'react';
import { use_resource } from '../../../catalog/api';
import { error_message, send } from '../../../catalog/client';
import { remember } from '../../../cache/responses';
import type { RankingChoice } from '../../../generated/library/RankingChoice';
import type { RankingSystem } from '../../../generated/library/RankingSystem';

export type { RankingSystem };

const URL = '/api/rankings/system';

export function use_ranking_system() {
  const { resource, retry } = use_resource<RankingChoice>(URL);
  const [chosen, set_chosen] = useState<RankingSystem | null>(null);
  const [failure, set_failure] = useState<string | null>(null);
  const request_id = useRef(0);
  const system = chosen ?? (resource.status === 'ready' ? resource.data.system : null);
  const error = resource.status === 'error' ? resource.error : undefined;

  async function choose(next: RankingSystem) {
    const current = ++request_id.current;
    set_chosen(next);
    set_failure(null);
    try {
      const saved = await send<RankingChoice>(URL, 'PUT', { system: next });
      if (request_id.current !== current) return false;
      remember(URL, saved);
      return true;
    } catch (cause) {
      if (request_id.current !== current) return false;
      set_chosen(null);
      set_failure(error_message(cause, 'Could not save.'));
      return false;
    }
  }

  return { system, error, failure, retry, choose };
}
