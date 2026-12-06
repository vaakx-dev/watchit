export const AUTO_PLAY_SECONDS = 10;

export interface CountdownInput {
  auto_play: boolean;
  ended: boolean;
  dismissed: boolean;
  cancelled: boolean;
  has_next: boolean;
}

export function should_run_countdown(input: CountdownInput): boolean {
  return input.auto_play && input.ended && !input.dismissed && !input.cancelled && input.has_next;
}

export function next_countdown_tick(seconds: number): number {
  return Math.max(0, seconds - 1);
}
