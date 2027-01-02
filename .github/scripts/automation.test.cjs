const { test } = require('node:test');
const assert = require('node:assert/strict');
const { validatePullRequest, checkPullRequest, isCompletedFallback, checkReleasePRs, selectDraft, publish, syncDevelop, updateNix } = require('./automation.cjs');
const { PRODUCTS } = require('./product.cjs');
PRODUCTS.rune.readVersion = () => '1.0.0';

const sha = 'a'.repeat(40);
const baseSha = 'b'.repeat(40);
const mergeSha = 'e'.repeat(40);
const repo = { owner: 'owner', repo: 'app' };
const context = { product: 'rune', repo, ref: 'refs/heads/main', sha, eventName: 'push', payload: { repository: { full_name: 'owner/app' } } };
const pr = (overrides = {}) => ({
  number: 12, state: 'open', mergeable: true, merge_commit_sha: mergeSha, title: 'feat(review): adiciona exportação', user: { login: 'owner' },
  base: { ref: 'develop', sha: baseSha, repo: { full_name: 'owner/app' } },
  head: { ref: 'feature/export', sha, repo: { full_name: 'owner/app' } }, ...overrides,
});

function fixture({ draft = true, assets, tagSha = sha, tag = 'v1.0.0' } = {}) {
  const calls = [];
  const outputs = {};
  const release = { id: 1, tag_name: tag, target_commitish: sha, draft };
  const installers = assets || ['linux.AppImage', 'setup.exe'].map(name => ({ name, size: 100, state: 'uploaded' }));
  const github = {
    rest: {
      repos: {
        listReleases: 'releases', listReleaseAssets: 'assets',
        getRelease: async () => ({ data: release }),
        getBranch: async ({ branch }) => ({ data: { commit: { sha: branch === 'main' ? 'c'.repeat(40) : 'd'.repeat(40) } } }),
        compareCommitsWithBasehead: async () => ({ data: { status: 'ahead', ahead_by: 1 } }),
        updateRelease: async data => { calls.push(['publish', data]); release.draft = false; },
      },
      git: {
        getCommit: async () => ({ data: { parents: [{ sha: baseSha }, { sha }] } }),
        getRef: async () => {
          if (!tagSha) throw Object.assign(new Error('not found'), { status: 404 });
          return { data: { object: { type: 'commit', sha: tagSha } } };
        },
        createRef: async data => calls.push(['tag', data]),
      },
      pulls: {
        get: async () => ({ data: pr({ head: { ref: 'main', sha: 'c'.repeat(40), repo: { full_name: 'owner/app' } } }) }),
        list: async () => ({ data: [] }),
        create: async data => { calls.push(['pr', data]); return { data: pr({ head: { ref: 'main' } }) }; },
      },
      actions: {
        createWorkflowDispatch: async data => calls.push(['ci', data]),
        listWorkflowRuns: async () => ({ data: { workflow_runs: [] } }),
      },
    },
    paginate: async endpoint => endpoint === 'releases' ? [release] : endpoint === 'assets' ? installers : [],
  };
  const core = { setOutput: (key, value) => { outputs[key] = value; } };
  return { github, core, context, calls, outputs, release };
}

test('PR titles carry semantic intent and main only accepts supported sources', () => {
  validatePullRequest(pr());
  validatePullRequest(pr({ title: 'feat!: altera formato' }));
  assert.throws(() => validatePullRequest(pr({ title: 'melhorias' })), /Conventional/);
  const main = { ref: 'main', repo: { full_name: 'owner/app' } };
  assert.throws(() => validatePullRequest(pr({ base: main })), /main recebe/);
  validatePullRequest(pr({ base: main, head: { ref: 'develop', repo: { full_name: 'owner/app' } } }));
  assert.throws(() => validatePullRequest(pr({ base: main, head: { ref: 'develop', repo: { full_name: 'fork/app' } } })), /main recebe/);
});

test('dispatched CI rejects a PR that advanced after dispatch', async () => {
  const f = fixture();
  f.github.rest.pulls.get = async () => ({ data: pr({ head: { sha: 'b'.repeat(40) } }) });
  await assert.rejects(checkPullRequest({ ...f, context: { ...context, eventName: 'workflow_dispatch', payload: { inputs: { pr_number: '12' } } } }), /PR mudou/);
});

const dispatchedContext = { ...context, eventName: 'workflow_dispatch', payload: { inputs: { pr_number: '12' } } };

