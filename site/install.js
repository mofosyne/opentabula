// After a finished install, point to the setup below.
// ESP Web Tools (10.5.2, pinned in pages.yml) adds an <ewt-install-dialog> to the body and
// removes it when closed; its _installState says whether flashing finished. If a newer
// version renames that, the note simply never shows; the steps below the button still do.
(() => {
  const next = document.getElementById("next");
  const watch = dialog => {
    let finished = false;
    let last = "";
    const timer = setInterval(() => {
      const { state, message } = dialog._installState ?? {};
      if (state && `${state}: ${message}` !== last && state !== "writing") {
        last = `${state}: ${message}`;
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
