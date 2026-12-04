# ROMFS packages and the file-hash extension (draft)

Status: a prototype (`rust/core/src/romfs.rs`), checked against stock MicroPython 1.29.0 on a PC
(see [Checked against MicroPython](#checked-against-micropython)). **Not tried on a MicroPython
board**, and no ROMFS package has been installed on an OpenTabula device.

## Why

A package is a few small files. ZIP works (`zip.rs`), but its compression, data descriptors and
duplicate directories are all things a device must refuse. MicroPython's ROMFS is a read-only
image made for flash: nested records, no compression, no checksum. It is meant to be extended
(unknown record kinds are skipped), so we add what a package needs and offer it upstream.

## The format as understood

- A number is a *varuint*: 7 bits at a time, most significant first, top bit set on all but the
  last byte. Leading `0x80` bytes are padding.
- A record is: kind (varuint), length (varuint), payload. Only the whole image must be an even
  number of bytes; `mpremote` pads the image's length varuint. Records inside may be any length.
  (Our writer pads every record to even, which readers accept.)
- The image is one record of kind `0x14a6b1`, which encodes as the magic bytes `D2 CD 31`.
- Kinds: 0 corruption, 1 padding, 2 verbatim data, 3 indirect data (size, offset),
  4 directory, 5 file. A directory or file payload starts with a name (length, bytes), then
  child records. Readers must skip kinds they do not know.

## Our extension

One record, inside a file record, beside its data record:

| Kind (provisional) | Payload |
|---|---|
| `0x4F5401` | algorithm (varuint; 1 = SHA-256), then the digest (32 bytes) |

Stock readers skip it (tested with a reference reader in `romfs.rs`). Our reader checks the
digest against the data and refuses the image if it differs. The number is ours until upstream
assigns one.

## The package profile

What the device accepts, so that an image from the network is cheap to check:

- Only kinds 1, 2, 4, 5 and the hash record. No indirect data, no kind 0, no unknown kinds.
- Exactly one data record per file; at most one hash record.
- Names as for ZIP packages (`zip::safe_name`); no `/` inside a name; no two names equal when
  case is ignored.
- At most 32 files, 128 KB each, 512 KB together; folders at most 4 deep; padding at most
  64 bytes a record and 256 records.
- The image is exactly as long as its first record says.

`package::parse` takes either format (by the magic bytes). The package hash is of the image,
so the same files as ZIP and as ROMFS have different hashes, and approving one does not approve
the other.

## Checked against MicroPython

2026-12-05, MicroPython 1.29.0 source built for the PC (`ports/unix`, standard variant, which
has `vfs.VfsRom`) and `mpremote` 1.29.0:

- **Stock reader, our images:** `VfsRom` mounted two images with hash records (a package, and one
  with folders and an odd-length file). Every file's name, size and SHA-256 matched the source.
- **Our reader, stock images:** it first refused all of them, because it wanted every record to
  be even. Fixed; it now reads three `mpremote romfs build --no-mpy` images with the same files.
- **A changed byte** in a file: our reader refuses the image; the stock reader returns the
  changed file, as expected of a reader that skips the hash.

`extmod/vfs_rom.c` itself names "a precomputed hash of a file" as a possible future record.
Records can be padded (varuint padding, padding records), so file data can be aligned.

## Upstreaming plan

1. Optional: read an image of ours on a MicroPython board. Needs a board and the owner's
   go-ahead.
2. Open a discussion on `micropython/micropython`: the hash record and a number for it
   ([draft](romfs-upstream-draft.md)). The owner posts it, or says so.
3. Until then the number stays provisional and packages carry hashes only as a check.
