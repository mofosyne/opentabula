# Updates: firmware and packages

**Status, 2026-12-05:** firmware upload on the admin page, rollback, and updating from the
project website are built and tried on the board ([As built](#as-built-2026-12-05)). Release
files and signatures are not built. "Agreed" means the owner said so. "Proposed" means not yet decided.

## Agreed

- Firmware integrity matters more than package integrity: a bad package can be downloaded again,
  bad firmware can leave the device unable to download anything.
- Firmware updates follow what ESP-IDF provides and recommends.
- The device's admin page can update the firmware, by file upload or from an address (the
  project website).
- Updates are **unsigned for now**. Signing comes later, and the first version leaves room for it.
- A package damaged by a power cut is acceptable if it is detected and can be reloaded.
- ROMFS packages stay plain ROMFS, without our file hash ([romfs.md](romfs.md)).
- The core stays compact.

Liked, not yet decided: CBOR for release metadata, and ROMFS inside ROMFS as the signed file.

## Firmware updates

### As built (2026-12-05)

- `POST /settings/firmware` and a "Firmware" box on the admin page: the app image
  (`firmware.bin`) as the body, with the code or password. Written into the unused slot as it
  arrives, then checked by ESP-IDF (`esp_ota_end`). Rules in `rust/core/src/firmware.rs`,
  device side in `rust/firmware/src/update.rs`.
- Refused before switching: wrong code, not an app image, another chip, no appended hash, too
  large for a slot, damaged; a second upload while one waits; any upload while the running
  firmware is on trial; without mains power, a battery under 50%.
- The device asks on the panel, showing version, size and the start of the file's SHA-256, and
  that it is not signed. Only the top button allows it; `X-Approve` does not. The question
  lapses after 10 minutes like others.
- Rollback is on (`CONFIG_BOOTLOADER_APP_ROLLBACK_ENABLE`). New firmware is kept once a frame
  has reached the panel, the web server runs and 60 s have passed. A reset or crash before
  then goes back; so does a failed test after 10 minutes, and a separate task restarts a hung
  trial after 11. The internet is not part of the test. The device does not
  [sleep](sleep.md) while firmware is on trial.
- `status.json`: `firmware_version`, `firmware_slot`, `firmware_on_trial`, `firmware_note`.
  Console: `firmware`.
- The version is `git describe` at build time (`build.sh` makes ESP-IDF pick up a new one). Two
  builds of an uncommitted tree share a version; the SHA-256 tells them apart. The image's build
  date is not shown: ESP-IDF does not renew it on every build.
- `flash.sh` without `full` now blanks `otadata`, so what it writes is what starts.
- The app image grew by about 25 KB, to 2.22 MB (53% of a slot). CI fails only above 4 MB.
- A board needs one USB flash of the new bootloader (`./flash.sh full`, or the website's
  installer once this is published) to be able to roll back.

**Tried on the board**, over the network and the USB console: the refusals above (not the
battery one); cancel with another button; install into `app1`; kept after the trial and across a
reset; a reset during a trial went back; a build made to panic after 25 s went back by itself;
`flash.sh` while running from `app1`. The scene and settings stayed.

**Not tried:** the upload box in a real browser; over the device's access point; on battery; a
hung build or the 10-minute failure; the website's installer with this bootloader.

### From the website (2026-12-05)

- `POST /settings/update` with `action` `check` or `install` (also two buttons in the Firmware
  box, and `firmware check|install` on the console). Nothing is asked unless the owner asks, and
  there is no schedule. The website (GitHub Pages) then sees the network's address.
- The device reads the installer's own `firmware/manifest.json` and takes the file written at
  the app offset, which must be a plain file name beside it. The website's address is built in.
- "Up to date" means the running version is the commit in the published version. Hashes do
  not order, so a published build that differs is offered even if it is older than the one
  running; the question on the panel shows its version.
- The image goes into the unused slot as it arrives, over `https://`, with up to 5 minutes
  (45 s measured for 2.2 MB). Then the same question, button, trial and rollback as an upload.
- The published build is only what is on `main`.

**Tried on the board:** check; download; `X-Approve` not approving it; install of the published
build `a87be2a`, kept after its trial; a second request refused while one waits. **Not tried:**
the page's buttons in a browser; the "up to date" answer (PC tests only); a download cut off.

**Proposed:** a CI size budget of 3 MB. An update replaces only the app, so any change to the
partition table has to go out by USB. One did, on 2026-12-29:
app slots of 5 MB (were 4), settings of 64 KB (were 20), packages of 4 MB (were 6.9), and 896 KB set aside for an
OEM setup. New firmware finds each part by name, so it runs on either table; a device updated over Wi-Fi keeps the
older one until it is installed over USB. Installed without erasing, the first start clears the leftovers
(`relayout.rs`), unless it finds this firmware's settings. CI therefore still fails above 4 MB.

### Room for signing

In place now: one function, `firmware::admit`, decides how an image may be offered for
starting. It takes an optional release file; today none is read, so every image is unsigned and
needs the button. Still to come with release files: a release number that only increases.

When signing comes:

- Verify before switching slots. First look at ESP-IDF's signed app verification **without
  hardware Secure Boot**, and what it supports on the ESP32-S3 (not checked). Otherwise use the
  release file below.
- Signed images install with the usual approval. Unsigned ones stay possible, with a warning and
  the button, so the firmware stays open to its owner.
- Proposed: leave hardware Secure Boot off. It burns fuses for good and limits what the owner
  can flash.

## Packages

### Damaged or missing files (read from the code, no power cut tried)

The slot header is written last, and a package is checked against its approved hash before use.
So a half-written or damaged file is detected. `package load ID` brings back the approved file if
the server still has it; `package update ID` takes a newer one, with approval. No spare slot or
old version is kept.

The message for a missing file used to say "add it again", which `add` refuses; it now says
to load or update it (not tried on the board). Open: whether the device may reload the approved file by itself (it
contacts the package's host without being asked).

### Signed releases (proposed, later)

One file, a plain ROMFS around the package:

```text
hello.otpkg
├── release.cose       signed CBOR
└── package.romfs      the package, byte for byte
```

- `release.cose`: COSE_Sign1 ([RFC 9052](https://www.rfc-editor.org/rfc/rfc9052)), ECDSA P-256.
  Signed fields: a purpose label, package id, release number (only increases), version, size and
  SHA-256 of the inner package, required capabilities, key identifier. IETF's SUIT work on
  firmware manifests is worth reading first.
- The release file comes first, so the device can read and check it from the start of the
  download and stop there. Today's reader needs the whole image.
- The outer image holds exactly these two files in this order. It needs its own size limit: a
  file in a package is at most 128 KB, a package 250 KB.
- A small CBOR reader in `rust/core`: whole numbers, byte strings, text, arrays, maps and the
  COSE tag; no indefinite lengths, floats or repeated keys.
- Trust: the publisher's key is saved at the first approval; another key asks again. A lower
  release number is refused. New permissions always need the button; at first every update does.
  An expiry date is an option against a server that keeps serving an old release.
- `manifest.json` stays JSON: people write it, and the signed hash covers it.
- One command to build, sign and check (`package release`), and `package unpack`. Keys never in
  the repository. Signing on the PC probably needs a new dependency: owner's approval first.
- Unsigned packages stay possible, approved by hash as now.

## Open decisions

- ROMFS only, dropping ZIP? Proposed, because the signed file would be ROMFS anyway and nothing
  else is known to depend on ZIP (the sample on the website would be rebuilt).
- CBOR and COSE for releases?
- May a signed update with no new permissions ever install by itself?
- Where signing happens (GitHub Actions secret, or the owner's PC), and how a key is replaced.
- Whether the website stays the address for updates. It is built into the firmware, and
  installed devices keep using it.
