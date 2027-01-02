# How backups are stored (version 1)

What `vde-keeping` writes, exactly enough to write another reader without looking into its source, and why nothing that is needed is ever deleted.

## Words and numbers

- Numbers (`u16`, `u32`, `u64`, `i64`) are little-endian. `bytes` is a `u32` length and then that many bytes. A `flag` is one byte, `0` or `1`, and nothing else. `list of X` is a `u32` count and then the items.
- A **piece** is a run of plain bytes: a part of a file, or a part of the listing of a folder. A **frame** is some pieces squeezed and sealed together. A **pack** is an object full of frames. An **index** repeats what packs say of themselves. A **snapshot** is one finished backup. A **claim** says that a run goes on. A **retirement** names packs that are going to be deleted.
- Every object but `config` has a random 16-byte id, written in its path as 32 small hexadecimal digits. A piece is named by 32 bytes reckoned from what it holds.
- **No object is ever written over.** An object is put once, read, and deleted.

```
config
keys/<id>.key
packs/<first 2 digits of the id>/<id>
indexes/<id>
snapshots/<id>
claims/<id>
retiring/<id>
```

On a drive, a file being written is called `.tmp.<32 digits>` until it is whole. Names that begin with a dot are not objects.

## The seal

- **Hash**: BLAKE3, as `derive_key(context, input)` and `keyed_hash(key, input)`.
- **Seal**: XChaCha20-Poly1305. What is sealed is written as `nonce[24] || ciphertext || tag[16]`, 40 bytes more than the plain bytes. Each nonce is random: with 192 bits, 2⁸⁰ seals under one key leave a chance of about 2⁻³³ that one comes twice.
- **Squeezing**: one Zstandard frame (RFC 8878). Who reads stops at the length that was said, and refuses a window larger than that or 1 MiB, whichever is more.

A store has one random 32-byte main key, which never changes. With `seed = main_key || store_id`:

| Key | `derive_key` context | What for |
|---|---|---|
| data name | `vde-keeping v1 data piece` | `id = keyed_hash(key, piece)` of a part of a file |
| listing name | `vde-keeping v1 listing piece` | the same for a part of a listing |
| seal | `vde-keeping v1 seal` | everything that is sealed, but for the main key |
| witness | `vde-keeping v1 key slot witness` | whether a key slot is as it was written |
| cuts | `vde-keeping v1 cuts` | its first 8 bytes as `u64` seed the places where files are cut |

`bound(tag, id)` is what every seal is bound to (its associated data): `version: u16 || store_id[16] || tag: u8 || id[16]`, 35 bytes. An object that is moved to another name, place, kind or store does not open.

| Tag | What | After `bound(tag, id)` |
|---|---|---|
| 1 | frame of a pack | `number: u32 \|\| kind: u8 \|\| squeezed: u8 \|\| raw_len: u32` |
| 2 | header of a pack | `pack_size: u64 \|\| header_len: u64` |
| 3, 4, 5, 6 | index, snapshot, claim, retirement | nothing |
| 7 | end of a pack | `pack_size: u64` |

All objects but key slots begin with a preamble of 26 bytes: `magic[8] || version: u16 || id[16]`, where the id is the one of the path (`store_id` for `config`).

## `config` (34 bytes, not sealed)

The preamble with the magic `VDEKCFG\0`, and the first 8 bytes of `blake3::hash(preamble)`. It only says which store this is. Where it is gone or spoilt, the key slots say so too, and the store still opens.

## `keys/<id>.key` (175 bytes)

| At | Type | What |
|---|---|---|
| 0 | `[u8; 8]` | `VDEKKEY\0` |
| 8 | `u16` | version, `1` |
| 10 | `[u8; 16]` | `store_id` |
| 26 | `[u8; 16]` | the id in the path |
| 42 | `u8` | `1` password, `2` recovery key |
| 43 | `[u8; 16]` | salt |
| 59 | `u32` | memory in KiB (`0` for a recovery key) |
| 63 | `u32` | passes (`0`) |
| 67 | `u32` | lanes (`0`) |
| 71 | `[u8; 72]` | the main key, sealed, bound to bytes `0..71` |
| 143 | `[u8; 32]` | witness: `keyed_hash(witness key, bytes 0..143)` |

