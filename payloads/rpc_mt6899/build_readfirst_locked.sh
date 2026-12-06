#!/usr/bin/env sh
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
out=${1:-"$root/../../target/rpc_mt6899/readfirst_locked"}
mkdir -p "$out"
clang_bin=${CLANG:-clang}
objcopy_bin=${LLVM_OBJCOPY:-llvm-objcopy}
objdump_bin=${LLVM_OBJDUMP:-llvm-objdump}
readelf_bin=${LLVM_READELF:-llvm-readelf}
nm_bin=${LLVM_NM:-llvm-nm}

common_flags="--target=aarch64-none-elf -march=armv8.5-a -mgeneral-regs-only -mstrict-align -mbranch-protection=bti -O2 -fno-optimize-sibling-calls -ffreestanding -fno-builtin -fno-stack-protector -fno-pic -fno-pie -fdata-sections -ffunction-sections -Wall -Wextra -Werror"
defines="-DPND110_RPC_HOOK=1 -DPND110_RPC_NOMAP=1 -DPND110_RPC_LOCKED=1"
objects=""
for name in rpc_core rpc_sha256 rpc_target; do
    # shellcheck disable=SC2086
    "$clang_bin" $common_flags $defines -c \
        "$root/$name.c" -o "$out/locked-$name.o"
    objects="$objects $out/locked-$name.o"
done
for name in rpc_entry rpc_continue rpc_memcpy rpc_readfirst_preflight rpc_watchdog ufs_hook_readfirst; do
    # shellcheck disable=SC2086
    "$clang_bin" $common_flags $defines -c \
        "$root/$name.S" -o "$out/locked-$name.o"
    objects="$objects $out/locked-$name.o"
done
# shellcheck disable=SC2086
"$clang_bin" --target=aarch64-none-elf -nostdlib -static -fuse-ld=lld \
    -Wl,-T,"$root/rpc.ld" -Wl,--build-id=none -Wl,--gc-sections \
    -Wl,--no-undefined $objects -o "$out/rpc_hook_readfirst_locked.elf"
"$objcopy_bin" -O binary "$out/rpc_hook_readfirst_locked.elf" \
    "$out/rpc_hook_readfirst_locked.bin"
"$readelf_bin" -r "$out/rpc_hook_readfirst_locked.elf" \
    > "$out/rpc_hook_readfirst_locked.relocations.txt"
"$readelf_bin" -h "$out/rpc_hook_readfirst_locked.elf" \
    > "$out/rpc_hook_readfirst_locked.elf-header.txt"
"$objdump_bin" -d "$out/rpc_hook_readfirst_locked.elf" \
    > "$out/rpc_hook_readfirst_locked.disasm.txt"
"$nm_bin" -n "$out/rpc_hook_readfirst_locked.elf" \
    > "$out/rpc_hook_readfirst_locked.symbols.txt"
grep -q 'There are no relocations' "$out/rpc_hook_readfirst_locked.relocations.txt"
grep -q 'Type:.*EXEC' "$out/rpc_hook_readfirst_locked.elf-header.txt"
grep -q 'Entry point address:.*0x40200000' "$out/rpc_hook_readfirst_locked.elf-header.txt"
grep -q 'pnd110_nomap_preflight$' "$out/rpc_hook_readfirst_locked.symbols.txt"
if grep -q 'pnd110_map_stage$' "$out/rpc_hook_readfirst_locked.symbols.txt"; then
    echo 'native page mapper unexpectedly linked into locked helper' >&2
    exit 1
fi
first_word=$(od -An -tx1 -N4 "$out/rpc_hook_readfirst_locked.bin" | tr -d ' \n')
[ "$first_word" = df2403d5 ]
if awk -F '\t' 'NF >= 3 && $3 ~ /(^|[^[:alnum:]_])[vqdsh][0-9][0-9]?([^[:alnum:]_]|$)/ { print; bad=1 } END { exit !bad }' "$out/rpc_hook_readfirst_locked.disasm.txt"; then
    echo 'unexpected FP/SIMD operand in locked helper' >&2
    exit 1
fi
size=$(wc -c < "$out/rpc_hook_readfirst_locked.bin")
[ "$size" -le 1048576 ]
printf 'rpc_hook_readfirst_locked: %s bytes\n' "$size"
