// Shows the version of the firmware the installer offers.
fetch("firmware/manifest.json")
  .then((r) => r.json())
  .then((m) => {
    document.getElementById("version").textContent = `Version: ${m.version}`;
    window.debugNote?.(`the installer offers ${m.version}`);
  })
  .catch(() => {
    document.getElementById("version").textContent = "Version: unknown (no firmware built yet).";
  });
