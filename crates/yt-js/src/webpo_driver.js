// Copyright (c) 2026 Hunter Lehr (Barusoup)
// SPDX-License-Identifier: LicenseRef-Blackwall-1.1

// The BotGuard driver: load the VM, snapshot it, set up its minter, mint. A direct port of
// BgUtils' BotGuardClient + WebPoMinter calls, with results left in `__webpo` fields for the
// Rust pump to poll. `__webpo_params` ({program, globalName}) is set by Rust before this runs,
// and the VM script itself has already been evaluated into the global scope.

globalThis.__webpo = {
  state: "loading",
  error: "",
  response: null,
  signal: [],
  mintCallback: null,
  mintResult: null,
};
globalThis.__webpo_fail = function (e) {
  var w = globalThis.__webpo;
  w.state = "error";
  w.error = String((e && e.message) || e);
};

(function () {
  var w = globalThis.__webpo;
  var p = globalThis.__webpo_params;
  var noop = function () {};
  // The logger functions BotGuard is handed (event log, client error count, payload size,
  // latency, event count): all telemetry this client does not send anywhere.
  var loggerFunctions = [noop, noop, noop, noop, noop];
  var telemetry = function () {};
  var setup = function (asyncSnapshotFunction, shutdownFunction, passEventFunction, checkCameraFunction) {
    w.asyncSnap = asyncSnapshotFunction;
    w.shutdownFn = shutdownFunction;
    w.passEventFn = passEventFunction;
    w.checkCameraFn = checkCameraFunction;
  };
  try {
    var vm = globalThis[p.globalName];
    if (!vm || typeof vm.a !== "function") {
      globalThis.__webpo_fail("BotGuard VM unavailable (global " + p.globalName + ")");
      return;
    }
    var result = vm.a(
      p.program, setup, true, undefined, telemetry, [[], []], undefined, false, loggerFunctions
    );
    Promise.resolve(result)
      .then(function (arr) {
        w.syncSnap = arr && arr[0];
        w.state = "loaded";
      })
      .catch(globalThis.__webpo_fail);
  } catch (e) {
    globalThis.__webpo_fail(e);
  }
})();

globalThis.__webpo_snapshot = function () {
  var w = globalThis.__webpo;
  // The VM hands its snapshot function to the setup callback, which it may call after
  // `vm.a` has already returned. Wait for it (the Rust pump keeps timers running), as
  // BgUtils' snapshot does when it awaits the deferred VM functions.
  if (typeof w.asyncSnap !== "function") {
    if (w.state !== "error") {
      w.state = "waiting-setup";
      setTimeout(globalThis.__webpo_snapshot, 5);
    }
    return;
  }
  w.state = "snapshotting";
  try {
    w.asyncSnap(
      function (response) {
        w.response = response;
        w.state = "snapshot-done";
      },
      [undefined, undefined, w.signal, undefined]
    );
  } catch (e) {
    globalThis.__webpo_fail(e);
  }
};

globalThis.__webpo_setup_minter = function (bytes) {
  var w = globalThis.__webpo;
  w.state = "setting-minter";
  try {
    Promise.resolve(w.signal[0](new Uint8Array(bytes)))
      .then(function (cb) {
        w.mintCallback = cb;
        w.state = "mint-ready";
      })
      .catch(globalThis.__webpo_fail);
  } catch (e) {
    globalThis.__webpo_fail(e);
  }
};

globalThis.__webpo_mint = function (bytes) {
  var w = globalThis.__webpo;
  w.state = "minting";
  try {
    Promise.resolve(w.mintCallback(new Uint8Array(bytes)))
      .then(function (r) {
        w.mintResult = r;
        w.state = "minted";
      })
      .catch(globalThis.__webpo_fail);
  } catch (e) {
    globalThis.__webpo_fail(e);
  }
};

globalThis.__webpo_snapshot_sync = function () {
  var w = globalThis.__webpo;
  w.state = "snapshotting";
  try {
    w.response = w.syncSnap([undefined, undefined, w.signal, undefined]);
    w.state = "snapshot-done";
  } catch (e) {
    globalThis.__webpo_fail(e);
  }
};
