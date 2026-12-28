// Lets the installer go on when the computer cannot send the USB control signals that restart
// the board into download mode ("Failed to set control signals"). ESP Web Tools 10.5.2 otherwise
// stops there, even for a board already put in download mode by hand, and leaves the port open.
// If the board is not in that mode it then does not answer, and install.js says how to do it.
// SPDX-License-Identifier: GPL-3.0-or-later
(() => {
  const proto = window.SerialPort?.prototype;
  if (!proto?.setSignals) return;
  const { open, setSignals } = proto;
  window.signalsFailed = false;
  proto.open = async function (...given) {
    // After a failure the installer opens the port again without having closed it. Its error,
    // "already open", would only hide the real one; install.js frees the port at the next Connect.
    const failed = document.querySelector("ewt-install-dialog")?._installState?.state === "error";
    if (failed && (this.readable || this.writable)) return;
    this.signalsBroken = false;
    return open.apply(this, given);
  };
  proto.setSignals = async function (signals) {
    // Once is enough: each failure can take seconds, and there are dozens in one install.
    if (this.signalsBroken) return;
    try {
      await setSignals.call(this, signals);
    } catch (e) {
      // Only while installing: the log window's Reset Device would seem to have worked.
      const { state } = document.querySelector("ewt-install-dialog")?._installState ?? {};
      if (!state || state === "finished") {
        window.debugNote?.(`the board could not be restarted: ${e.name}: ${e.message}. Tap RESET on it.`);
        throw e;
      }
      this.signalsBroken = window.signalsFailed = true;
      window.debugNote?.(`control signals ${JSON.stringify(signals)}: ${e.name}: ${e.message}; going on without them`);
    }
  };
})();
