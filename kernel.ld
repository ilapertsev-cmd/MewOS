ENTRY(_start)
PHDRS {
 requests PT_LOAD FLAGS(6);
 text PT_LOAD FLAGS(5);
 ro PT_LOAD FLAGS(4);
 data PT_LOAD FLAGS(6);
}
SECTIONS {
 . = 0xffffffff80000000;
 .requests : { KEEP(*(.requests_start)) KEEP(*(.requests)) KEEP(*(.requests_end)) } :requests
 . = ALIGN(4096);
 .text : { *(.text .text.*) } :text
 . = ALIGN(4096);
 .rodata : { *(.rodata .rodata.*) } :ro
 . = ALIGN(4096);
 .data : { *(.data .data.*) *(.got .got.*) } :data
 .bss : { *(.bss .bss.*) } :data
 /DISCARD/ : { *(.eh_frame*) *(.note*) }
}
