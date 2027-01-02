// What a visitor has chosen, and the address that says so. It takes the league's data
// and addresses, and returns links and names: no DOM, no browser history and no state,
// so tests can call it directly.

const exploreRoot = '/explore';

// `common` is Explore's common data file. `defaultTeamSeason(nonPenalty)` is the season
// that a team view has without one, on that basis.
export function createSelections(common, defaultTeamSeason) {
  const {defaults} = common;
  // The view registry (publisher/src/build/explore/views.rs): views in tab
  // order, by group, with the selection rules that pages follow too.
  const viewGroups = common.views;
  const views = new Map(viewGroups.flatMap(group => group.views.map(view => [view.key, {...view, group: group.key}])));
  // A rule matches when any alternative does: every named parameter, or the
  // view's default for a blank one, is an allowed value.
  const ruleMatches = (rule, params, viewDefaults = {}) => (rule || []).some(alternative =>
    Object.entries(alternative).every(([name, allowed]) => allowed.includes(params.get(name) || viewDefaults[name] || '')));
  const defaultView = viewGroups[0].views[0].key;
  const requestedView = params => params.get('view') || defaultView;
  // Each view has its own page, /explore/<slug>, with the default view at
  // bare /explore. A team view's page names its team after the slug, and Head
  // to head's its opponent after that; Compare teams' and Match by match's
  // pages end with a season other than the current one (`address` in
  // publisher/src/build/explore/page.rs).
  // Every other choice goes in the fragment, without defaults. The script
  // keeps them all as URLSearchParams, with the view, teams and season as
  // `view`, `team`, `opponent` and `season`, and converts only at the URL
  // boundary: paramsOf reads a URL and its history state, linkParts writes
  // them.
  const slugViews = new Map([...views.values()].filter(view => view.slug).map(view => [view.slug, view.key]));
  const teamSlugs = common.teams || {};
  const slugTeams = new Map(Object.entries(teamSlugs).map(([id, slug]) => [slug, id]));
  const teamParams = ['team', 'opponent'];
  // The view, teams and season a path names.
  const pathSelection = pathname => {
    const parts = pathname.slice(exploreRoot.length).split('/').filter(Boolean);
    let key = slugViews.get(parts[0]);
    if (key) parts.shift(); else key = defaultView;
    const season = views.get(key).seasonSegment && /^\d{4}$/.test(parts.at(-1) || '') ? parts.pop() : '';
    return {view: key, teams: parts.map(part => slugTeams.get(decodeURIComponent(part))), season};
  };
  // The path wins over the fragment, and history state fills in what the
  // link leaves out: table sorts, defaults and choices the view hides.
  const paramsOf = (url, state) => {
    const params = new URLSearchParams();
    new URLSearchParams(url.hash.slice(1)).forEach((value, name) => { if (value && name !== 'view') params.append(name, value); });
    const path = pathSelection(url.pathname);
    params.set('view', path.view);
    path.teams.forEach((id, index) => { if (id) params.set(teamParams[index], id); });
    if (path.season) params.set('season', path.season);
    const kept = new URLSearchParams(state?.explore || '');
    new Set(kept.keys()).forEach(name => { if (!params.has(name)) kept.getAll(name).forEach(value => params.append(name, value)); });
    return params;
  };
  // The teams a selection's page names in its path: each in turn while it is
  // one team with a slug.
  const pathTeams = params => {
    const ids = [];
    for (const name of teamParams.slice(0, views.get(requestedView(params))?.teamSegments || 0)) {
      const values = params.getAll(name);
      if (values.length !== 1 || !teamSlugs[values[0]]) break;
      ids.push(values[0]);
    }
    return ids;
  };
  // Match by match's charts that open unsmoothed, since only that shows each match, have a
  // smoothing of their own. The others share one.
  const ownSmoothing = {comebacks: 'comebacks-smoothing', passes: 'passes-smoothing'};
  const smoothingParams = ['smoothing', ...Object.values(ownSmoothing)];
  const smoothingParam = params => ownSmoothing[params.get('trend-view')] || 'smoothing';
  const sortParams = [...views.values()].flatMap(view => view.sortParams || []);
  // The choices each view reads, with the defaults its link omits. A team or
  // season default depends on the page and basis. Another view's choices stay
  // out of the link but carry across views in history state.
  const viewChoices = {
    teams: {season: '', display: 'chart', measure: 'difference', units: 'per-match', 'quadrant-data': 'goals', 'passes-show': 'share', 'passes-data': 'xg'},
    'team-rankings': {team: '', season: '', units: 'per-match'},
    'season-trend': {team: '', season: '', 'trend-view': 'balance', series: 'both', 'average-series': 'goals', 'average-reference': 'league', smoothing: '5', 'comebacks-smoothing': 'none', 'passes-smoothing': 'none', opponents: ''},
    'team-history': {team: '', measure: 'difference', series: 'both', context: 'off'},
    'head-to-head': {team: '', opponent: '', 'h2h-series': 'actual'},
    trend: {metric: 'compare'},
    distribution: {'distribution-bin': 'all'},
    parity: {season: '', 'parity-series': 'actual'},
    thresholds: {'threshold-outcome': 'playoffs', 'threshold-season': defaults.defaultThresholdSeason},
    'team-seasons': {'team-seasons-measure': 'points', 'team-seasons-display': 'ranking', 'team-seasons-rank-by': 'actual'},
    matches: {'matches-measure': 'edge', 'matches-season': 'all'},
  };
  // Team-seasons' measures of who led, which have no expected values.
  const leadMeasures = ['won-from-behind', 'dropped-from-ahead'];
  // Season by season's measures of a team's passes, which have none either.
  const passingMeasures = ['share', 'final-third', 'completion'];
  // Whether a selection shows only points, which have no basis.
  const isPointsOnly = params => {
    const view = views.get(requestedView(params));
    return Boolean(view) && ruleMatches(view.pointsOnly, params, view.defaults);
  };
  const wantsNonPenalty = params => params.get('penalties') === 'exclude' && !isPointsOnly(params);
  // The season a selection without one has, on the basis it draws.
  const defaultSeasonFor = params => requestedView(params) === 'parity' ? defaults.defaultParitySeason : defaultTeamSeason(wantsNonPenalty(params));
  // A selection's link (its path and fragment) and the history state that
  // keeps what the link leaves out. The current view's table sort goes only
  // in the state; another view's is dropped.
  const linkParts = selection => {
    const params = new URLSearchParams([...new URLSearchParams(selection)].filter(([, value]) => value));
    const key = views.has(requestedView(params)) ? requestedView(params) : defaultView;
    const view = views.get(key);
    const kept = new URLSearchParams();
    const keep = name => { params.getAll(name).forEach(value => kept.append(name, value)); params.delete(name); };
    // Penalties stay on across views but leave the link where they mean nothing.
    if (params.get('penalties') !== 'exclude') params.delete('penalties');
    else if (isPointsOnly(params)) keep('penalties');
    const choices = viewChoices[key] || {};
    new Set(params.keys()).forEach(name => {
      if (['view', 'penalties'].includes(name)) return;
      if (sortParams.includes(name)) { if (view.sortParams?.includes(name)) keep(name); else params.delete(name); return; }
      // A link names only the smoothing in use.
      if (smoothingParams.includes(name) && name !== smoothingParam(params)) { keep(name); return; }
      // These have no expected values, so the choices about them do nothing.
      if (leadMeasures.includes(params.get('team-seasons-measure')) && ['team-seasons-display', 'team-seasons-rank-by'].includes(name)) { keep(name); return; }
      // Nor do a team's passes.
      if (key === 'team-history' && passingMeasures.includes(params.get('measure')) && name === 'series') { keep(name); return; }
      const fallback = name === 'season' ? defaultSeasonFor(params) : choices[name];
      if (!Object.hasOwn(choices, name) || params.get(name) === fallback) keep(name);
    });
    // Match by match names its team before a season.
    if (view.seasonSegment && view.teamSegments && params.has('season') && !params.has('team')) params.set('team', defaults.defaultHistoryTeam);
    const teams = pathTeams(params);
    teams.forEach((_, index) => params.delete(teamParams[index]));
    const season = view.seasonSegment && teams.length === (view.teamSegments || 0) ? params.get('season') || '' : '';
    if (season) params.delete('season');
    params.delete('view');
    const path = [view.slug, ...teams.map(id => encodeURIComponent(teamSlugs[id])), encodeURIComponent(season)].filter(Boolean).map(part => `/${part}`).join('');
    const fragment = params.toString();
    return {href: `${exploreRoot}${path}${fragment ? `#${fragment}` : ''}`, state: kept.size ? {explore: kept.toString()} : null, teams, season};
  };
  const hrefFor = selection => linkParts(selection).href;
  // A page's <title>: a team's page names its team, a Head to head pair's
  // both teams, and a season page its season, as each page's own
  // <title> does.
  const documentTitleFor = params => {
    const view = views.get(requestedView(params));
    const {teams, season} = linkParts(params);
    const names = teams.map(id => common.teamNames?.[id]);
    let title;
    if (season && names[0] && view.teamSeasonTitle) title = view.teamSeasonTitle.replace('{1}', names[0]).replace('{2}', season);
    else if (season && view.seasonTitle) title = view.seasonTitle.replace('{1}', season);
    else if (names.length > 1 && names[1] && view.pairTitle) title = view.pairTitle.replace('{1}', names[0]).replace('{2}', names[1]);
    else if (names[0] && view.teamTitle) title = view.teamTitle.replace('{1}', names[0]);
    else return view.title;
    return [...title + common.titleSuffix].length <= common.maxTitleLength ? title + common.titleSuffix : title;
  };
  const isExplorePath = pathname => !pathname.startsWith(`${exploreRoot}/data/`)
    && (pathname === exploreRoot || pathname.startsWith(`${exploreRoot}/`));
  return {views, viewGroups, viewChoices, leadMeasures, defaultView, requestedView, smoothingParam, ruleMatches, isPointsOnly, wantsNonPenalty,
    paramsOf, linkParts, hrefFor, documentTitleFor, isExplorePath};
}