The key that seals the main key is

- for a password: `Argon2id(version 0x13, password in UTF-8, salt, memory, passes, lanes, 32 bytes)`;
- for a recovery key: `keyed_hash(recovery_key, "vde-keeping v1 recovery" || store_id || id || salt)`.

The witness lets somebody who opened the store with one key find out that another slot is spoilt before that one is needed.

**What a password costs.** New slots take 256 MiB, 4 passes and 1 lane, which is about 0.3 s here. A slot with less than 64 MiB, 3 passes and 1 lane is neither written nor read, nor one with more than 1 GiB, 8 lanes, or 4 GiB in all passes together. Whoever holds the store can guess for years without being noticed, so the least that OWASP asks of a server that logs many people in each second (46 MiB and 1 pass, or 19 MiB and 2) is not the measure. RFC 9106 names 64 MiB, 3 passes and 4 lanes for where memory is scarce; this is over five times that work, and four times the memory that a card guessing in parallel needs for each guess. The RFC's first choice, 2 GiB, would keep a small or rescued computer from opening its own backup. One lane, because the lanes are reckoned here one after the other: more would take us as long and help only who has the hardware to reckon them at once. None of this saves a weak password. The recovery key has 256 random bits and needs none of it.

**The recovery key on paper** is 56 letters of Crockford's Base32 (`0123456789ABCDEFGHJKMNPQRSTVWXYZ`) in groups of 4 with `-` between: 52 for the 256 bits, highest first, with 4 zero bits after them, and 4 for the lowest 20 bits of the first three bytes, read big-endian, of `derive_key("vde-keeping v1 recovery check", recovery_key)`. Who reads it skips spaces and `-`, takes small letters, and takes `O` for `0` and `I` and `L` for `1`.

## Packs

```
preamble, magic VDEKPCK\0          26 bytes
frames, each sealed                one after the other
header, sealed                     header_len bytes, filled up with zeros before it is sealed
end: header_len as u64, sealed     48 bytes
```

To read a pack by itself: open the last 48 bytes, then the `header_len` bytes before them. The plain header is

- `frame_count: u32`, `piece_count: u32`
- for each frame `kind: u8` (`0` data, `1` listing), `squeezed: flag`, `sealed_len: u32`, `pieces: u32`
- for each piece `id[32]`, `len: u32`
- zeros.

Frames lie from byte 26 on in that order, `sealed_len` bytes each, and hold the next `pieces` pieces one after the other. `raw_len`, which the seal is bound to, is the sum of their lengths. A frame holds at least one piece and at most 2 MiB, a piece at least one byte.

Pieces of 128 KiB and more get a frame of their own. Smaller ones are put together until a frame holds 256 KiB, parts of files and parts of listings apart. A shared frame stays below 384 KiB, which is the most that is fetched and opened for one small file, and the files beside it are in the same frame.

**Sizes.** A pack has 64 KiB, or a length between there and 16 MiB that is a multiple of a sixteenth of the power of two below it (between 1 and 2 MiB in steps of 64 KiB). What was filled up is 6 % at most and about 3 % on average, and how much was filled up is itself sealed.

**Cuts.** Files are cut with FastCDC (the 2020 form, normalisation 1, seeded) into 128 KiB at least, 512 KiB mostly and 2 MiB at most, listings into 16, 64 and 256 KiB. Who reads needs none of this.

## Indexes, snapshots, claims and retirements

Each is the preamble and one sealed blob. Inside: `squeezed: flag`, `body: bytes`, then zeros up to one of the sizes above, beginning at 1 KiB. The body, unsqueezed where the flag says so, is at most 32 MiB and holds

