/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* Clang's strict-alignment lowering needs a freestanding byte-copy helper. */
    .text
    .p2align 4
    .global memcpy
    .type memcpy, %function
memcpy:
    bti c
    mov x3, x0
    cbz x2, .Ldone
.Lcopy:
    ldrb w4, [x1], #1
    strb w4, [x3], #1
    subs x2, x2, #1
    b.ne .Lcopy
.Ldone:
    ret
    .size memcpy, .-memcpy
