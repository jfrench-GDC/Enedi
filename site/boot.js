/* Wasm launcher. Application logic lives in enedi_web. */
import init, { initSync } from "./pkg/enedi_web.js";

try {
  const file = await fetch(new URL("./pkg/enedi_web_bg.wasm", import.meta.url));
  if (!file.ok) throw new Error(`The page's program did not load: ${file.status}`);
  const bytes = await file.arrayBuffer();
  // WebKitGTK sometimes never finishes compiling or starting a program in the background,
  // and the page would have none. So it compiles in place after three seconds, and always
  // starts in place.
  const late = new Promise((wake) => setTimeout(wake, 3000));
  const module = (await Promise.race([WebAssembly.compile(bytes), late])) ?? bytes;
  try {
    initSync({ module });
  } catch (error) {
    // Older versions of Chrome refuse to start a program of this size in place.
    if (!(error instanceof RangeError)) throw error;
    await init({ module_or_path: module });
  }
} catch (error) {
  // Headings wait for the program to reveal them. Without it, show them all.
  document.documentElement.classList.remove("js");
  throw error;
}
