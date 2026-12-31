// A merge commit can have a different SHA from GitHub's test merge. Match
// the tested tree AND base, never just the branch or the PR's head.
async function reuseChecks({ github, context, core }, plan) {
  const { repo, payload, eventName, sha } = context;
  const pr = payload.pull_request;
  const push = eventName === 'push' && context.ref === 'refs/heads/develop';
  if (!push && !(eventName === 'pull_request' && payload.action === 'edited')) return false;
  try {
    let source = pr;
    if (push) {
      const { data } = await github.rest.repos.listPullRequestsAssociatedWithCommit({ ...repo, commit_sha: sha });
      source = data.find(item => item.merged_at && item.merge_commit_sha === sha && item.base.ref === 'develop');
      if (!source) return false;
    }
    const base = push ? payload.before : source.base.sha;
    const { data: commit } = await github.rest.git.getCommit({ ...repo, commit_sha: sha });
    const marker = validationMarker(source.number, base, commit.tree.sha, plan, push);
    const { data } = await github.rest.actions.listWorkflowRuns({
      ...repo, workflow_id: 'ci.yml', head_sha: source.head.sha, per_page: 20,
    });
    for (const run of data.workflow_runs) {
      if (run.conclusion !== 'success' || !['pull_request', 'workflow_dispatch'].includes(run.event)) continue;
      const result = await github.rest.actions.listJobsForWorkflowRun({ ...repo, run_id: run.id, per_page: 100 });
      const passed = result.data.jobs.some(job => job.name === 'CI passed' && job.conclusion === 'success' &&
        job.steps?.some(step => step.conclusion === 'success' && (push ? step.name.startsWith(marker) : step.name === marker)));
      if (passed) {
        core.info(`Reutilizando CI do PR #${source.number}: ${run.html_url}`);
        return true;
      }
    }
  } catch (error) {
    core.warning(`Não foi possível confirmar o CI anterior: ${error.message}`);
  }
  return false;
}

function validationMarker(number, base, tree, plan, push = false) {
  // A push needs the selected preflight, desktop and Nix checks. Edits also require the same
  // benchmarks/packaging coverage as the current PR.
  const prefix = `Checked PR ${number} ${base} ${tree} desktop=${plan.desktop} nix=${plan.nix} `;
  return push ? prefix : `${prefix}perf=${plan.perf} installers=${plan.installers}`;
}

module.exports = { reuseChecks, validationMarker };
