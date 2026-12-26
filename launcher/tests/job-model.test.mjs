import assert from 'node:assert/strict';
import test from 'node:test';
import { companyTours, offers, shareLines, shiftSpan } from '../ui/js/pages/job-model.js';

const trip = (index, dep, arr, terminus = 'B') => ({ index, from: 'A', terminus, departure: dep * 3600, arrival: arr * 3600 });
const tour = (number, trips, runs = true) => ({ number, runs, trips });
const line = (name, tours, user_allowed = true) => ({ name, user_allowed, termini: [], tours });
const day = (from) => [trip(1, from, from + 0.2, 'Depot'), ...[1, 2, 3, 4, 5].map((k) => trip(k + 1, from + k, from + k + 0.8))];
const lines = [
  line('1', [tour('1', day(5)), tour('2', day(6)), tour('9', day(7), false)]),
  line('2', [tour('1', day(8))]),
  line('10', [tour('1', day(9))]),
  line('X', [tour('1', day(9))], false),
];
const skip = (x) => x.terminus === 'Depot';

test('a company offers only its own lines that run that day', () => {
  assert.deepEqual(companyTours(lines, { lines: ['1', 'X'] }).map((x) => x.tour.number), ['1', '2']);
  for (const s of offers(lines, { lines: ['2'] }, { count: 9, skip })) assert.equal(s.line, '2');
  assert.deepEqual(offers(lines, { lines: ['7'] }), []);
});

test('shifts have the length asked for, no depot runs, and stay the same for a day', () => {
  const company = { lines: ['1', '2', '10'] };
  const a = offers(lines, company, { length: 2, count: 3, seed: 'c|2024-05-01', skip });
  assert.equal(a.length, 3);
  assert.ok(a.every((s) => s.trips.length === 2 && s.trips.every((x) => x.to !== 'Depot' && x.index > 1)));
  assert.equal(new Set(a.map((s) => `${s.line}/${s.tour}`)).size, 3, 'different tours first');
  assert.deepEqual(a, offers(lines, company, { length: 2, count: 3, seed: 'c|2024-05-01', skip }));
  const days = [...Array(10).keys()].map((d) => JSON.stringify(offers(lines, company, { count: 2, seed: `c|${d}`, skip })));
  assert.ok(new Set(days).size > 3, 'other days, other shifts');
  const whole = offers(lines, company, { length: 0, count: 9, seed: 'x', skip });
  assert.ok(whole.every((s) => s.trips.length === 5));
  assert.equal(shiftSpan(whole[0]), 4.8 * 3600);
  // (a tour shorter than the length is offered whole)
  const short = [line('1', [tour('1', [trip(1, 9, 10)])])];
  assert.equal(offers(short, { lines: ['1'] }, { length: 4 })[0].trips.length, 1);
});

test('the lines are shared out once each, in their order', () => {
  assert.deepEqual(shareLines(lines, 3), [['1'], ['2'], ['10']]);
  assert.deepEqual(shareLines(lines, 2), [['1'], ['2', '10']]);
  assert.deepEqual(shareLines(lines.slice(0, 1), 3), [['1']]);
  assert.deepEqual(shareLines(null), []);
});
