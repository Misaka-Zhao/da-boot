/* SPDX-License-Identifier: AGPL-3.0-or-later */
/*
 * PND110 Preloader UFS read-first interception, for a complete RAM lk.img.
 *
 * This is a callable fragment, not a DA entry point. Before setting
 * pnd110_ufs_ready, the caller must ensure 0x60700000..0x61091000 is
 * CPU-accessible (SCTLR_EL3.M=0, or an explicit EL3 mapping), upload and
 * verify all 0x991000 bytes, and make data and this callback's instructions
 * coherent for CPU reads and instruction fetches.
 * D5 disables the EL3 MMU before entering the DA; do not rely on that state
 * surviving a different resume path without checking it.
 *
 * ABI at node+0x30: int read(node, lu_lba, block_count, dst, part_id).
 * part_id is one-based: 3 selects UFS LU2 in the original callback.
 * The node block size is 0x1000. For a virtual-image hit, perform the stock
 * UFS read first, then replace its successful result with RAM bytes. This
 * preserves UFS tag allocation, command submission and completion behavior.
 * All other reads retain the stock callback.
 */

    .text
    .p2align 4

    .equ PND110_UFS_NODE,     0x02115a18
    .equ PND110_UFS_SLOT,     0x02115a48
    .equ PND110_ORIG_READ,    0x02094580
    .equ PND110_LK_LBA,       0x0005cb00
    .equ PND110_LK_BLOCKS,    0x991
    .equ PND110_LK_RAM,       0x60700000

    .global pnd110_ufs_read_hook
    .type pnd110_ufs_read_hook, %function
pnd110_ufs_read_hook:
.Lread_hook:
    bti c

    /* A direct call, another storage node, or another LU is unmodified. */
    movz x9, #0x5a18
    movk x9, #0x211, lsl #16
    cmp x0, x9
    b.ne .Loriginal
    cmp w4, #3
    b.ne .Loriginal
    ldr w10, [x0]
    cmp w10, #2
    b.ne .Loriginal
    ldr w10, [x0, #4]
    cmp w10, #0x1000
    b.ne .Loriginal

    /* An unarmed hook never reads the possibly unmapped RAM source. */
    adr x9, .Lready
    ldr x9, [x9]
    cmp x9, #1
    b.ne .Loriginal

    /* x1 is an absolute LU2 LBA, not an lk_a-relative block number. */
    movz w9, #0xcb00
    movk w9, #0x5, lsl #16
    subs w10, w1, w9
    b.lo .Loriginal
    cmp w10, #PND110_LK_BLOCKS
    b.hs .Loriginal

    /* A partial read beyond the supplied image is an error. */
    cbz w2, .Linvalid
    cbz x3, .Linvalid
    movz w11, #PND110_LK_BLOCKS
    sub w11, w11, w10
    cmp w2, w11
    b.hi .Linvalid

    /* Preserve ABI callee-saved registers and the exact original arguments. */
    paciasp
    stp x29, x30, [sp, #-0x30]!
    stp x19, x20, [sp, #0x10]
    str x21, [sp, #0x20]
    mov x29, sp
    mov x19, x3
    uxtw x20, w2
    uxtw x21, w10

    /* Direct call to the stock function avoids recursion through node+0x30. */
    movz x16, #0x4580
    movk x16, #0x209, lsl #16
    blr x16
    cbnz w0, .Lread_done

    movz x9, #0x6070, lsl #16
    add x9, x9, x21, lsl #12
    lsl x11, x20, #12
    tst x19, #0xF
    b.ne .Lbyte_copy

    /* Both source and destination are 16-byte aligned in the usual path. */
    lsr x12, x11, #5
.Lcopy32:
    ldp x13, x14, [x9], #16
    ldp x15, x16, [x9], #16
    stp x13, x14, [x19], #16
    stp x15, x16, [x19], #16
    subs x12, x12, #1
    b.ne .Lcopy32
    b .Lcopied

.Lbyte_copy:
    ldrb w10, [x9], #1
    strb w10, [x19], #1
    subs x11, x11, #1
    b.ne .Lbyte_copy

.Lcopied:
    dsb sy
    mov w0, wzr
.Lread_done:
    ldr x21, [sp, #0x20]
    ldp x19, x20, [sp, #0x10]
    ldp x29, x30, [sp], #0x30
    autiasp
    ret

.Linvalid:
    movn w0, #0
    ret

.Loriginal:
    /* BLR, rather than BR, enters the stock PACIASP function as a call. */
    paciasp
    stp x29, x30, [sp, #-16]!
    mov x29, sp
    movz x16, #0x4580
    movk x16, #0x209, lsl #16
    blr x16
    ldp x29, x30, [sp], #16
    autiasp
    ret
    .size pnd110_ufs_read_hook, .-pnd110_ufs_read_hook

    .p2align 4
    .global pnd110_install_ufs_hook
    .type pnd110_install_ufs_hook, %function
pnd110_install_ufs_hook:
    bti c
    /* Install only after the caller has verified the complete RAM image. */
    adr x9, .Lready
    ldr x9, [x9]
    cmp x9, #1
    b.ne .Linstall_failed

    movz x9, #0x5a18
    movk x9, #0x211, lsl #16
    ldr w10, [x9]
    cmp w10, #2
    b.ne .Linstall_failed
    ldr w10, [x9, #4]
    cmp w10, #0x1000
    b.ne .Linstall_failed

    add x9, x9, #0x30
    ldr x10, [x9]
    movz x11, #0x4580
    movk x11, #0x209, lsl #16
    cmp x10, x11
    b.ne .Linstall_failed

    adr x10, .Lread_hook
    str x10, [x9]
    dsb sy
    mov w0, wzr
    ret

.Linstall_failed:
    movn w0, #0
    ret
    .size pnd110_install_ufs_hook, .-pnd110_install_ufs_hook

    .p2align 4
    .global pnd110_uninstall_ufs_hook
    .type pnd110_uninstall_ufs_hook, %function
pnd110_uninstall_ufs_hook:
    bti c
    movz x9, #0x5a48
    movk x9, #0x211, lsl #16
    ldr x10, [x9]
    adr x11, .Lread_hook
    cmp x10, x11
    b.ne .Luninstall_failed
    movz x10, #0x4580
    movk x10, #0x209, lsl #16
    str x10, [x9]
    dsb sy
    adr x9, .Lready
    str xzr, [x9]
    mov w0, wzr
    ret

.Luninstall_failed:
    movn w0, #0
    ret
    .size pnd110_uninstall_ufs_hook, .-pnd110_uninstall_ufs_hook

    /* Set to 1 only after the complete image is accessible and checked. */
    .p2align 3
    .global pnd110_ufs_ready
pnd110_ufs_ready:
.Lready:
    .quad 0