test('dispatched PR CI selects the exact merge commit with the expected base and head', async () => {
  const f = fixture();
  f.github.rest.pulls.get = async () => ({ data: pr() });
  f.github.rest.git.getCommit = async ({ commit_sha }) => {
    assert.equal(commit_sha, mergeSha);
    return { data: { parents: [{ sha: baseSha }, { sha }] } };
  };
  assert.equal(await checkPullRequest({ ...f, context: dispatchedContext }), mergeSha);
});

test('dispatched PR CI refuses conflicting, pending, closed or external PRs', async () => {
  for (const overrides of [
    { mergeable: false },
    { mergeable: null },
    { merge_commit_sha: null },
    { state: 'closed' },
    { head: { ref: 'feature/export', sha, repo: { full_name: 'fork/app' } } },
  ]) {
    const f = fixture();
    f.github.rest.pulls.get = async () => ({ data: pr(overrides) });
    await assert.rejects(checkPullRequest({ ...f, context: dispatchedContext }), /conflitos|interno e aberto|PR aberto/);
  }
});

test('dispatched PR CI rejects a stale merge from either branch', async () => {
  for (const parents of [[sha], [baseSha, 'f'.repeat(40)], ['f'.repeat(40), sha]]) {
    const f = fixture();
    f.github.rest.pulls.get = async () => ({ data: pr() });
    f.github.rest.git.getCommit = async () => ({ data: { parents: parents.map(value => ({ sha: value })) } });
    await assert.rejects(checkPullRequest({ ...f, context: dispatchedContext }), /desatualizado/);
  }
});

test('push retains the event SHA and regular PR checks the exact integration parents', async () => {
  const f = fixture();
  assert.equal(await checkPullRequest(f), sha);
  f.github.rest.pulls.get = async () => ({ data: pr({ mergeable: null }) });
  const event = { ...context, sha: mergeSha, eventName: 'pull_request', payload: { pull_request: pr() } };
  assert.equal(await checkPullRequest({ ...f, context: event }), mergeSha);
  assert.equal(f.outputs.base_ref, baseSha);
  f.github.rest.git.getCommit = async () => ({ data: { parents: [{ sha: 'f'.repeat(40) }, { sha }] } });
  await assert.rejects(checkPullRequest({ ...f, context: event }), /desatualizado/);
  f.github.rest.pulls.get = async () => ({ data: pr({ base: { ...pr().base, sha: 'f'.repeat(40) } }) });
  await assert.rejects(checkPullRequest({ ...f, context: event }), /PR mudou/);
});

test('automatic dispatch fails if its expected base or head is stale', async () => {
  const f = fixture();
  f.github.rest.pulls.get = async () => ({ data: pr() });
  for (const inputs of [{ base_sha: 'f'.repeat(40), head_sha: sha }, { base_sha: baseSha, head_sha: 'f'.repeat(40) }]) {
    await assert.rejects(checkPullRequest({ ...f, context: {
      ...dispatchedContext, payload: { inputs: { pr_number: '12', ...inputs } },
    } }), /PR mudou/);
  }
});

test('bot PR CI dispatch works even if the version PR was not updated', async () => {
  const f = fixture();
  f.github.paginate = async () => [pr({ user: { login: 'github-actions[bot]' }, head: { ref: 'release-please--branches--main', sha, repo: { full_name: 'owner/app' } } })];
  await checkReleasePRs(f);
  assert.equal(f.calls[0][0], 'ci');
  assert.deepEqual(f.calls[0][1].inputs, { pr_number: '12', base_sha: baseSha, head_sha: sha });
});

test('bot PR CI dispatch is skipped when the head already has a live or successful run', async () => {
  for (const status of ['queued', 'in_progress']) {
    const f = fixture();
    f.github.paginate = async () => [pr({ user: { login: 'github-actions[bot]' }, head: { ref: 'release-please--branches--main', sha, repo: { full_name: 'owner/app' } } })];
    f.github.rest.actions.listWorkflowRuns = async () => ({ data: { workflow_runs: [{ display_title: `CI PR #12 ${baseSha} ${sha}`, status, conclusion: null }] } });
    await checkReleasePRs(f);
    assert.equal(f.calls.length, 0, status);
  }
  const passed = fixture();
  passed.github.paginate = async () => [pr({ user: { login: 'github-actions[bot]' }, head: { ref: 'release-please--branches--main', sha, repo: { full_name: 'owner/app' } } })];
  passed.github.rest.actions.listWorkflowRuns = async () => ({ data: { workflow_runs: [{ display_title: `CI PR #12 ${baseSha} ${sha}`, status: 'completed', conclusion: 'success' }] } });
  await checkReleasePRs(passed);
  assert.equal(passed.calls.length, 0, 'successful run already covers this head');
});

