/*
 * PND110 BL2_EXT RAM-only LK image redirection.
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * Link this position-independent cave at raw BL2_EXT offset 0xAAE94.
 * The call at 0xA22C wraps only BL33/LK sub_74420. Its three sub_64204
 * calls are redirected to pnd110_read_hook. The stage image is a complete
 * 0x991000-byte lk.img at BL33 mapped destination + 0x10000000.
 */

.text
.p2align 2
.extern pnd110_orig_loader
.extern pnd110_orig_read
.global pnd110_lk_wrapper
pnd110_lk_wrapper:
    bti c
    stp x29, x30, [sp, #-32]!
    mov x29, sp
    movz x16, #0x1000, lsl #16
    add x17, x2, x16
    /* BL33 is mapped into BL2_EXT's high-VA window. */
    lsr x16, x17, #48
    movz x9, #0xffff
    cmp x16, x9
    b.ne .Lbad_image
    ldr w16, [x17]
    movz w9, #0x1688
    movk w9, #0x5888, lsl #16
    cmp w16, w9
    b.ne .Lbad_image
    /* sub_74420 holds SP fixed at wrapper_SP-0xB0 for all three reads.
     * Put the source and a 64-bit marker in the wrapper's 32-byte frame. */
    movz x16, #0x5250
    movk x16, #0x4c4b, lsl #16
    movk x16, #0x4431, lsl #32
    movk x16, #0x504e, lsl #48
    str x16, [sp, #16]
    str x17, [sp, #24]
    bl pnd110_orig_loader
    ldp x29, x30, [sp], #32
    ret
.Lbad_image:
    movn w0, #0
    ldp x29, x30, [sp], #32
    ret

.p2align 4
.global pnd110_read_hook
pnd110_read_hook:
    bti c
    ldr x4, [sp, #0xc0]
    movz x5, #0x5250
    movk x5, #0x4c4b, lsl #16
    movk x5, #0x4431, lsl #32
    movk x5, #0x504e, lsl #48
    cmp x4, x5
    b.ne .Lread_original
    /* Reject a malformed virtual-image read without touching flash. */
    cbz x3, .Lread_invalid
    movz x4, #0x1000
    movk x4, #0x99, lsl #16
    cmp x2, x4
    b.hs .Lread_invalid
    sub x4, x4, x2
    cmp x3, x4
    b.hi .Lread_invalid
    ldr x5, [sp, #0xc8]
    add x5, x5, x2
    mov x6, x1
    mov x7, x3
.Lcopy:
    ldrb w8, [x5], #1
    strb w8, [x6], #1
    subs x7, x7, #1
    b.ne .Lcopy
    mov x0, x3
    ret
.Lread_invalid:
    mov x0, xzr
    ret
.Lread_original:
    b pnd110_orig_read
