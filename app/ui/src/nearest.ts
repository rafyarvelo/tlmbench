/** Whether the sample at `x` is the one a cursor at `t` reads, as the core's `values_at` picks it: the nearest, the
 *  earlier of two as near, the first of several at one time. `prev` and `next` are the samples either side; one not
 *  known (none there, or not read) is taken to be as far as the other. */
export function isNearest(t: bigint, x: bigint, prev: bigint | null, next: bigint | null): boolean {
  if (t === x) return prev !== x;
  if (t < x) {
    if (prev != null) return prev < t && x - t < t - prev;
    return next == null || 2n * (x - t) < next - x;
  }
  if (next != null) return next > t && t - x <= next - t;
  return prev == null || 2n * (t - x) <= x - prev;
}
