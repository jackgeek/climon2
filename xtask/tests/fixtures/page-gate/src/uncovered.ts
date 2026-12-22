// No test calls it, so with two paths it scores 6.
export function uncovered(count: number): number {
  if (count > 1) {
    return 1;
  }
  return 2;
}
