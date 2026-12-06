/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* D5 branches to 0x40200000 with the Preloader USB-loop frame still live. */
    .section .text.start, "ax", %progbits
    .p2align 4
    .global _start
    .type _start, %function
_start:
    bti jc
    stp x29, x30, [sp, #-16]!
    mov x29, sp
    bl pnd110_rpc_main
    cmp w0, #1
    ldp x29, x30, [sp], #16
    b.eq pnd110_rpc_continue
    ret
    .size _start, .-_start
