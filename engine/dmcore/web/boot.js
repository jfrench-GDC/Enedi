/* Wasm launcher. Application logic lives in enedi_web. */
import init, { stamp_command, settle_command, fingerprint_command } from "/pkg/enedi_web.js";

await init();
window.DMCommands = {
  stamp(path, body) {
    return JSON.parse(stamp_command(path, JSON.stringify(body || {})));
  },
  settle(path, body) {
    settle_command(path, JSON.stringify(body || {}));
  },
  fingerprint(path, body) {
    return fingerprint_command(path, JSON.stringify(body || {}));
  },
};
