#ifndef CHAPLAIN_WINDOWS_MMAN_H
#define CHAPLAIN_WINDOWS_MMAN_H

#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stddef.h>

#define PROT_READ 1
#define PROT_WRITE 2
#define PROT_EXEC 4
#define MAP_PRIVATE 1
#define MAP_ANONYMOUS 2
#define MAP_FAILED ((void *)-1)
#define _SC_PAGESIZE 1

static inline long sysconf(int key) {
    if (key != _SC_PAGESIZE) return -1;
    SYSTEM_INFO info;
    GetSystemInfo(&info);
    return (long)info.dwPageSize;
}

static inline void *mmap(void *address, size_t length, int protection,
                         int flags, int file, size_t offset) {
    if (address || !length ||
        protection != (PROT_READ | PROT_WRITE) ||
        flags != (MAP_PRIVATE | MAP_ANONYMOUS) || file != -1 || offset) {
        return MAP_FAILED;
    }
    void *result = VirtualAlloc(NULL, length, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    return result ? result : MAP_FAILED;
}

static inline int mprotect(void *address, size_t length, int protection) {
    DWORD old_protection;
    if (protection != (PROT_READ | PROT_EXEC) ||
        !VirtualProtect(address, length, PAGE_EXECUTE_READ, &old_protection) ||
        !FlushInstructionCache(GetCurrentProcess(), address, length)) {
        return -1;
    }
    return 0;
}

static inline int munmap(void *address, size_t length) {
    (void)length;
    return VirtualFree(address, 0, MEM_RELEASE) ? 0 : -1;
}

#endif