test('bot PR CI dispatch retries when every previous run failed', async () => {
  const f = fixture();
  f.github.paginate = async () => [pr({ user: { login: 'github-actions[bot]' }, head: { ref: 'release-please--branches--main', sha, repo: { full_name: 'owner/app' } } })];
  f.github.rest.actions.listWorkflowRuns = async () => ({ data: { workflow_runs: [{ display_title: `CI PR #12 ${baseSha} ${sha}`, status: 'completed', conclusion: 'failure' }] } });
  await checkReleasePRs(f);
  assert.equal(f.calls[0][0], 'ci');
});

test('same head but old base does not suppress bot dispatch', async () => {
  const f = fixture();
  f.github.paginate = async () => [pr({ user: { login: 'github-actions[bot]' }, head: { ref: 'release-please--branches--main', sha, repo: { full_name: 'owner/app' } } })];
  f.github.rest.actions.listWorkflowRuns = async () => ({ data: { workflow_runs: [{
    display_title: `CI PR #12 ${'f'.repeat(40)} ${sha}`, status: 'completed', conclusion: 'success',
  }] } });
  await checkReleasePRs(f);
  assert.equal(f.calls[0][0], 'ci');
});

test('queued fallback reuses only an exact successful natural PR run', async () => {
  const f = fixture();
  const ctx = { ...dispatchedContext, payload: { inputs: { pr_number: '12', base_sha: baseSha, head_sha: sha } } };
  const exact = `CI PR #12 ${baseSha} ${sha}`;
  for (const run of [
    { display_title: exact, event: 'workflow_dispatch', conclusion: 'success' },
    { display_title: exact, event: 'pull_request', conclusion: 'failure' },
    { display_title: `CI PR #12 ${'f'.repeat(40)} ${sha}`, event: 'pull_request', conclusion: 'success' },
  ]) {
    f.github.rest.actions.listWorkflowRuns = async () => ({ data: { workflow_runs: [run] } });
    assert.equal(await isCompletedFallback({ ...f, context: ctx }), false);
  }
  f.github.rest.actions.listWorkflowRuns = async () => ({ data: { workflow_runs: [{
    display_title: exact, event: 'pull_request', conclusion: 'success',
  }] } });
  assert.equal(await isCompletedFallback({ ...f, context: ctx }), true);
  assert.equal(await isCompletedFallback({ ...f, context: dispatchedContext }), false);
});

test('draft creates its tag once and retains the exact release commit', async () => {
  const f = fixture({ tagSha: undefined });
  // Explicitly simulate a missing reference.
  f.github.rest.git.getRef = async () => { throw Object.assign(new Error(), { status: 404 }); };
  await selectDraft(f, 'v1.0.0');
  assert.equal(f.outputs.sha, sha);
  assert.equal(f.outputs.should_release, 'true');
  assert.equal(f.calls.filter(([type]) => type === 'tag').length, 1);
});

test('retry uses existing tag and refuses mismatches or commits outside main', async () => {
  const f = fixture();
  await selectDraft({ ...f, context: { ...context, eventName: 'workflow_dispatch' } }, 'v1.0.0');
  assert.equal(f.calls.length, 0);
  await assert.rejects(selectDraft(fixture({ tagSha: 'b'.repeat(40) }), 'v1.0.0'), /outro commit/);
  f.github.rest.repos.compareCommitsWithBasehead = async () => ({ data: { status: 'diverged' } });
  await assert.rejects(selectDraft(f, 'v1.0.0'), /histórico/);
});

test('release ancestry uses the main branch SHA even when a tag is also named main', async () => {
  const f = fixture();
  f.github.rest.repos.compareCommitsWithBasehead = async ({ basehead }) => {
    assert.equal(basehead, `${sha}...${'c'.repeat(40)}`);
    return { data: { status: 'ahead' } };
  };
  await selectDraft(f, 'v1.0.0');
});

test('manual retry cannot invent a release or run from develop', async () => {
  const f = fixture();
  await assert.rejects(selectDraft({ ...f, context: { ...context, eventName: 'workflow_dispatch' } }, 'v9.9.9'), /existente/);
  await assert.rejects(selectDraft({ ...f, context: { ...context, ref: 'refs/heads/develop' } }, 'v1.0.0'), /main/);
});

test('missing installer or changed tag prevents publication', async () => {
  const f = fixture({ assets: [{ name: 'linux.AppImage', size: 1, state: 'uploaded' }] });
  await assert.rejects(publish(f, '1', 'v1.0.0', sha), /Instalador/);
  assert.equal(f.release.draft, true);
  await assert.rejects(publish(fixture({ tagSha: 'b'.repeat(40) }), '1', 'v1.0.0', sha), /mudou/);
});

