/* SPDX-License-Identifier: AGPL-3.0-or-later */
#include "rpc_pnd110.h"

#include <stdint.h>

#if PND110_RPC_HOOK
extern char pnd110_ufs_read_hook;
extern volatile uint64_t pnd110_ufs_ready;
#if PND110_RPC_NOMAP
extern int pnd110_nomap_preflight(const void *hook, uintptr_t stage,
                                  uint32_t length);
#else
extern int pnd110_map_stage(const void *hook, uint64_t length);
#endif
extern int pnd110_install_ufs_hook(void);
#endif

typedef int (*native_send_fn)(const void *, uint32_t);
typedef int (*native_recv_fn)(void *, uint32_t, uint32_t);

static int usb_send(void *context, const void *buffer, uint32_t length)
{
    native_send_fn send = (native_send_fn)(uintptr_t)0x0205f004u;
    (void)context;
    return send(buffer, length);
}

static int usb_recv(void *context, void *buffer, uint32_t length,
                    uint32_t timeout_ms)
{
    native_recv_fn recv = (native_recv_fn)(uintptr_t)0x0205f038u;
    (void)context;
    return recv(buffer, length, timeout_ms);
}

static void memory_sync(void *context)
{
    (void)context;
#if PND110_RPC_NOMAP
    pnd110_rpc_watchdog_kick();
#endif
    __asm__ volatile("dsb sy" ::: "memory");
}

#if PND110_RPC_HOOK
static int prepare_hook(void *context)
{
    (void)context;
#if PND110_RPC_NOMAP
    return pnd110_nomap_preflight(&pnd110_ufs_read_hook,
                                  (uintptr_t)PND110_RPC_TARGET,
                                  PND110_RPC_LENGTH);
#else
    return pnd110_map_stage(&pnd110_ufs_read_hook, 0x190u);
#endif
}

static int commit_hook(void *context)
{
    int result;
    (void)context;
    pnd110_ufs_ready = 1u;
    /* The D7 image was written as data before the Preloader re-enables I. */
    __asm__ volatile("dsb sy\nic iallu\ndsb sy\nisb" ::: "memory");
    result = pnd110_install_ufs_hook();
    if (result != 0) {
        pnd110_ufs_ready = 0u;
        __asm__ volatile("dsb sy" ::: "memory");
    }
#if PND110_RPC_NOMAP
    else {
        /* Host GO was accepted; refresh WDT before leaving the RPC. */
        pnd110_rpc_watchdog_kick();
    }
#endif
    return result;
}
#endif

/* Return 1 when the selected build must run a guarded boot continuation. */
int pnd110_rpc_main(void)
{
    struct pnd110_rpc_io io;
    int result;

    io.context = (void *)0;
    io.send = usb_send;
    io.recv = usb_recv;
    io.sync = memory_sync;
#if PND110_RPC_HOOK
    io.prepare = prepare_hook;
    io.commit = commit_hook;
#else
    io.prepare = (void *)0;
    io.commit = (void *)0;
#endif
    result = pnd110_rpc_transfer(&io, (uint8_t *)(uintptr_t)PND110_RPC_TARGET,
                                 PND110_RPC_LENGTH,
#if PND110_RPC_HOOK
                                 PND110_RPC_HOOK_FLAG
#else
                                 0u
#endif
    );
    if (result != 0)
        return result;
#if PND110_RPC_HOOK
    return 1;
#else
    return 0;
#endif
}
