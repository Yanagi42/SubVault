// SubVault Workbench Frontend Bootstrap Entry
// Domain modules live under app/js/*.js and are assembled in strict order by
// src/workbench/assets.rs inside a single closure-private IIFE:
//   (() => { "use strict"; /* app/js/*.js + app/app.js */ })();
// This keeps SESSION_TOKEN, state, and api() strictly off window/globalThis
// while preserving zero-build embedding and `node --check app/app.js`.

  document.addEventListener("DOMContentLoaded", boot);