test('complete installers publish once; a retry does not republish', async () => {
  const f = fixture();
  await publish(f, '1', 'v1.0.0', sha);
  await publish(f, '1', 'v1.0.0', sha);
  assert.equal(f.calls.filter(([type]) => type === 'publish').length, 1);
});

test('published release retry resumes synchronization without rebuilding', async () => {
  const f = fixture({ draft: false });
  await selectDraft({ ...f, context: { ...context, eventName: 'workflow_dispatch' } }, 'v1.0.0');
  assert.equal(f.outputs.should_release, 'false');
  assert.equal(f.outputs.published, 'true');
});

test('synchronization reuses its open PR and dispatches CI', async () => {
  const f = fixture();
  f.github.rest.repos.compareCommitsWithBasehead = async ({ basehead }) => {
    assert.equal(basehead, `${'d'.repeat(40)}...${'c'.repeat(40)}`);
    return { data: { ahead_by: 1 } };
  };
  f.github.rest.pulls.list = async () => ({ data: [pr({ head: { ref: 'main' } })] });
  await syncDevelop(f);
  assert.deepEqual(f.calls.map(([type]) => type), ['ci']);
  f.github.rest.repos.compareCommitsWithBasehead = async () => ({ data: { ahead_by: 0 } });
  await syncDevelop(f);
  assert.equal(f.calls.length, 1);
});

test('synchronization opens a cumulative history PR and dispatches its current head', async () => {
  const f = fixture();
  await syncDevelop(f);
  assert.deepEqual(f.calls.map(([type]) => type), ['pr', 'ci']);
  const created = f.calls[0][1];
  assert.equal(created.head, 'main');
  assert.equal(created.base, 'develop');
  assert.match(created.body, /todo o histórico exclusivo/);
  assert.match(created.body, /Create a merge commit/);
  assert.equal(f.calls[1][1].ref, 'main');
});

test('synchronization keeps the PR but fails on conflicts or a moving main', async () => {
  for (const overrides of [
    { mergeable: false },
    { head: { ref: 'main', sha: 'f'.repeat(40) } },
  ]) {
    const f = fixture();
    f.github.rest.pulls.get = async () => ({ data: pr({ head: { ref: 'main', sha: 'c'.repeat(40) }, ...overrides }) });
    await assert.rejects(syncDevelop(f), /conflitos|main mudou/);
    assert.deepEqual(f.calls.map(([type]) => type), ['pr']);
  }
});

test('Rune draft selection reads the root Cargo.toml and keeps the immutable commit', async () => {
  const f = fixture({ tagSha: undefined, tag: 'v3.0.0' });
  f.github.rest.git.getRef = async () => { throw Object.assign(new Error('missing'), { status: 404 }); };
  await selectDraft(f, undefined, {
    product: PRODUCTS.rune,
    readVersion: () => '3.0.0',
  });
  assert.equal(f.outputs.tag, 'v3.0.0');
  assert.equal(f.outputs.sha, sha);
  assert.equal(f.outputs.should_release, 'true');
  assert.equal(f.calls.filter(([type]) => type === 'tag').length, 1);
});

test('Rune publication requires AppImage and NSIS but no feed or signatures', async () => {
  const installers = ['EngineRoom.AppImage', 'EngineRoom.Installer.exe']
    .map(name => ({ name, size: 100, state: 'uploaded' }));
  const f = fixture({ assets: installers });
  await publish(f, '1', 'v1.0.0', sha, { product: PRODUCTS.rune });
  assert.equal(f.calls.filter(([type]) => type === 'publish').length, 1);

  const stale = fixture({ assets: [...installers, { name: 'latest.json', size: 100, state: 'uploaded' }] });
  await assert.rejects(publish(stale, '1', 'v1.0.0', sha, { product: PRODUCTS.rune }), /updater/);
  assert.equal(stale.release.draft, true);
});

test('Rune prerelease does not select a draft during the transition', async () => {
  const f = fixture();
  await selectDraft(f, undefined, {
    product: PRODUCTS.rune,
    readVersion: () => '3.0.0-alpha.3',
  });
  assert.equal(f.outputs.should_release, 'false');
  assert.equal(f.calls.length, 0);
});

