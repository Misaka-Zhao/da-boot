/* SPDX-License-Identifier: AGPL-3.0-or-later */
/*
 * No-map PND110 read-first hook preflight. This leaf function reads only exact Preloader
 * state and rejects any different stage, hook entry, UFS node or callback.
 * It does not call the native page-table mapper or modify page tables.
 * x0 = hook entry; x1 = stage physical address; w2 = stage length.
 */
    .text
    .p2align 4
    .global pnd110_nomap_preflight
    .type pnd110_nomap_preflight, %function
pnd110_nomap_preflight:
    bti c
    mrs x9, sctlr_el3
    tbnz x9, #0, .Linvalid

    movz x9, #0x4020, lsl #16
    cmp x0, x9
    b.lo .Linvalid
    movz x9, #0x4030, lsl #16
    adds x10, x0, #0x1f0
    b.cs .Linvalid
    cmp x10, x9
    b.hi .Linvalid
    ldr w10, [x0]
    movz w11, #0x245f
    movk w11, #0xd503, lsl #16    /* BTI C */
    cmp w10, w11
    b.ne .Linvalid

    movz x9, #0x6070, lsl #16
    cmp x1, x9
    b.ne .Linvalid
    movz w9, #0x1000
    movk w9, #0x99, lsl #16
    cmp w2, w9
    b.ne .Linvalid
    add x9, x1, x2
    movz x10, #0x1000
    movk x10, #0x6109, lsl #16
    cmp x9, x10                     /* exact end 0x61091000 */
    b.ne .Linvalid

    movz x9, #0x5a18
    movk x9, #0x211, lsl #16       /* UFS node 0x02115A18 */
    ldr w10, [x9]
    cmp w10, #2
    b.ne .Linvalid
    ldr w10, [x9, #4]
    cmp w10, #0x1000
    b.ne .Linvalid
    ldr x10, [x9, #0x30]
    movz x11, #0x4580
    movk x11, #0x209, lsl #16      /* stock read 0x02094580 */
    cmp x10, x11
    b.ne .Linvalid

    mov w0, wzr
    ret
.Linvalid:
    movn w0, #0
    ret
    .size pnd110_nomap_preflight, .-pnd110_nomap_preflight
