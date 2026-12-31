const { execFileSync } = require('node:child_process');
const { createHash } = require('node:crypto');
const { readFileSync, readdirSync } = require('node:fs');
const { join } = require('node:path');

function uploadInstallers(dir, tag, run = execFileSync) {
  const files = [['linux', '.AppImage'], ['windows', '.exe']].map(([platform, suffix]) => {
    const folder = join(dir, platform);
    const names = readdirSync(folder).filter(name => name.endsWith(suffix));
    if (names.length !== 1) throw new Error(`Esperado um instalador ${suffix}`);
    const [name] = names;
    const path = join(folder, name);
    const bytes = readFileSync(path);
    if (!bytes.length) throw new Error(`Instalador vazio: ${name}`);
    return { name, path, digest: 'sha256:' + createHash('sha256').update(bytes).digest('hex') };
  });
  run('gh', ['release', 'upload', tag, '--clobber', ...files.map(file => file.path)], { stdio: 'inherit' });
  return files;
}

module.exports = { uploadInstallers };