- **index** (`VDEKIDX\0`): a list of `pack_id[16]`, `pack_size: u32`, and then as in the header of that pack without the zeros. Indexes can be lost: everything in them stands in the packs.
- **snapshot** (`VDEKSNP\0`): `created: i64`, `finished: i64` (nanoseconds since 1970), `computer[16]` (`derive_key("vde-keeping v1 computer", machine id)`, its first half), `hostname: bytes`, `root: bytes`, `has_parent: flag` and if so `parent[16]`, `tags: list of bytes` (UTF-8), eight counts as `u64` but for the last, a `flag` (files, folders, other entries, bytes in files, bytes added to the store, files that changed while they were read, entries that could not be read, whether btrfs froze the folder), and the node of the folder itself, called `top`.
- **claim** (`VDEKCLM\0`): `started: i64`, `beat: i64`, `seen: list of retirement ids`.
- **retirement** (`VDEKRET\0`): `marked: i64`, `not_before: i64`, `packs: list of ids`, `indexes: list of ids`.

## Folders

The listing of a folder is its nodes one after the other, ordered by the bytes of their names, none twice. It is cut into pieces of kind 1, and the node of the folder names them. An empty folder names none.

A node is

- `name: bytes`: 1 to 255 bytes, no `/`, no zero byte, not `.` or `..`
- `sort: u8` and then
  - `0` file: `size: u64`, `link: u64`, a list of spans whose lengths add up to `size`, each `0`, `id[32]`, `len: u32` for a piece, or `1`, `len: u64` for a hole. Files of one snapshot with the same `link` other than 0 were one file with several names.
  - `1` folder: a list of `id[32]`, `len: u32`
  - `2` soft link: `target: bytes`
  - `3` pipe
  - `4` character device, `5` block device: `major: u32`, `minor: u32`
- `mode: u32`, `uid: u32`, `gid: u32`
- `mtime`, `ctime`, `atime`, each `i64` seconds and `u32` nanoseconds
- `inode: u64`
- `flags: u32`: bit 0, it changed while it was read; bit 1, it had changed so shortly before that the next run reads it again
- `attributes: list of (name: bytes, value: bytes)`, access lists among them as `system.posix_acl_access` and `system.posix_acl_default`

A store is somebody else's until proven otherwise. Who reads refuses folders nested deeper than 500, listings longer than 512 MiB, more than 1 GiB of listings open at once, and more entries than the snapshot says it has.

## Why nothing in use is deleted

Several computers write into one store at once, without a lock, as a lock outlives who took it. Deleting is done in two steps that lie a day apart.

**What is asked of a store.** After a put is done, everybody can get the object. A listing may lag, but by less than half the grace (12 hours), and nobody's view goes backwards: who is shown one change is shown every change before it. A drive, and S3 since 2020, show everything at once. A share that remembers each folder apart, as NFS does for up to a minute, keeps the second within each folder only; what that leaves open is said below.

**A run**

1. reads the retirements and puts a claim that names them,
2. waits until its claim is listed, and reads the retirements again. A store that does not list it for ten minutes is given up on,
3. builds on pieces that are there already, but never on a pack that a retirement names,
4. puts its packs and then an index of them, and renews its claim each hour by a new one that names the same retirements,
5. looks whether it can rely on what it built on: if its claim was taken away it takes a new one as in 1 and 2 and sees whether a pack it built on or put itself is named now, and in any case whether all of them are still listed,
6. puts its snapshot, and waits until it is listed. If that takes longer than half a minute it goes on, but leaves its claim standing in the end,
7. looks as in 5 again. If it cannot rely on it, it deletes its snapshot and begins anew, five times at most,
8. deletes its claim.

**Marking**, the first step of thinning, does nothing while any claim stands. It carries pieces from packs that are mostly waste into new ones, puts a new index, and last a retirement that names the packs and indexes that are to go, and the time before which they must not. It deletes nothing.

**Sweeping**, the second step,

1. reads the retirements,
2. reads the claims. Those whose last beat is more than 72 hours away in either direction, or which cannot be read, it deletes, and lists again, until there is none, and none that is listed but gone,
3. goes on only with retirements whose time has come and which every claim that stands names as seen,
4. reads every snapshot and every listing. If one cannot be read, it deletes nothing,
5. sees for each needed piece in a pack that goes to it that the piece can be read from a pack that no retirement names, and if it cannot, carries it into a new pack, put and indexed before anything is deleted. A pack with a needed piece that cannot be read anywhere stays,
6. deletes the packs, then the indexes, and the retirement last.

