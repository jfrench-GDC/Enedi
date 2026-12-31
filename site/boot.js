/* Wasm launcher. Application logic lives in enedi_web. */
import init from "./pkg/enedi_web.js";

try {
  await init();
} catch (error) {
  // Headings wait for the program to reveal them. Without it, show them all.
  document.documentElement.classList.remove("js");
  throw error;
}
