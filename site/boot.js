/* Wasm launcher. Application logic lives in enedi_web. */
import init, { initSync } from "./pkg/enedi_web.js";

try {
  const file = await fetch(new URL("./pkg/enedi_web_bg.wasm", import.meta.url));
  if (!file.ok) throw new Error(`The page's program did not load: ${file.status}`);
  const bytes = await file.arrayBuffer();
  // WebKitGTK sometimes never finishes compiling in the background, and the page would
  // have no program. After three seconds the page compiles and starts it in place.
  const late = new Promise((wake) => setTimeout(wake, 3000));
  const ready = await Promise.race([WebAssembly.compile(bytes), late]);
  if (ready) await init({ module_or_path: ready });
  else initSync({ module: bytes });
} catch (error) {
  // Headings wait for the program to reveal them. Without it, show them all.
  document.documentElement.classList.remove("js");
  throw error;
}
