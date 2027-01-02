const { test } = require('node:test');
const assert = require('node:assert/strict');
const { reuseChecks, validationMarker } = require('./ci-reuse.cjs');

const plan = { desktop: true, nix: false, perf: false, installers: false };
const full = { ...plan, perf: true, installers: true };
function fixture() {
  const source = { number: 12, merged_at: 'today', merge_commit_sha: 'merge',
    base: { ref: 'develop', sha: 'base' }, head: { sha: 'head' } };
  const context = { eventName: 'push', ref: 'refs/heads/develop', sha: 'merge', payload: { before: 'base' } };
  const step = { name: validationMarker(12, 'base', 'tree', full), conclusion: 'success' };
  const run = { event: 'pull_request', conclusion: 'success', id: 1 };
  const actions = {
    listWorkflowRuns: async () => ({ data: { workflow_runs: [run] } }),
    listJobsForWorkflowRun: async () => ({ data: { jobs: [
      { name: 'CI passed', conclusion: 'success', steps: [step] },
    ] } }),
  };
  const github = { rest: { actions,
    repos: { listPullRequestsAssociatedWithCommit: async () => ({ data: [source] }) },
    git: { getCommit: async () => ({ data: { tree: { sha: 'tree' } } }) },
  } };
  return { context, github, source, step, run, core: { info() {}, warning() {} } };
}

test('develop reuses the tested integration tree even with a new merge SHA', async () => {
  assert.equal(await reuseChecks(fixture(), plan), true);
  const f = fixture();
  f.run.event = 'workflow_dispatch';
  f.step.name = validationMarker(12, 'base', 'tree', plan);
  assert.equal(await reuseChecks(f, plan), true);
});

test('direct pushes, stale results and unavailable evidence require checks', async () => {
  for (const change of [
    f => { f.source.merged_at = null; },
    f => { f.source.merge_commit_sha = 'other'; },
    f => { f.context.payload.before = 'new-base'; },
    f => { f.step.name = validationMarker(12, 'base', 'different', full); },
    f => { f.step.name = validationMarker(12, 'base', 'tree', { ...plan, desktop: false }); },
    f => { f.step.name = validationMarker(12, 'base', 'tree', { ...plan, nix: true }); },
    f => { f.step.conclusion = 'skipped'; },
    f => { f.run.conclusion = 'failure'; },
    f => { f.run.event = 'push'; },
    f => { f.github.rest.actions.listWorkflowRuns = async () => { throw new Error('offline'); }; },
  ]) {
    const f = fixture();
    change(f);
    assert.equal(await reuseChecks(f, plan), false);
  }
});

test('edits require the same coverage and synchronize always validates', async () => {
  const f = fixture();
  f.context.eventName = 'pull_request';
  f.context.payload = { action: 'edited', pull_request: f.source };
  assert.equal(await reuseChecks(f, full), true);
  f.step.name = validationMarker(12, 'base', 'tree', plan);
  assert.equal(await reuseChecks(f, full), false);
  f.context.payload.action = 'synchronize';
  assert.equal(await reuseChecks(f, plan), false);
});
