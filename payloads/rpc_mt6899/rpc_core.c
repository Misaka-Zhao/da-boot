/* SPDX-License-Identifier: AGPL-3.0-or-later */
#include "rpc_pnd110.h"

static uint32_t read_be32(const uint8_t *p)
{
    return ((uint32_t)p[0] << 24) | ((uint32_t)p[1] << 16) |
           ((uint32_t)p[2] << 8) | (uint32_t)p[3];
}

static void write_be32(uint8_t *p, uint32_t value)
{
    p[0] = (uint8_t)(value >> 24);
    p[1] = (uint8_t)(value >> 16);
    p[2] = (uint8_t)(value >> 8);
    p[3] = (uint8_t)value;
}

static void write_tag(uint8_t *p, char a, char b, char c, char d)
{
    p[0] = (uint8_t)a;
    p[1] = (uint8_t)b;
    p[2] = (uint8_t)c;
    p[3] = (uint8_t)d;
}

static int tag_is(const uint8_t *p, char a, char b, char c, char d)
{
    return p[0] == (uint8_t)a && p[1] == (uint8_t)b &&
           p[2] == (uint8_t)c && p[3] == (uint8_t)d;
}

static int fail(const struct pnd110_rpc_io *io, uint32_t code)
{
    uint8_t frame[8];
    write_tag(frame, 'E', 'R', 'R', '1');
    write_be32(frame + 4, code);
    (void)io->send(io->context, frame, sizeof(frame));
    return -(int)code;
}

int pnd110_rpc_transfer(const struct pnd110_rpc_io *io, uint8_t *target,
                        uint32_t target_length, uint32_t flags)
{
    uint8_t frame[40];
    uint8_t digest[32];
    uint32_t sequence;
    uint32_t offset;
    uint32_t i;

    if (!io || !io->send || !io->recv || !io->sync || !target ||
        target_length != PND110_RPC_LENGTH ||
        (flags != 0u && flags != PND110_RPC_HOOK_FLAG) ||
        (flags == 0u && (io->prepare || io->commit)) ||
        (flags == PND110_RPC_HOOK_FLAG && (!io->prepare || !io->commit)))
        return -1;

    /* The target and image length are fixed by the PND110 memory layout. */
    write_tag(frame, 'P', 'N', 'D', '1');
    write_be32(frame + 4, PND110_RPC_VERSION);
    write_be32(frame + 8, flags);
    write_be32(frame + 12, PND110_RPC_TARGET);
    write_be32(frame + 16, PND110_RPC_LENGTH);
    write_be32(frame + 20, PND110_RPC_CHUNK);
    if (io->send(io->context, frame, 24u) != 0)
        return -2;

    if (io->recv(io->context, frame, 16u, PND110_RPC_TIMEOUT_MS) != 0)
        return fail(io, 3u);
    if (!tag_is(frame, 'P', 'U', 'T', '1') ||
        read_be32(frame + 4) != PND110_RPC_TARGET ||
        read_be32(frame + 8) != PND110_RPC_LENGTH ||
        read_be32(frame + 12) != PND110_RPC_CHUNK)
        return fail(io, 4u);

    /* Hook-capable builds map the stage before any image bytes are accepted. */
    if (io->prepare && io->prepare(io->context) != 0)
        return fail(io, 5u);

    write_tag(frame, 'A', 'C', 'K', '1');
    write_be32(frame + 4, 0u);
    if (io->send(io->context, frame, 8u) != 0)
        return -6;

    for (sequence = 0u, offset = 0u; offset < PND110_RPC_LENGTH;
         ++sequence, offset += PND110_RPC_CHUNK) {
        if (io->recv(io->context, frame, 8u, PND110_RPC_TIMEOUT_MS) != 0)
            return fail(io, 7u);
        if (read_be32(frame) != sequence ||
            read_be32(frame + 4) != PND110_RPC_CHUNK)
            return fail(io, 8u);
        if (io->recv(io->context, target + offset, PND110_RPC_CHUNK,
                     PND110_RPC_TIMEOUT_MS) != 0)
            return fail(io, 9u);

        /* Echo from the destination RAM, not from the USB receive buffer. */
        io->sync(io->context);
        write_tag(frame, 'E', 'C', 'O', '1');
        write_be32(frame + 4, sequence);
        write_be32(frame + 8, PND110_RPC_CHUNK);
        if (io->send(io->context, frame, 12u) != 0 ||
            io->send(io->context, target + offset, PND110_RPC_CHUNK) != 0)
            return -10;
    }

    /* Hash the complete RAM image again, after the final write. */
    io->sync(io->context);
    pnd110_rpc_sha256(target, PND110_RPC_LENGTH, digest);
    write_tag(frame, 'S', 'U', 'M', '1');
    write_be32(frame + 4, PND110_RPC_LENGTH);
    for (i = 0u; i < 32u; ++i)
        frame[8u + i] = digest[i];
    if (io->send(io->context, frame, 40u) != 0)
        return -11;

    /* The host must compare the digest before it can arm the UFS hook. */
    if (io->recv(io->context, frame, 36u, PND110_RPC_TIMEOUT_MS) != 0)
        return fail(io, 12u);
    if (tag_is(frame, 'A', 'B', 'T', '1'))
        return fail(io, 13u);
    if (!tag_is(frame, 'G', 'O', '1', '!'))
        return fail(io, 14u);
    for (i = 0u; i < 32u; ++i) {
        if (frame[4u + i] != digest[i])
            return fail(io, 15u);
    }

    if (io->commit && io->commit(io->context) != 0)
        return fail(io, 16u);
    if (flags == PND110_RPC_HOOK_FLAG)
        write_tag(frame, 'R', 'D', 'Y', '1');
    else
        write_tag(frame, 'U', 'P', 'D', '1');
    write_be32(frame + 4, 0u);
    if (io->send(io->context, frame, 8u) != 0)
        return -17;
    return 0;
}
