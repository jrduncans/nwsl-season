// Numeric venue summaries and formatting for Margins, Goals vs xG, and Comebacks and leads.
// Both renderers consume the common match values and explicit goal coverage.
(() => {
  const measure = Object.freeze({scored: 0, allowed: 1, margin: 2, points: 3, won: 4, dropped: 5});
  const goals = row => row.goalsCovered ? [row.values[measure.scored].actual, row.values[measure.allowed].actual] : [null, null];
  const xg = row => [row.values[measure.scored].expected, row.values[measure.allowed].expected];
  const margin = values => values.some(value => value === null) ? null : values[0] - values[1];
  const goalMargin = row => margin(goals(row)), xgMargin = row => margin(xg(row));
  function summarize(matches) {
    return ['All', 'Home', 'Away'].map(label => {
      const tile = {label, played: 0, wins: 0, draws: 0, losses: 0, points: 0, goalsCovered: 0, xgCovered: 0, goalsFor: 0, goalsAgainst: 0, xgFor: 0, xgAgainst: 0};
      matches.filter(row => label === 'All' || row.venue === label).forEach(row => {
        tile.played++;
        // An opponent-adjusted row's points are shifted; the record is official.
        const points = (row.official || row).values[measure.points].actual;
        tile.points += points;
        tile[points === 3 ? 'wins' : points === 1 ? 'draws' : 'losses']++;
        if (row.goalsCovered) {
          tile.goalsCovered++; const [scored, allowed] = goals(row);
          tile.goalsFor += scored; tile.goalsAgainst += allowed;
        }
        const [scored, allowed] = xg(row);
        if (scored !== null && allowed !== null) {
          tile.xgCovered++; tile.xgFor += scored; tile.xgAgainst += allowed;
        }
      });
      return tile;
    });
  }
  // Adjusted tiles total opponent-adjusted goals and xG, which are not whole;
  // the record and points stay official.
  function format(tile, {nonPenalty, xgLabel, adjusted = false}, unit = 'match') {
    // A true minus sign, as in explore.js; adjusted totals can fall below zero.
    const fixed = value => value.toFixed(2).replace(/^-(?![0.]*$)/, '\u2212').replace(/^-/, ''), n = tile.played, noun = unit === 'match' ? 'matches' : 'meetings';
    // Adjusted lines keep the official wording, so toggling never wraps a line.
    const totals = adjusted ? `${fixed(tile.goalsFor)}–${fixed(tile.goalsAgainst)}` : `${tile.goalsFor}–${tile.goalsAgainst}`;
    return {label: tile.label,
      record: `${tile.wins}–${tile.draws}–${tile.losses}`,
      recordLabel: `${tile.wins} wins, ${tile.draws} draws, ${tile.losses} losses`,
      rate: `${n ? fixed(tile.points / n) : '—'} pts/match`,
      goals: nonPenalty && !tile.goalsCovered ? 'Goals unavailable' : `${totals} ${nonPenalty ? 'np goals' : 'goals'}`,
      coverage: nonPenalty && tile.goalsCovered < n ? `${tile.goalsCovered}/${n} with split` : '',
      xg: !n ? `No ${noun}` : tile.xgCovered === n ? `${fixed(tile.xgFor)}–${fixed(tile.xgAgainst)} ${xgLabel}` : `${xgLabel} incomplete`,
      xgCoverage: !n || tile.xgCovered < n ? `${xgLabel} ${tile.xgCovered}/${n} ${noun}` : '',
      matches: `${n} ${n === 1 ? unit : noun}`};
  }
  function formatGoalGap(tile, {nonPenalty, xgLabel}, unit) {
    const noun = unit === 'match' ? 'matches' : 'meetings', n = tile.played;
    if (!n) return {label: tile.label, empty: `No ${noun}`, sides: [], coverage: '', splitCoverage: ''};
    // Heading, totals and gap stay separate so narrow tiles wrap between them.
    const sides = [tile.goalsFor, tile.goalsAgainst].map((actual, side) => {
      // The value line and panel titles carry the basis, so headings stay short.
      const heading = side ? 'Allowed' : 'Scored';
      if (tile.goalsCovered !== n) return {heading, value: nonPenalty ? 'Non-penalty goals incomplete' : 'Goals incomplete', gap: ''};
      if (tile.xgCovered !== n) return {heading, value: String(actual), gap: `${xgLabel} incomplete`};
      const expected = side ? tile.xgAgainst : tile.xgFor, gap = actual - expected;
      return {heading, value: `${actual} vs ${expected.toFixed(2)} ${xgLabel}`,
        gap: Math.abs(gap) < .005 ? 'matched expected' : `${Math.abs(gap).toFixed(2)} ${gap < 0 ? 'below' : 'above'}`};
    });
    return {label: tile.label, empty: '', sides,
      coverage: tile.xgCovered < n ? `${tile.xgCovered} of ${n} ${noun} with ${xgLabel}` : '',
      splitCoverage: nonPenalty && tile.goalsCovered < n ? `${tile.goalsCovered} of ${n} ${noun} with penalty split` : ''};
  }
  // Points won from behind and dropped from ahead, or nulls when who led is unknown.
  // `led` is whether the team was ahead at any time, then whether its opponent was.
  function leadPoints(points, led) {
    if (!led) return [null, null];
    const [ahead, behind] = led;
    return [behind ? points : 0, ahead ? {3: 0, 1: 2, 0: 3}[points] : 0];
  }
  // Whether it trailed and lost, and whether it led and won, which change no points.
  function leadMarks(points, led) {
    const [ahead, behind] = led || [];
    return [!!behind && points === 0, !!ahead && points === 3];
  }
  const counted = (points, text) => `${points} point${points === 1 ? '' : 's'} ${text}`;
  // What happened in a match, as sentences.
  function leadStory(points, led) {
    if (!led) return ['Who led isn’t known yet'];
    const [ahead, behind] = led, [won, dropped] = leadPoints(points, led);
    const ended = {3: 'won', 1: 'drew', 0: 'lost'}[points], story = [];
    if (won) story.push(`Fell behind, then ${ended}: ${counted(won, 'won from behind')}`);
    if (dropped) story.push(`Led, then ${ended}: ${counted(dropped, 'dropped from ahead')}`);
    if (!story.length) story.push(ahead ? 'Led and won' : behind ? 'Fell behind and lost' : 'Never led or trailed');
    return story;
  }
  function summarizeLeads(matches) {
    return ['All', 'Home', 'Away'].map(label => {
      const rows = matches.filter(row => label === 'All' || row.venue === label), known = rows.filter(row => row.led);
      const total = index => known.reduce((sum, row) => sum + row.values[index].actual, 0);
      return {label, played: rows.length, known: known.length, won: total(measure.won), dropped: total(measure.dropped),
        led: known.filter(row => row.led[0]).length, trailed: known.filter(row => row.led[1]).length};
    });
  }
  window.NWSLMargins = Object.freeze({measure, goals, xg, goalMargin, xgMargin, summarize, format, formatGoalGap, leadPoints, leadMarks, leadStory, summarizeLeads});
})();
