# ROMFS packages

A package is a stored ZIP (the default) or a MicroPython ROMFS image
(`opentabula-emu package build --romfs`). `package::parse` tells them apart by the magic bytes.
The ROMFS images are plain ROMFS: we add nothing to the format. We tried a per-file hash record
and took it out again; see [The file-hash experiment](#the-file-hash-experiment).

## The format as understood

Read from MicroPython 1.29.0, `extmod/vfs_rom.c`:

- A number is a *varuint*: 7 bits at a time, most significant first, top bit set on all but the
  last byte. Leading `0x80` bytes are padding.
- A record is: kind (varuint), length (varuint), payload. Only the whole image must be an even
  number of bytes; `mpremote` pads the image's length varuint. Records inside may be any length.
  (Our writer pads every record to even, which readers accept.)
- The image is one record of kind `0x14a6b1`, which encodes as the magic bytes `D2 CD 31`.
- Kinds: 0 corruption, 1 padding, 2 verbatim data, 3 indirect data (size, offset),
  4 directory, 5 file. A directory or file payload starts with a name (length, bytes), then
  child records. Readers must skip kinds they do not know.
- There is no checksum. File data can be aligned with padding.

## The package profile

What the device accepts, so that an image from the network is cheap to check. It is stricter
than ROMFS:

- Only kinds 1, 2, 4 and 5. No indirect data, no kind 0, no unknown kinds.
- Exactly one data record per file.
- Names as for ZIP packages (`zip::safe_name`); no `/` inside a name; no two names equal when
  case is ignored.
- At most 32 files, 128 KB each, 512 KB together; folders at most 4 deep; padding at most
  64 bytes a record and 256 records.
- The image is exactly as long as its first record says.

A package is checked and approved by the SHA-256 of the whole file, so the same files as ZIP and
as ROMFS have different hashes, and approving one does not approve the other. ROMFS itself cannot
tell that a byte inside a file has changed; ZIP can, by its CRC-32.

## Checked against MicroPython

2026-12-05, MicroPython 1.29.0 source built for the PC (`ports/unix`, standard variant, which
has `vfs.VfsRom`) and `mpremote` 1.29.0:

- `VfsRom` mounted our images. File names, sizes and SHA-256 matched the source.
- Our reader reads three `mpremote romfs build --no-mpy` images with the same files. It first
  refused all of them, because it wanted every record to be even. Fixed.

**Not tried on a MicroPython board.**

## On the device

2026-12-05, the `hello` sample built with `package build --romfs`, **with the hash record, before
it was removed**; the plain images have not been installed. The board downloads packages only over
public `https://`, so a temporary build (not committed) also took them from a PC on the local
network. The download path was therefore not the normal one; the rest was.

- Added, approved with the top button (through the USB console), shown in a scene, and still
  drawn after a reset.
- Updated to a second version (approved again), unloaded, and loaded again.
- A file with one changed byte: `load` refused it (the package hash differs), and `update`
  refused it (`manifest.json: the hash does not match`, the file hash). The installed package
  stayed.
- Removed; no panics in the USB log.

## The file-hash experiment

Tried 2026-12 and removed 2026-12-05.

**What it was.** One record inside each file record: kind `0x4F5401` (our own number), payload an
algorithm number (1 = SHA-256) and the 32-byte digest. Our reader refused an image whose digest
did not match. `vfs_rom.c` names "a precomputed hash of a file" as a possible future record.

**What we saw.** Stock `VfsRom` skipped the record and read the same files. A changed byte was
refused by our reader and read without complaint by the stock one.

**Why it went.** Packages are small, and the device already hashes the whole file before it runs
it, so the record added no protection. It was optional, and whoever changes a file on purpose can
recompute it. It was the only thing that made our images an extension of ROMFS.

**When it might be worth it again:** if files are read straight from flash one at a time, without
hashing the whole image; or to say which file is damaged, or which changed between versions.

A request to MicroPython to reserve the number was drafted and never posted
(`docs/romfs-upstream-draft.md` in the git history). Images built with the record are now
refused (`the record kind 5198849 is not allowed`).

## What we compared

Package sizes in bytes, measured 2026-12-05. `hello` is the sample (2 files); the larger one is
`hello` with six copies of the clock widget added (8 files).

| | content | ROMFS | ROMFS with file hashes | ZIP (stored) | tar (`ustar`, 512-byte blocking) |
|---|---|---|---|---|---|
| `hello` | 711 | 754 | 830 | 927 | 3072 |
| larger | 13863 | 14014 | 14318 | 14655 | 21504 |

- **ROMFS:** smallest, simple records, data usable in place, mountable by MicroPython. We do not
  read in place: the device's package store does not use ROMFS.
- **ZIP:** ordinary tools make and open it, and it has a CRC-32 per file. It stays the default.
- **tar:** much padding, checksums on headers only, and links and device nodes a reader would
  have to refuse. Not supported.

**Appending** (a PC test, not on flash): with room reserved in the image's length field, new
records at the end and a change to that one field added a file, read by both `VfsRom` and our
reader. A second file of the same name does not replace the first: `VfsRom` opens the old one,
and our reader refuses the image.

## Ideas kept for later

From a discussion on 2026-12-05. None is planned.

- **Signed releases** as a ROMFS around a ROMFS: see [updates.md](updates.md).
- **A wider "ROMFS++"**, for example a medium profile for small Linux systems: permissions,
  links, device nodes, guaranteed alignment, a directory index. It would need a way to mark a
  record "safe to skip" or "refuse if unknown", reserved numbers for others, and perhaps an
  image header with version, profile and checksum. A new Linux filesystem is a large effort
  beside EROFS and SquashFS, so it would start as a spec, pack tool and FUSE mount, measured
  against Linux `romfs` (a different format from MicroPython's). A separate project.
- **Appending** would need a reserved width for the image length, a rule keeping the length
  even and a meaning for repeated names. On flash, changing the length means rewriting a
  sector. We rebuild images instead.
- We have not searched for existing formats that already fill these gaps.
