# PND110 / MT6899 RAM LK staging

This target-specific branch prepares a virtual `lk.img` and an AArch64 RPC
helper for temporary LK boot. It writes no persistent storage partition.

## Prerequisites

- The exact PND110 17.0.0.156 Preloader and stock `lk.img` files.
- A Preloader D8 command session already initialized by an external transport
  that accepts the supplied DA1 image. Session setup is outside this tree.
- An externally prepared DA1 image whose entry bytes contain the helper built
  below. The host checks the helper hash, DA1 length and helper prefix before
  sending it.

The host connects to the existing D8 session and performs D7/D5 and the RPC
transfer. It does not prepare, authorize or modify the DA1 image.
This standalone transport has been checked offline; its external session
handoff has not been tested end to end.

## Build

Build the host with `cargo build -p da-boot --bin pnd110-lk-boot --release`.
Build the read-first AArch64 helper with
`sh payloads/rpc_mt6899/build_readfirst.sh`. For the optional locked-Preloader
final body-auth branch patch, build
`sh payloads/rpc_mt6899/build_readfirst_locked.sh` instead.

## Run

```text
pnd110-lk-boot --preloader PRELOADER --stock-lk STOCK_LK \
  --custom-lk CUSTOM_LK --helper HELPER --da1 PREPARED_DA1 --run
```

Use `--locked-preloader` with the helper from `build_readfirst_locked.sh` when
that branch patch is required. This variant has only been built and checked
offline. The patch preserves the preceding certificate checks but changes a
final body-auth branch in a loader that also handles AEE, so the AEE body check
is affected for that boot.

The custom input must be a raw `0x1D3E10`-byte LK body or an MTK LK component
or partition image containing a body of that exact length. The host copies only
this first LK body into the exact stock container and patches its in-memory
BL2_EXT copy to read the staged body. The staged image disappears on reboot.
