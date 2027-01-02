const products = require('./product.cjs');

const TITLE = /^(feat|fix|perf|docs|refactor|test|build|ci|chore|revert)(\([^\r\n()]+\))?!?: \S[^\r\n]*$/;
const TAG = /^v(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/;
const SHA = /^[a-f0-9]{40}$/;

function validatePullRequest(pr) {
  if (!TITLE.test(pr.title)) {
    throw new Error('Use Conventional Commits no título: feat: ..., fix: ..., chore: ...');
  }
  const internal = pr.head.repo?.full_name === pr.base.repo.full_name;
  if (pr.base.ref === 'main' && !(
    internal && (pr.head.ref === 'develop' || pr.head.ref.startsWith('hotfix/') ||
      (pr.user.login === 'github-actions[bot]' && pr.head.ref.startsWith('release-please--')))
  )) {
    throw new Error('main recebe develop, hotfix/* ou o PR de versão do Release Please.');
  }
}

async function checkPullRequest({ github, context, core }) {
  const number = context.payload.pull_request?.number || Number(context.payload.inputs?.pr_number);
  if (!number) return context.sha;
  const { data: pr } = await github.rest.pulls.get({ ...context.repo, pull_number: number });
  validatePullRequest(pr);
  await require('./release-policy.cjs').checkReleaseVersion({ github, context }, pr, products.resolveProduct(context));
  if (pr.state !== 'open') throw new Error('O CI exige um PR aberto.');

  let ref = context.sha;
  if (context.eventName === 'workflow_dispatch') {
    const expected = context.payload.inputs;
    if (pr.head.sha !== context.sha || (expected.head_sha && expected.head_sha !== pr.head.sha) ||
        (expected.base_sha && expected.base_sha !== pr.base.sha)) {
      throw new Error('O PR mudou: execute CI novamente na branch atual.');
    }
    if (pr.head.repo?.full_name !== pr.base.repo.full_name) {
      throw new Error('O CI manual de PR exige um PR interno e aberto.');
    }
    if (pr.mergeable !== true || !SHA.test(pr.merge_commit_sha || '')) {
      throw new Error('O PR tem conflitos ou seu merge ainda não foi calculado. Resolva os conflitos ou execute CI novamente.');
    }
    ref = pr.merge_commit_sha;
  } else if (context.eventName === 'pull_request') {
    const event = context.payload.pull_request;
    if (event.head.sha !== pr.head.sha || event.base.sha !== pr.base.sha ||
        event.base.ref !== pr.base.ref) {
      throw new Error('O PR mudou: execute CI novamente na branch atual.');
    }
  } else {
    throw new Error('Evento de CI de PR desconhecido.');
  }
  const { data: merge } = await github.rest.git.getCommit({ ...context.repo, commit_sha: ref });
  const parents = merge.parents.map(parent => parent.sha);
  if (parents.length !== 2 || parents[0] !== pr.base.sha || parents[1] !== pr.head.sha) {
    throw new Error('O merge do PR está desatualizado: execute CI novamente.');
  }
  core?.setOutput('base_ref', pr.base.sha);
  // Test the immutable integration commit, not just the head.
  return ref;
}

// Run names identify both parents, not just the PR head. A successful run on
// an older base must never suppress validation of a new integration.
function ciRunName(pr) {
  return `CI PR #${pr.number} ${pr.base.sha} ${pr.head.sha}`;
}

async function matchingRuns(github, repo, pr) {
  const { data } = await github.rest.actions.listWorkflowRuns({
    ...repo, workflow_id: 'ci.yml', head_sha: pr.head.sha, per_page: 100,
  });
  return (data.workflow_runs || []).filter(run => run.display_title === ciRunName(pr));
}

async function isCompletedFallback({ github, context }) {
  // A queued automatic dispatch can start after the natural PR run finishes.
  // Policy has already checked the current title, base and head. Only reuse
  // an exact successful natural run, never an arbitrary same-head status.
  const input = context.payload.inputs || {};
  if (context.eventName !== 'workflow_dispatch' || !input.pr_number ||
      !SHA.test(input.base_sha || '') || !SHA.test(input.head_sha || '')) return false;
  const pr = { number: input.pr_number, base: { sha: input.base_sha }, head: { sha: input.head_sha } };
  return (await matchingRuns(github, context.repo, pr)).some(run =>
    run.event === 'pull_request' && run.conclusion === 'success');
}

async function dispatchCI(github, repo, pr) {
  const existing = await matchingRuns(github, repo, pr);
  if (existing.some(run => run.status === 'queued' || run.status === 'in_progress' ||
      run.status === 'requested' || run.conclusion === 'success')) return;
  await github.rest.actions.createWorkflowDispatch({
    ...repo, workflow_id: 'ci.yml', ref: pr.head.ref,
    inputs: {
      pr_number: String(pr.number), base_sha: pr.base.sha, head_sha: pr.head.sha,
    },
  });
}

async function checkReleasePRs({ github, context }) {
  // Query open PRs even when Release Please reports no change, so failed dispatches can be retried.
  const prs = await github.paginate(github.rest.pulls.list, {
    ...context.repo, state: 'open', base: 'main', per_page: 100,
  });
  for (const pr of prs) {
    if (pr.user.login === 'github-actions[bot]' && pr.head.ref.startsWith('release-please--') &&
        pr.head.repo.full_name === context.payload.repository.full_name) {
      await dispatchCI(github, context.repo, pr);
    }
  }
}

async function tagCommit(github, repo, tag) {
  let object;
  try {
    object = (await github.rest.git.getRef({ ...repo, ref: `tags/${tag}` })).data.object;
  } catch (error) {
    if (error.status === 404) return undefined;
    throw error;
  }
  while (object.type === 'tag') {
    object = (await github.rest.git.getTag({ ...repo, tag_sha: object.sha })).data.object;
  }
  if (object.type !== 'commit') throw new Error(`${tag} não aponta para um commit.`);
  return object.sha;
}

async function selectDraft({ github, context, core }, requestedTag, options = {}) {
  const manual = context.eventName === 'workflow_dispatch';
  if (context.ref !== 'refs/heads/main') throw new Error('Execute Release a partir da main.');
  const product = options.product || products.resolveProduct(context);
  const readVersion = options.readVersion || (selected => selected.readVersion());
  const version = readVersion(product);
  if (!manual && product.name === 'rune' && products.PRERELEASE.test(version)) {
    core.setOutput('should_release', 'false');
    return;
  }
  const tag = requestedTag || `v${version}`;
  if (!TAG.test(tag)) throw new Error('Informe uma tag estável no formato v1.2.3.');
  const releases = await github.paginate(github.rest.repos.listReleases, {
    ...context.repo, per_page: 100,
  });
  const release = releases.find(item => item.tag_name === tag);
  if (!release || (!manual && !release.draft)) {
    if (manual) throw new Error(`${tag} precisa ser uma release existente para retomar.`);
    core.setOutput('should_release', 'false');
    return;
  }
  // Release Please creates drafts at the merged release PR's immutable commit.
  const sha = release.target_commitish;
  if (!SHA.test(sha)) throw new Error('O rascunho precisa apontar para um SHA completo.');
  // A historical tag is also named "main". Resolve branches before comparing refs.
  const main = (await github.rest.repos.getBranch({ ...context.repo, branch: 'main' })).data.commit.sha;
  const comparison = (await github.rest.repos.compareCommitsWithBasehead({
    ...context.repo, basehead: `${sha}...${main}`,
  })).data;
  if (!['ahead', 'identical'].includes(comparison.status)) {
    throw new Error('O commit da release não pertence ao histórico da main.');
  }
  const existing = await tagCommit(github, context.repo, tag);
  if (existing && existing !== sha) throw new Error(`${tag} aponta para outro commit.`);
  if (manual && !existing) throw new Error('A retomada exige a tag criada pela preparação original.');
  if (!release.draft) {
    core.setOutput('should_release', 'false');
    core.setOutput('published', 'true');
    return;
  }
  if (!existing) {
    await github.rest.git.createRef({ ...context.repo, ref: `refs/tags/${tag}`, sha });
  }
  core.setOutput('should_release', 'true');
  core.setOutput('release_id', String(release.id));
  core.setOutput('sha', sha);
  core.setOutput('tag', tag);
}

function validateAssets(assets, product) {
  return products.validateAssets(assets, product);
}

async function publish({ github, context }, id, tag, sha, options = {}) {
  const release = (await github.rest.repos.getRelease({ ...context.repo, release_id: Number(id) })).data;
  if (release.tag_name !== tag || release.target_commitish !== sha ||
      await tagCommit(github, context.repo, tag) !== sha) {
    throw new Error('A tag ou o commit da release mudou durante o build.');
  }
  const expected = release.draft && options.installerDir
    ? require('./installers.cjs').uploadInstallers(options.installerDir, tag, options.run)
    : [];
  const assets = await github.paginate(github.rest.repos.listReleaseAssets, {
    ...context.repo, release_id: release.id, per_page: 100,
  });
  validateAssets(assets, options.product || products.resolveProduct(context));
  for (const { name, digest } of expected) {
    if (!assets.some(asset => asset.name === name && asset.digest === digest)) {
      throw new Error(`SHA-256 da release não confere: ${name}`);
    }
  }
  if (!release.draft) return; // A retry never republishes or changes a published release.
  await require('./release-policy.cjs').checkPublicationVersion({ github, context }, release);
  await github.rest.repos.updateRelease({
    ...context.repo, release_id: release.id, draft: false, prerelease: false, make_latest: 'true',
  });
}

async function syncDevelop({ github, context }) {
  const [develop, main] = await Promise.all(['develop', 'main'].map(async branch =>
    (await github.rest.repos.getBranch({ ...context.repo, branch })).data.commit.sha));
  const comparison = (await github.rest.repos.compareCommitsWithBasehead({
    ...context.repo, basehead: `${develop}...${main}`,
  })).data;
  if (comparison.ahead_by === 0) return;
  const prs = (await github.rest.pulls.list({
    ...context.repo, state: 'open', base: 'develop', head: `${context.repo.owner}:main`,
  })).data;
  const pr = prs[0] || (await github.rest.pulls.create({
    ...context.repo, head: 'main', base: 'develop',
    title: 'chore: sincroniza main com develop',
    body: 'Incorpora todo o histórico exclusivo da main em develop, incluindo versões, changelog, hotfixes e automação. Este PR acompanha a main e pode receber novos commits até ser integrado.\n\nUse **Create a merge commit** para preservar o histórico compartilhado; squash faz os commits antigos reaparecerem nas próximas sincronizações.',
  })).data;
  const { data: current } = await github.rest.pulls.get({
    ...context.repo, pull_number: pr.number,
  });
  if (current.head.sha !== main) {
    throw new Error('A main mudou durante a sincronização: execute Release novamente para atualizar o CI.');
  }
  if (current.mergeable === false) {
    throw new Error(`O PR #${pr.number} de sincronização tem conflitos. Resolva-os preservando o histórico antes de executar CI.`);
  }
  await dispatchCI(github, context.repo, current);
}

// The Nix package pins the published AppImage, whose hash only exists after the
// release. main is protected, so the new pin arrives as a PR.
async function updateNix({ github, context }) {
  const path = 'nix/release.json';
  const release = (await github.rest.repos.getLatestRelease({ ...context.repo })).data;
  if (!TAG.test(release.tag_name)) throw new Error('A última release precisa de uma tag v1.2.3.');
  const version = release.tag_name.slice(1);
  const name = `engineroom-rune_${version}_x86_64.AppImage`;
  const digest = /^sha256:([a-f0-9]{64})$/.exec(release.assets.find(asset => asset.name === name)?.digest || '');
  if (!digest) throw new Error(`${name} não está na release ou não tem SHA-256.`);
  const wanted = `${JSON.stringify({ version, sha256: digest[1] }, null, 2)}\n`;
  const read = async ref => {
    const { data } = await github.rest.repos.getContent({ ...context.repo, path, ref });
    return { sha: data.sha, text: Buffer.from(data.content, 'base64').toString('utf8') };
  };
  // A historical tag is also named "main", so read the file at the branch's commit.
  const main = (await github.rest.repos.getBranch({ ...context.repo, branch: 'main' })).data.commit.sha;
  if ((await read(main)).text === wanted) return;

  const branch = `hotfix/nix-${release.tag_name}`;
  try {
    await github.rest.git.getRef({ ...context.repo, ref: `heads/${branch}` });
  } catch (error) {
    if (error.status !== 404) throw error;
    await github.rest.git.createRef({ ...context.repo, ref: `refs/heads/${branch}`, sha: main });
  }
  const title = `build(nix): atualiza o pacote para ${release.tag_name}`;
  const current = await read(branch);
  if (current.text !== wanted) {
    await github.rest.repos.createOrUpdateFileContents({
      ...context.repo, path, branch, sha: current.sha, message: title,
      content: Buffer.from(wanted).toString('base64'),
    });
  }
  const prs = (await github.rest.pulls.list({
    ...context.repo, state: 'open', base: 'main', head: `${context.repo.owner}:${branch}`,
  })).data;
  const pr = prs[0] || (await github.rest.pulls.create({
    ...context.repo, head: branch, base: 'main', title,
    body: `Aponta o pacote Nix para o AppImage publicado em ${release.html_url}. Até o merge, o Nix continua instalando a versão anterior.`,
  })).data;
  const { data: open } = await github.rest.pulls.get({ ...context.repo, pull_number: pr.number });
  await dispatchCI(github, context.repo, open);
}

module.exports = { validatePullRequest, checkPullRequest, isCompletedFallback, checkReleasePRs, tagCommit, selectDraft, validateAssets, publish, syncDevelop, updateNix };
