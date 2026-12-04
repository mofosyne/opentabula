# Draft: issue for micropython/micropython (not posted)

**Title:** ROMFS: reserve a record kind for a per-file hash?

**Type:** feature request / question

I'm using ROMFS images to ship small app packages (a few Lua/text files) to a separate
e-paper firmware project, OpenTabula. ROMFS fits well: read-only, no compression, and
unknown record kinds are skipped. `vfs_rom.c` names "a precomputed hash of a file" as a possible
future record, which is what we need.

**A file-hash record.** A package is approved by hash, and each file carries one. We add a
record inside a file record, beside its data record:

    kind 0x4F5401 (provisional) | length | algorithm (varuint, 1 = SHA-256) | digest (32 bytes)

Would MicroPython want a number reserved for this, or for hashes in general? Happy to change the
layout (for example, a hash of the whole image instead of per file) if you prefer.

What I have checked, with MicroPython 1.29.0 built for the unix port: `vfs.VfsRom` reads our
images with these records and returns the same files, and our reader reads images made by
`mpremote romfs build`. Not tried on a board.

Prototype: `rust/core/src/romfs.rs` and `docs/romfs-extension.md` in
https://github.com/mofosyne/opentabula
