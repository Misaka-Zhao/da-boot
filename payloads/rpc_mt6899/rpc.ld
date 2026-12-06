ENTRY(_start)
SECTIONS {
    . = 0x40200000;
    __image_start = .;
    .text : ALIGN(16) {
        KEEP(*(.text.start))
        *(.text .text.*)
        *(.rodata .rodata.*)
        *(.data .data.*)
    }
    __image_end = .;
    /DISCARD/ : {
        *(.comment)
        *(.note*)
        *(.eh_frame*)
        *(.ARM.attributes)
    }
}
ASSERT(__image_end - __image_start <= 0x100000,
       "PND110 D7 non-verification limit exceeded")
