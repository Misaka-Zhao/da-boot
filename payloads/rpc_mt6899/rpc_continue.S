/* SPDX-License-Identifier: AGPL-3.0-or-later */
/*
 * _start restores the original D5 SP/X29/X30 before branching here.
 * Upload-only returns to D8. The hook path uses the exact-ROM two-frame
 * direct-main XPACI continuation and normal-mode handoff. A failed guard
 * returns to D8 and uninstalls the RAM hook.
 */
    .text
    .p2align 4
    .global pnd110_rpc_continue
    .type pnd110_rpc_continue, %function
pnd110_rpc_continue:
    bti jc
#if PND110_RPC_HOOK
    /* D5 cleared EnIA and erased APIA keys; never authenticate stale LRs. */
    mrs x8, sctlr_el3
    tbnz x8, #31, .Lfailed
    add x8, sp, #0x80
    cmp x29, x8
    b.ne .Lfailed

    /* Inner saved LR must return to the exact outer USB listener. */
    mov x9, x29
    ldp x12, x10, [x9]
    xpaci x10
    movz x11, #0xee38
    movk x11, #0x0205, lsl #16
    cmp x10, x11
    b.ne .Lfailed

    /* The outer frame must be the direct-main path observed on this ROM. */
    add x8, x9, #0xb0
    cmp x12, x8
    b.ne .Lfailed
    ldr x13, [x12, #8]
    xpaci x13
    movz x11, #0x47fc
    movk x11, #0x0206, lsl #16
    cmp x13, x11
    b.ne .Lfailed

#if PND110_RPC_LOCKED
    /*
     * On the exact PND110 Preloader, lock state 4 leaves W22 nonzero in the
     * shared partition image loader. Its final body-auth branch is a CBZ at
     * runtime 0x0207866C. Check the stock instruction before any RAM patch.
     * Certificate and header verification remain in their original path.
     */
    movz x14, #0x866c
    movk x14, #0x0207, lsl #16
    ldr w15, [x14]
    movz w16, #0x0256
    movk w16, #0x3400, lsl #16
    cmp w15, w16
    b.ne .Lfailed
#endif

    /*
     * The upload can run for tens of seconds. Inner [FP+0x40] is the saved
     * outer X22 listener timestamp, restored by the inner epilogue. Refresh
     * it using the same native millisecond clock as sub_215DB88. Preserve
     * the D5 LR and all guarded values across the native call.
     */
    sub sp, sp, #48
    stp x29, x30, [sp]
    stp x9, x10, [sp, #16]
    stp x12, x13, [sp, #32]
    mov x0, xzr
    movz x16, #0xfdac
    movk x16, #0x0208, lsl #16
    blr x16
    mov x17, x0
    ldp x12, x13, [sp, #32]
    ldp x9, x10, [sp, #16]
    ldp x29, x30, [sp]
    add sp, sp, #48
    cbz x17, .Lfailed

#if PND110_RPC_NOMAP
    /*
     * Exact-ROM FASTBOOT branch for normal-mode handoff:
     * runtime 0x020650BC MOV W9,#0x63 -> MOV W9,#0. The outer callback still
     * returns 1 and replies TOOBTSAF, while main keeps normal boot mode.
     */
    movz x14, #0x50bc
    movk x14, #0x0206, lsl #16
    ldr w15, [x14]
    movz w16, #0x0c69
    movk w16, #0x5280, lsl #16
    cmp w15, w16
    b.ne .Lfailed
    movz w15, #0x0009
    movk w15, #0x5280, lsl #16
    str w15, [x14]
    dsb sy
    ic iallu
    dsb sy
    isb
    ldr w16, [x14]
    cmp w16, w15
    b.ne .Lfailed
#endif

#if PND110_RPC_LOCKED
    /* CBZ W22,+0x48 -> B +0x48: skip only the final body-auth call. */
    movz x14, #0x866c
    movk x14, #0x0207, lsl #16
    ldr w15, [x14]
    movz w16, #0x0256
    movk w16, #0x3400, lsl #16
    cmp w15, w16
    b.ne .Lfailed
    movz w15, #0x0012
    movk w15, #0x1400, lsl #16
    str w15, [x14]
    dsb sy
    ic iallu
    dsb sy
    isb
    ldr w16, [x14]
    cmp w16, w15
    b.ne .Lfailed
#endif

    str x17, [x9, #0x40]
    str x10, [x9, #8]
    str x13, [x12, #8]
    dsb sy

    /* Host sends FASTBOOT only after receiving this complete marker. */
    stp x29, x30, [sp, #-16]!
    adr x0, .Lpass_marker
    mov w1, #16
    movz x16, #0xf004
    movk x16, #0x0205, lsl #16
    blr x16
    ldp x29, x30, [sp], #16
    cbnz w0, .Lfailed

    movz x16, #0xa1e8
    movk x16, #0x0200, lsl #16
    ret x16

.Lfailed:
    /* Restore the stock UFS callback before returning to D8. */
    stp x29, x30, [sp, #-16]!
#if PND110_RPC_HOOK
    bl pnd110_uninstall_ufs_hook
#endif
    adr x0, .Lfail_marker
    mov w1, #16
    movz x16, #0xf004
    movk x16, #0x0205, lsl #16
    blr x16
    ldp x29, x30, [sp], #16
#endif
    ret
    .size pnd110_rpc_continue, .-pnd110_rpc_continue

#if PND110_RPC_HOOK
    .p2align 4
.Lpass_marker:
#if PND110_RPC_LOCKED
    .ascii "PND110-AUTH-PASS"
.Lfail_marker:
    .ascii "PND110-AUTH-FAIL"
#elif PND110_RPC_NOMAP
    .ascii "PND110-MODE-PASS"
.Lfail_marker:
    .ascii "PND110-MODE-FAIL"
#else
    .ascii "PND110-2LR-PASS\n"
.Lfail_marker:
    .ascii "PND110-2LR-FAIL\n"
#endif
#endif
