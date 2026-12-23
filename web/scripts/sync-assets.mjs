import { copyFileSync, existsSync, mkdirSync, readdirSync, rmSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const webDir = path.resolve(scriptDir, '..');
const repoRoot = path.resolve(webDir, '..');

const sourceBrandDir = path.join(repoRoot, 'assets', 'brand');
const sourceLogosDir = path.join(repoRoot, 'assets', 'logos');
const sourceProofsDir = path.join(repoRoot, '.github', 'readme');
const sourceBenchmarksDir = path.join(repoRoot, 'benchmarks');

const publicAssetsDir = path.join(webDir, 'public', 'assets');
const destBrandDir = path.join(publicAssetsDir, 'brand');
const destLogosDir = path.join(publicAssetsDir, 'logos');
const destProofsDir = path.join(publicAssetsDir, 'proofs');
const destBenchmarksDir = path.join(webDir, 'public', 'benchmarks');

const hasParentSources =
  existsSync(sourceBrandDir) ||
  existsSync(sourceLogosDir) ||
  existsSync(sourceProofsDir) ||
  existsSync(sourceBenchmarksDir);

if (!hasParentSources) {
  console.log('sync-assets: parent asset sources absent, keeping committed public/assets.');
  process.exit(0);
}

let copiedCount = 0;

function copyIfPresent(src, dest, warnIfMissing = false) {
  if (!existsSync(src)) {
    if (warnIfMissing) {
      console.warn(`sync-assets: skipping missing asset ${path.relative(repoRoot, src)}`);
    }
    return false;
  }
  mkdirSync(path.dirname(dest), { recursive: true });
  copyFileSync(src, dest);
  copiedCount += 1;
  return true;
}

function copyPngDirectory(srcDir, destDir) {
  if (!existsSync(srcDir)) {
    return;
  }
  mkdirSync(destDir, { recursive: true });
  const entries = readdirSync(srcDir, { withFileTypes: true });
  for (const entry of entries) {
    if (entry.isFile() && entry.name.toLowerCase().endsWith('.png')) {
      copyFileSync(path.join(srcDir, entry.name), path.join(destDir, entry.name));
      copiedCount += 1;
    }
  }
}

// Remove obsolete Brim brand & proof files from public/assets if still present
for (const legacy of ['brim-mark.svg', 'brim-app-icon.svg', 'brim-icon-128.png', 'brim-mark-64.png']) {
  const p = path.join(destBrandDir, legacy);
  if (existsSync(p)) {
    rmSync(p, { force: true });
  }
}
for (const legacyProof of [
  '00-brim-splash-dark.png',
  '00b-brim-splash-light.png',
  '02-hero-dark.png',
  '03-hero-light.png',
  '04-settings-providers.png',
  '05-settings-general.png',
  '06-states-stale-signedout.png',
]) {
  const p = path.join(destProofsDir, legacyProof);
  if (existsSync(p)) {
    rmSync(p, { force: true });
  }
}

copyIfPresent(path.join(sourceBrandDir, 'skive-mark.svg'), path.join(destBrandDir, 'skive-mark.svg'), true);
copyIfPresent(path.join(sourceBrandDir, 'skive-app-icon.svg'), path.join(destBrandDir, 'skive-app-icon.svg'), true);
copyIfPresent(path.join(sourceBrandDir, 'skive-icon-128.png'), path.join(destBrandDir, 'skive-icon-128.png'), true);
copyIfPresent(path.join(sourceBrandDir, 'skive-mark-64.png'), path.join(destBrandDir, 'skive-mark-64.png'), true);

copyPngDirectory(sourceLogosDir, destLogosDir);

// Gracefully sync Skive splash proofs when rendered by Wave 2; warn and keep existing PNGs if absent.
const expectedSkiveSplashes = ['00-skive-splash-dark.png', '00-skive-splash-light.png'];
for (const name of expectedSkiveSplashes) {
  copyIfPresent(path.join(sourceProofsDir, name), path.join(destProofsDir, name), true);
}
copyPngDirectory(sourceProofsDir, destProofsDir);

const methodologyPdfName = 'Skive-v0.4.0-Benchmark-Methodology.pdf';
copyIfPresent(
  path.join(sourceBenchmarksDir, methodologyPdfName),
  path.join(destBenchmarksDir, methodologyPdfName),
  true,
);

console.log(`sync-assets: synced ${copiedCount} asset files into public.`);
