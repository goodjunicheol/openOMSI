// The driver job's choices, worked out from a map's timetable: which shifts a company offers
// on a day, and a map's lines shared out among a few companies. No page and no command here.

const DAY = 86400;

/** A row of numbers from 0 to 1 that is the same for the same `text`. */
function dice(text) {
  let x = 2166136261;
  for (const c of String(text)) x = Math.imul(x ^ c.codePointAt(0), 16777619);
  return () => {
    x = (x + 0x6d2b79f5) | 0;
    let y = Math.imul(x ^ (x >>> 15), 1 | x);
    y = (y + Math.imul(y ^ (y >>> 7), 61 | y)) ^ y;
    return ((y ^ (y >>> 14)) >>> 0) / 4294967296;
  };
}

/** The tours a company can give on the day `lines` was read for. */
export function companyTours(lines, company) {
  return (lines || [])
    .filter((l) => l.user_allowed && company.lines.includes(l.name))
    .flatMap((l) => l.tours.filter((x) => x.runs).map((tour) => ({ line: l.name, tour })));
}

/** The shifts a company offers: `count` of them, of `length` trips each (0: a whole tour),
 * the same ones for the same `seed`. Runs to and from the depot (`skip`) are no trips. */
export function offers(lines, company, { length = 2, count = 2, seed = '', skip = () => false } = {}) {
  const all = [];
  for (const { line, tour } of companyTours(lines, company)) {
    const trips = tour.trips.filter((x) => !skip(x) && x.arrival > x.departure);
    const step = length || trips.length;
    for (let i = 0; i < trips.length; i += step) {
      const part = trips.slice(i, i + step);
      // (a remainder shorter than asked for is left out, unless it is the whole tour)
      if (part[0].departure >= DAY || (i > 0 && part.length < step)) continue;
      all.push({
        line,
        tour: tour.number,
        trips: part.map((x) => ({ index: x.index, from: x.from, to: x.terminus, dep: x.departure, arr: x.arrival })),
      });
    }
  }
  const roll = dice(seed);
  for (let i = all.length - 1; i > 0; i--) {
    const k = Math.floor(roll() * (i + 1));
    [all[i], all[k]] = [all[k], all[i]];
  }
  // different tours first: two shifts of one tour only when there is nothing else
  const seen = new Set();
  const key = (s) => `${s.line}\n${s.tour}`;
  const first = all.filter((s) => !seen.has(key(s)) && seen.add(key(s)));
  const rest = all.filter((s) => !first.includes(s));
  return [...first, ...rest].slice(0, count).sort((a, b) => a.trips[0].dep - b.trips[0].dep);
}

/** The map's lines in up to `parts` companies, neighbouring line numbers together. */
export function shareLines(lines, parts = 3) {
  const names = (lines || [])
    .filter((l) => l.user_allowed && l.tours.length)
    .map((l) => l.name)
    .sort((a, b) => a.localeCompare(b, undefined, { numeric: true }));
  const n = Math.min(parts, names.length);
  return Array.from({ length: n }, (_, i) => names.slice(Math.floor((i * names.length) / n), Math.floor(((i + 1) * names.length) / n)));
}

/** Seconds from the first departure to the last arrival. */
export const shiftSpan = (s) => s.trips[s.trips.length - 1].arr - s.trips[0].dep;
