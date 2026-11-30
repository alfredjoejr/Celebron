# Celebron Kernel — Architecture & Development Workflow

> **Phase:** Phase 1 — Custom UEFI Bootloader & Pure Microkernel Foundation  
> **Stack:** Rust (`no_std`) + minimal `x86_64` Assembly | Target: `x86_64` | Model: Pure Capability-Based Microkernel  
> **Goal:** Design and build a minimal, proprietary, bootable 64-bit pure microkernel and custom UEFI bootloader capable of hosting isolated userspace drivers, the custom file system, and the Cognitive Core.

---

## 1. Kernel Design Principles

1. **Minimal Trusted Computing Base (Ring 0):** Keep the privileged kernel small, auditable, and crash-resistant.
2. **Capability-Based Security:** Every kernel object (memory region, IPC channel, IRQ, I/O port, process) is referenced via an unforgeable capability handle. No ambient "root" privileges for apps or AI agents.
3. **Userspace Driver Isolation:** Hardware drivers run in sandboxed Ring 3 processes communicating over fast IPC. A faulty third-party driver restarts cleanly without crashing the OS.
4. **Clean, Versioned ABI:** Establish a strict syscall and IPC contract early so userspace services and third-party drivers remain decoupled from internal kernel changes.
5. **Zero Copyleft Contamination:** All kernel code is original proprietary code; any third-party helper crates/libraries must use permissive licenses (MIT, Apache-2.0, BSD, Zlib, 0BSD).

---

## 2. Core Kernel Subsystems (Ring 0)

| Subsystem | Responsibility |
| :--- | :--- |
| **Boot & Hardware Hand-off** | Parse UEFI memory map, ACPI tables, and framebuffer info; transition to higher-half virtual address space. |
| **Physical Memory Manager (PMM)** | Track free/used 4 KiB physical frames (bitmap or buddy allocator). |
| **Virtual Memory Manager (VMM)** | Manage 4-level/5-level page tables, kernel heap, and isolated per-process address spaces. |
| **Interrupt & Exception Handling** | IDT/GDT/TSS setup, APIC/IOAPIC routing, CPU exception handlers, and timer ticks. |
| **Scheduler & Multitasking** | Preemptive, priority-aware thread scheduling (SMP multi-core ready). |
| **Capability Table & Fast IPC** | Per-process capability tables and synchronous/asynchronous message passing between services. |
| **Syscall Interface** | Fast `syscall`/`sysret` entry point validating capability handles and dispatching kernel requests. |

---

## 3. Kernel Development Workflow

### Daily Build-Boot-Test Loop
To iterate rapidly on bare-metal code without rebooting physical hardware:

```text
Write Kernel Code
       │
       ▼
Cross-Compile Kernel Binary (Freestanding, No Standard OS Libs)
       │
       ▼
Package Bootable UEFI Disk Image (.img / .iso with OVMF firmware)
       │
       ▼
Boot in QEMU (with Serial Console + GDB Stub Attached)
       │
       ▼
Run Automated Kernel Self-Tests & Inspect Serial Logs
```

### Verification & Tooling Practices
- **Emulation:** QEMU (`qemu-system-x86_64`) with OVMF UEFI firmware for repeatable boots.
- **Debugging:** Serial port (`COM1`) structured logging + GDB remote debugging (`-s -S`) for stepping through early boot and page faults.
- **Automated Testing:** Custom kernel test runner that boots QEMU, executes unit/integration tests (PMM, VMM, IPC, scheduler), and exits QEMU via an I/O debug exit port with pass/fail status.
- **Documentation First:** Every syscall, memory layout, and IPC protocol is specified in `documentation/` before implementation.

---

## 4. Kernel Implementation Milestones

### Milestone 1.1 — Custom UEFI Bootloader & Kernel Observability
- [x] Set up Rust workspace with `x86_64-unknown-uefi` (bootloader) and `x86_64-unknown-none` (kernel) targets.
- [x] Build custom UEFI bootloader: query GOP framebuffer, read UEFI memory map, locate ACPI RSDP, load kernel ELF into memory, exit UEFI Boot Services, and jump to higher-half/Ring-0 kernel entry.
- [x] Initialize serial logging (`COM1`) and UEFI GOP framebuffer output in the kernel.
- [x] Implement kernel panic handler.

### Milestone 1.2 — Memory Management
- [x] Parse UEFI memory map and build the Physical Memory Manager (PMM).
- [x] Set up higher-half kernel paging and Virtual Memory Manager (VMM).
- [x] Implement kernel heap allocator (`alloc` support).

### Milestone 1.3 — Interrupts & Timing
- [x] Configure GDT, TSS, and IDT (CPU exceptions + double-fault stack).
- [x] Initialize Local APIC, 8259 PIC masking, and hardware timer (periodic APIC timer).
- [x] Verify clean interrupt handling (`#BP` `int3` trap) and live timer ticks.

### Milestone 1.4 — Multitasking & Scheduling
- [x] Implement kernel threads and context switching.
- [x] Build preemptive round-robin / priority scheduler.
- [x] Add SMP (multi-core CPU) bring-up & ACPI MADT topology support.

### Milestone 1.5 — Userspace, Capabilities & IPC
- [x] Implement `syscall`/`sysret` transition to Ring 3 (userspace).
- [x] Build capability handle system (grant, revoke, restrict rights).
- [x] Implement fast IPC endpoints and shared-memory ring buffers.
- [x] Load and execute the first userspace `init` process (ELF or custom binary format).

### Milestone 1.6 — Driver Foundation & Power Control (Bridge to Phase 2)
- [x] Implement PCIe bus enumeration (MCFG ECAM + legacy fallback) and ACPI parsing (FADT, MCFG, DSDT `_S5_`).
- [x] Implement hardware power management (ACPI FADT S5/Reset, UEFI Runtime Services `ResetSystem`, hypervisor fallbacks) and capability-gated `SYS_POWER_CONTROL`.
- [x] Implement clean-room Hyper-V SynIC, VMBus, Shutdown IC, Heartbeat IC, and Synthetic Keyboard drivers for native Hyper-V Manager shutdown, heartbeat, and keyboard signaling.
- [x] Expose capability-gated MMIO / DMA / IRQ primitives (`SYS_DRIVER_MMIO_*`, `SYS_DRIVER_DMA_INFO`, `SYS_DRIVER_IRQ_ACK`) for userspace VirtIO-Blk / NVMe drivers to unlock Phase 2 (Custom File System).

---

## 5. Next Phases

Phase 1 is complete. **Phase 2 is in progress**; its initial filesystem format and
block-device foundation are tracked in [02-phase-two-filesystem.md](./02-phase-two-filesystem.md).

- **Phase 2:** Custom Copy-on-Write + Semantic File System Server.
- **Phase 3:** Display Compositor, Input Stack, and Desktop Shell.
- **Phase 4:** Networking Stack & Local AI Runtime ("Cognitive Core" + Intent Bus).
- **Phase 5:** Third-Party Driver Kit (DK) & Application SDK.
