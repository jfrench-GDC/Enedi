/* Thin wrapper around vendored qrcode-generator (qrcode-lib.min.js). */
(function (global) {
  function loadLib() {
    return new Promise(function (resolve, reject) {
      if (typeof global.qrcode === "function") {
        resolve(global.qrcode);
        return;
      }
      var s = document.createElement("script");
      s.src = "/qrcode-lib.min.js";
      s.onload = function () {
        if (typeof global.qrcode === "function") resolve(global.qrcode);
        else reject(new Error("qrcode library failed to load"));
      };
      s.onerror = function () { reject(new Error("qrcode library missing")); };
      document.head.appendChild(s);
    });
  }

  function draw(el, text, size) {
    size = size || 4;
    return loadLib().then(function (qrcode) {
      var qr = qrcode(0, "M");
      qr.addData(String(text || ""));
      qr.make();
      var host = typeof el === "string" ? document.querySelector(el) : el;
      if (!host) return null;
      host.innerHTML = qr.createSvgTag(size, 0);
      var svg = host.querySelector("svg");
      if (svg) {
        svg.setAttribute("width", "100%");
        svg.setAttribute("height", "100%");
        svg.style.display = "block";
      }
      return host;
    });
  }

  global.DMQR = { draw: draw, loadLib: loadLib };
})(window);
