// After a finished install, point to the setup below.
// ESP Web Tools (10.5.2, pinned in pages.yml) adds an <ewt-install-dialog> to the body and
// removes it when closed; its _installState says whether flashing finished. If a newer
// version renames that, the note simply never shows; the steps below the button still do.
(() => {
  const next = document.getElementById("next");
  // After a failure the flashing tool may still hold the port, so that neither Back nor a new
  // Connect could install again. Freed and opened afresh, as the dialog expects it.
  const recover = async dialog => {
    const tool = window.esploader;
    window.esploader = undefined;
    await tool?.transport?.disconnect().catch(() => {});
    if (dialog.isConnected && !dialog.port.readable) {
      await dialog.port.open({ baudRate: 115200, bufferSize: 8192 }).catch(() => {});
    }
  };
  // The installer opens the port itself, and cannot while this page still has it open from an
  // install that failed. Closed while the browser asks for the port.
  const release = async () => {
    const note = document.getElementById("port-note");
    if (note) note.hidden = true;  // missing if the browser kept an older page
    try {
      await window.esploader?.transport?.disconnect().catch(() => {});
      window.esploader = undefined;
      for (const port of await navigator.serial.getPorts()) {
        if (port.readable || port.writable) await port.close();
      }
    } catch {
      if (note) note.hidden = false;
    }
  };
  document.querySelector("esp-web-install-button").addEventListener("click", () => {
    if (navigator.serial) release();
  }, true);
  const watch = dialog => {
    let finished = false;
    let last = "";
    const timer = setInterval(() => {
      const { state, message } = dialog._installState ?? {};
      if (state === "error" && window.signalsFailed) {
        window.signalsFailed = false;
        dialog._installState = { ...dialog._installState, message: "The computer could not restart the board for " +
          "installing. Do it by hand: hold BOOT on the XIAO module, tap RESET, release BOOT. Then close this, " +
          "connect again, and tap RESET once it is installed." };
        return;
      }
      if (state && `${state}: ${message}` !== last && state !== "writing") {
        last = `${state}: ${message}`;
        // Once its own tidying up is over.
        if (state === "error") setTimeout(() => recover(dialog), 1000);
        window.debugNote?.(`installer, ${last}`);
      }
      if (dialog._installState && dialog._installState.state === "finished") finished = true;
    }, 500);
    dialog.addEventListener("closed", () => {
      clearInterval(timer);
      if (!finished) return;
      next.hidden = false;
      next.scrollIntoView({ behavior: "smooth", block: "center" });
      next.querySelector("a").focus();
    });
  };
  new MutationObserver(changes => {
    for (const change of changes)
      for (const node of change.addedNodes)
        if (node.nodeName === "EWT-INSTALL-DIALOG") watch(node);
  }).observe(document.body, { childList: true });
})();
