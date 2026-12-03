# Draft: issue for micropython/micropython (not posted)

**Title:** ROMFS: reserve a record kind for a per-file hash? And is data alignment intended?

**Type:** feature request / question

I'm using ROMFS images to ship small app packages (a few Lua/text files) to a separate
e-paper firmware project, OpenTabula. ROMFS fits well: read-only, no compression, and
unknown record kinds are skipped. Two things came up.

**1. A file-hash record.** A package is approved by hash, so each file carries one. We add a
record inside a file record, beside its data record:

    kind 0x4F5401 (provisional) | length | algorithm (varuint, 1 = SHA-256) | digest (32 bytes)

Stock readers skip it as an unknown kind. Would MicroPython want a number reserved for this, or
for hashes in general? Happy to change the layout (for example, a hash of the whole image
instead of per file) if you prefer.

**2. Alignment.** As I read `docs/reference/romfs.rst` and `vfs_rom.c`, every record is an even
number of bytes, and a verbatim data record's payload can be any length. So for an odd-length
file the data cannot be 2-byte aligned unless it is stored by an indirect record. Is that
intended? I saw alignment on the list of future extensions.

What I have checked: our reader and writer round-trip, and a reader written from the format
description skips our hash records and sees the same files. What I have **not** checked: an
image of ours on a real MicroPython board, or `mpremote romfs` reading one. I may have read
the format wrongly; corrections welcome.

Prototype: `rust/core/src/romfs.rs` and `docs/romfs-extension.md` in
https://github.com/mofosyne/opentabula (branch `ccr-b0967050-d76f8c` until merged).