**The argument.** Say a backup B needs a piece that lies in pack P, and a sweep W deletes P because retirement R names it. Either W saw the snapshot of B in its step 4, or it did not.

*It saw it.* Then the piece was read from another pack Q, or put into one. Q can go too, if another retirement names it, by a sweep that sees to the piece in the same way. The two could only rely on each other's pack, each not knowing of the other's retirement. But one of the two was put first, and who sees the later sees the earlier. So one of the two sweeps knew both, and carried the piece into a third pack.

*It did not see it.* Then look at the claim of B when W read the claims, which was after W had seen R.

- It was not there yet. Then it was put after R, since W would have been shown it otherwise. B waited until it saw its claim, so it saw R, and did not build on P.
- It stood. Then it names R, or W would not have gone on; so B saw R, and did not build on P.
- It was gone because B was done. Then the snapshot had been put before. Whoever is shown that the claim is gone is shown the snapshot, and W waited for that. So W saw it after all.
- It was taken away as stale, by W or another sweep. Then B finds that out in its step 5 or 7, after which it reads the retirements anew. If R is still there, B begins again. If R is gone, P went before it, and B finds that P is not listed.

What B put itself is needed by nobody until its snapshot is there, and could be marked as waste once its claim was taken away. It counts as built on, so the last point covers it.

After a crash in the middle of sweeping, the retirement is still there, and the next sweep goes through all of it again. Indexes that name packs that are gone do no harm: a pack counts only if it is listed.

**What is left open**

- Where each folder is remembered apart, the grace makes up for all but one case: a run that began before R, went on for longer than the grace and ended in the very minute of the sweep, on a computer that had listed `snapshots/` shortly before. Its claim can then be seen as gone and its snapshot not yet be seen. Mounting such a share so that folders are not remembered (`actimeo=0` for NFS) closes it. No share has been tried yet.
- A computer that slept for more than 72 hours between its steps 6 and 7 and then loses its power leaves a snapshot that may lack pieces. It never reported the backup as done, and `check` names what is missing.
- A clock that is a day ahead leaves only the order of things to stand for the grace, which is enough on a drive. A clock that is a year ahead when it marks puts the deleting off by a year. Neither loses anything.

`tests/beside.rs` plays four computers, whose clocks are wrong by up to a day either way, against each other in a random order, one step at a time, with listings up to five changes behind, sleeps of up to eight days and computers that die, and reads every backup that was reported as done. It prints its seed; `VDE_KEEPING_SEED` and `VDE_KEEPING_TRIES` repeat or lengthen it. Nine of these rules were taken out one at a time, and each time a test noticed.

## What survives a power cut

An object is written to a `.tmp.` file, synced, given its name only if nothing has that name (`renameat2` with `RENAME_NOREPLACE`, or a hard link where there is no such rename; where there is neither, it is looked for first, which two writers at once could both pass, but for their random ids), synced again under its name, and its folder is synced. New folders are synced together with the one they lie in. The second sync is for FAT, which writes a file's length to its name only then: without it, every object written shortly before a power cut had a length of zero.

Where a file system cannot sync a folder (`EINVAL`; FAT, exFAT, NTFS, ext4 and btrfs all can), the whole file system is synced.

A cut leaves, at worst, `.tmp.` files and, on FAT, names without a length. Both are cleared by the first thinning a day later by the clock of the drive, so that a run that goes on is not hit. An empty snapshot or key slot stays and is reported, as it may have been a good one.

A change of password puts the new slot, reads it back, and only then deletes the old ones.

## What who holds the store can see and do

They see how much there is and how much each run adds (to a sixteenth), when runs take place, how many objects of each kind there are, and which packs and parts of them are read. They do not learn names, sizes of files, which pieces belong together, or whether a file they know is in it: names of pieces and the places of cuts depend on the main key.

They cannot change, mix up, swap or make objects without being noticed. They can delete things, and put a whole older state of the store back. A missing pack is found by `check`; a missing snapshot, or an older state that is whole in itself, cannot be told from a store that was always so by the store alone. Who wants to notice has to remember the newest snapshot elsewhere.

**A new password locks nobody out who had the old one and a copy of the store**: the main key stays the same, and the old slot opens it. That takes a new store.