function nixFixture({ version = '1.0.0', name = 'engineroom-rune_1.1.0_x86_64.AppImage', digest = `sha256:${'1'.repeat(64)}`, branchExists = false, prs = [] } = {}) {
  const f = fixture();
  const main = 'c'.repeat(40);
  const files = { [main]: `${JSON.stringify({ version, sha256: '1'.repeat(64) }, null, 2)}\n` };
  const branch = 'hotfix/nix-v1.1.0';
  if (branchExists) files[branch] = files[main];
  Object.assign(f.github.rest.repos, {
    getLatestRelease: async () => ({ data: { tag_name: 'v1.1.0', html_url: 'https://example.test/v1.1.0', assets: [{ name, digest }] } }),
    getContent: async ({ ref }) => ({ data: { sha: `blob-${ref}`, content: Buffer.from(files[ref]).toString('base64') } }),
    createOrUpdateFileContents: async data => {
      f.calls.push(['file', data]);
      files[data.branch] = Buffer.from(data.content, 'base64').toString('utf8');
    },
  });
  f.github.rest.git.getRef = async () => {
    if (!files[branch]) throw Object.assign(new Error('missing'), { status: 404 });
    return { data: {} };
  };
  f.github.rest.git.createRef = async data => { f.calls.push(['branch', data]); files[branch] = files[main]; };
  f.github.rest.pulls.list = async () => ({ data: prs });
  f.github.rest.pulls.get = async () => ({ data: pr({ head: { ref: branch, sha } }) });
  return { ...f, files, branch };
}

test('a release opens a Nix PR pinned to the published AppImage and runs its CI', async () => {
  const f = nixFixture();
  await updateNix(f);
  assert.deepEqual(f.calls.map(([type]) => type), ['branch', 'file', 'pr', 'ci']);
  assert.equal(f.calls[0][1].sha, 'c'.repeat(40));
  assert.deepEqual(JSON.parse(f.files[f.branch]), { version: '1.1.0', sha256: '1'.repeat(64) });
  const created = f.calls[2][1];
  assert.equal(created.base, 'main');
  validatePullRequest(pr({ title: created.title, base: { ref: 'main', repo: { full_name: 'owner/app' } }, head: { ref: created.head, repo: { full_name: 'owner/app' } } }));
  assert.equal(f.calls[3][1].ref, f.branch);
});

test('Nix update resumes a partial run and skips a version already on main', async () => {
  const resumed = nixFixture({ branchExists: true, prs: [pr()] });
  await updateNix(resumed);
  assert.deepEqual(resumed.calls.map(([type]) => type), ['file', 'ci']);

  const current = nixFixture({ version: '1.1.0' });
  await updateNix(current);
  assert.equal(current.calls.length, 0);
});

test('Nix update rejects a release without the expected AppImage or its hash', async () => {
  for (const options of [{ name: 'other.AppImage' }, { digest: null }]) {
    const f = nixFixture(options);
    await assert.rejects(updateNix(f), /SHA-256/);
    assert.equal(f.calls.length, 0);
  }
});

test('publish verifies both uploaded digests and never uploads to a published release', async t => {
  const fs = require('node:fs');
  const { join } = require('node:path');
  const { createHash } = require('node:crypto');
  const dir = fs.mkdtempSync(join(require('node:os').tmpdir(), 'rune-release-'));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const assets = [];
  for (const [platform, name] of [['linux', 'linux.AppImage'], ['windows', 'setup.exe']]) {
    fs.mkdirSync(join(dir, platform));
    fs.writeFileSync(join(dir, platform, name), name);
    assets.push({ name, size: name.length, state: 'uploaded',
      digest: 'sha256:' + createHash('sha256').update(name).digest('hex') });
  }
  const f = fixture({ assets });
  let uploads = 0;
  const options = { installerDir: dir, run(command, args) {
    assert.equal(command, 'gh');
    assert.deepEqual(args, ['release', 'upload', 'v1.0.0', '--clobber',
      join(dir, 'linux/linux.AppImage'), join(dir, 'windows/setup.exe')]);
    uploads++;
  } };
  const retry = () => publish(f, '1', 'v1.0.0', sha, options);
  const duplicate = join(dir, 'windows/other.exe');
  fs.writeFileSync(duplicate, 'old');
  await assert.rejects(retry(), /Esperado um instalador/);
  assert.equal(uploads, 0);
  fs.unlinkSync(duplicate);
  const digest = assets[1].digest;
  assets[1].digest = assets[0].digest;
  await assert.rejects(retry(), /SHA-256.*setup.exe/);
  assert.equal(f.release.draft, true);
  assets[1].digest = digest;
  await retry();
  await retry();
  assert.equal(uploads, 2);
  assert.equal(f.release.draft, false);
});
