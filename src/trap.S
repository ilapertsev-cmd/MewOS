.global tick_gate,call_gate,restore
.macro fault number, error=0
 .global fault\number
fault\number:
 .if !\error
 push 0
 .endif
 push \number
 jmp save
.endm
fault 0
fault 1
fault 4
fault 5
fault 6
fault 7
fault 10,1
fault 11,1
fault 12,1
fault 13,1
fault 14,1
fault 16
fault 17,1
fault 19
fault 21,1
tick_gate:
 push 0
 push 32
 jmp save
call_gate:
 push 0
 push 128
save:
 cld
 push rax
 push rbx
 push rcx
 push rdx
 push rsi
 push rdi
 push rbp
 push r8
 push r9
 push r10
 push r11
 push r12
 push r13
 push r14
 push r15
 mov rdi,rsp
 and rsp,-16
 call dispatch
 mov rsp,rax
restore:
 pop r15
 pop r14
 pop r13
 pop r12
 pop r11
 pop r10
 pop r9
 pop r8
 pop rbp
 pop rdi
 pop rsi
 pop rdx
 pop rcx
 pop rbx
 pop rax
 add rsp,16
 iretq
