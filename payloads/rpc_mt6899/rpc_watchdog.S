/* SPDX-License-Identifier: AGPL-3.0-or-later */
/*
 * The exact Preloader WDT restart at runtime 0x02097E88 writes 0x1971 to
 * physical MMIO 0x1C00B008. Keep the no-map D5 RPC alive across its long
 * upload and SHA scan without depending on erased EL3 PAC keys.
 */
    .text
    .p2align 4
    .global pnd110_rpc_watchdog_kick
    .type pnd110_rpc_watchdog_kick, %function
pnd110_rpc_watchdog_kick:
    bti c
    movz x8, #0xb008
    movk x8, #0x1c00, lsl #16
    movz w9, #0x1971
    str w9, [x8]
    dsb sy
    ret
    .size pnd110_rpc_watchdog_kick, .-pnd110_rpc_watchdog_kick
