#ifndef CHAPLAIN_WINDOWS_POSIX_STRINGS_H
#define CHAPLAIN_WINDOWS_POSIX_STRINGS_H

#include <stdlib.h>
#include <string.h>

static inline char *chaplain_strndup(const char *text, size_t limit) {
    size_t length = strnlen(text, limit);
    char *copy = malloc(length + 1);
    if (!copy) return NULL;
    memcpy(copy, text, length);
    copy[length] = '\0';
    return copy;
}

#define strndup chaplain_strndup

#endif
