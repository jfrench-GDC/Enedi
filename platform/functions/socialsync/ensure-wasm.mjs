import { spawnSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const release = join(here, '../../services/target/wasm32-unknown-unknown/release/enedi_platform.wasm');
if (!existsSync(join(here, 'enedi_platform.wasm')) && !existsSync(release)) {
  const built = spawnSync('sh', [join(here, '../../services/build-wasm.sh')], { stdio: 'inherit' });
  if (built.status !== 0) process.exit(built.status ?? 1);
}
