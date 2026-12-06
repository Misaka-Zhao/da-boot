/* SPDX-License-Identifier: AGPL-3.0-or-later */
#ifndef PND110_RPC_H
#define PND110_RPC_H

#include <stdint.h>

#define PND110_RPC_VERSION 1u
#define PND110_RPC_TARGET 0x60700000u
#define PND110_RPC_LENGTH 0x00991000u
#define PND110_RPC_CHUNK 0x1000u
#define PND110_RPC_TIMEOUT_MS 30000u
#define PND110_RPC_HOOK_FLAG 1u

/* send/recv must return zero only after transferring the whole buffer. */
struct pnd110_rpc_io {
    void *context;
    int (*send)(void *context, const void *buffer, uint32_t length);
    int (*recv)(void *context, void *buffer, uint32_t length,
                uint32_t timeout_ms);
    void (*sync)(void *context);
    int (*prepare)(void *context);
    int (*commit)(void *context);
};

/* Zero means the complete image was echoed, hashed and host approved. */
int pnd110_rpc_transfer(const struct pnd110_rpc_io *io, uint8_t *target,
                        uint32_t target_length, uint32_t flags);

void pnd110_rpc_sha256(const uint8_t *data, uint32_t length,
                       uint8_t digest[32]);

#if PND110_RPC_NOMAP || PND110_RPC_LONG_CONTROL
void pnd110_rpc_watchdog_kick(void);
#endif

#endif
