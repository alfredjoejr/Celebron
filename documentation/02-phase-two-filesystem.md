# Celebron OS — Phase 2 Filesystem

> **Status:** In progress — volume format and copy-on-write root publication foundation.

Phase 2 builds the custom Copy-on-Write (CoW) and semantic filesystem as an isolated
userspace server. The first implementation step is the `celebron-fs-core` `no_std`
crate: it defines the 4 KiB block-device interface and a versioned, checksummed volume
superblock with two copies. The initial format reserves blocks 0 and 1 and leaves the
root block unset until a metadata tree is implemented. `commit_root` flushes previously
written metadata, writes the next generation to the inactive superblock, and flushes
again before publishing that root in memory. Mount selects the newest valid copy.

## Milestones

- [x] Define the block-device interface and initial versioned volume format.
- [x] Format a volume and mount it by selecting the newest valid superblock copy.
- [x] Publish a new metadata root through the inactive, generation-tagged superblock.
- [ ] Implement durable CoW metadata roots, snapshot creation, and crash recovery.
- [ ] Implement the filesystem server and its capability-gated IPC protocol.
- [ ] Add the semantic metadata/index layer.
- [ ] Integrate userspace block drivers and verify on a virtual disk.

The current core does not yet write file data or implement a metadata tree or snapshots.
Root publication relies on the device honoring `flush`; a failed commit must be resolved
by remounting because the new superblock may have reached storage despite an I/O error.
