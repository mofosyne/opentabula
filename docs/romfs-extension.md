# ROMFS packages and the file-hash extension (draft)

Status: a prototype on the PC (`rust/core/src/romfs.rs`). **Not tried against a real
MicroPython device or `mpremote`**, and the format details below come from reading
MicroPython's ROMFS documentation and `extmod/vfs_rom.c` once; check them against the source
before relying on them.

## Why

A package is a few small files. ZIP works (`zip.rs`), but its compression, data descriptors and
duplicate directories are all things a device must refuse. MicroPython's ROMFS is a read-only
image made for flash: nested records, no compression, no checksum. It is meant to be extended
(unknown record kinds are skipped), so we add what a package needs and offer it upstream.

## The format as understood

- A number is a *varuint*: 7 bits at a time, most significant first, top bit set on all but the
  last byte. Leading `0x80` bytes are padding.
- A record is: kind (varuint), length (varuint), payload. Its total size is even; writers pad
  the length varuint to make it so.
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

## Something to raise upstream

Every record is an even number of bytes, but a verbatim data record's payload can be any length,
so data cannot be 2-byte aligned for odd-length files without indirect records. Alignment is on
the format's list of future extensions. Not verified against the source.

## Upstreaming plan

1. Check the points above against `vfs_rom.c` and `mpremote romfs` (build an image with
   `romfs build`, read ours; read an image of ours on a MicroPython board). Needs a board and
   the owner's go-ahead.
2. Open a discussion on `micropython/micropython`: the hash record and a number for it. The
   owner posts it, or says so.
3. Until then the number stays provisional and packages carry hashes only as a check.
