#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "aarch64.h"
#include "aostr.h"
#include "ast.h"
#include "cctrl.h"
#include "ir.h"
#include "jit-common.h"
#include "lexer.h"
#include "memory.h"
#include "parser.h"
#include "x86_64.h"

#if defined(_WIN32)
#define CHAPLAIN_API __declspec(dllexport)
#else
#define CHAPLAIN_API __attribute__((visibility("default")))
#endif

typedef struct ChaplainModule {
    Cctrl *compiler;
    Lexer *lexer;
    HccJit *jit;
    char *source;
} ChaplainModule;

/* Upstream compiler arenas are process-wide. The standalone proof allows one
 * live module, including its compiler arena, at a time. */
static atomic_flag compiler_active = ATOMIC_FLAG_INIT;
int is_terminal = 0;

CHAPLAIN_API void chaplain_holyc_free(ChaplainModule *module) {
    if (!module) return;
    hccJitFree(module->jit);
    if (module->compiler) cctrlRelease(module->compiler);
    lexerRelease(module->lexer);
    free(module->source);
    free(module);
    lexerForgetMacroProcessor();
    cctrlForgetTokenFiller();
    irMemoryRelease();
    astMemoryRelease();
    lexemeMemoryRelease();
    globalArenaRelease();
    atomic_flag_clear(&compiler_active);
}

static int parse(Cctrl *compiler, Lexer *lexer, char *error, size_t error_size) {
    jmp_buf recovery;
    compiler->current_recovery = &recovery;
    int recovered = setjmp(recovery);
    if (!recovered) {
        cctrlInitParse(compiler, lexer);
        parseToAst(compiler);
    }
    compiler->current_recovery = NULL;
    for (size_t i = 0; i < compiler->diagnostics->size; ++i) {
        CctrlDiagnostic *diagnostic = vecGet(CctrlDiagnostic *, compiler->diagnostics, i);
        if (diagnostic->severity == CCTRL_ERROR) {
            snprintf(error, error_size, "%d:%d: %s", diagnostic->line,
                     diagnostic->col, diagnostic->message->data);
            return 0;
        }
    }
    if (recovered || compiler->n_errors) {
        snprintf(error, error_size, "HolyC parse failed");
        return 0;
    }
    return 1;
}

CHAPLAIN_API ChaplainModule *chaplain_holyc_compile(
    const char *source, void *callback, void **entry, char *error, size_t error_size) {
    *entry = NULL;
    size_t length = strlen(source);
    if (length > 65536 || strchr(source, '#')) {
        snprintf(error, error_size, "expected generated HolyC without preprocessing directives");
        return NULL;
    }
    if (atomic_flag_test_and_set(&compiler_active)) {
        snprintf(error, error_size, "the Stage 0 compiler already owns a live module");
        return NULL;
    }
    ChaplainModule *module = calloc(1, sizeof(*module));
    if (!module) {
        snprintf(error, error_size, "out of memory allocating the compiler module");
        atomic_flag_clear(&compiler_active);
        return NULL;
    }
#if defined(__aarch64__)
    enum CliTarget target = TARGET_AARCH64_UNKNOWN_LINUX_GNU;
    const HccJitBackend *backend = aarch64JitBackend();
#else
    enum CliTarget target = TARGET_X86_64_UNKNOWN_LINUX_GNU;
    const HccJitBackend *backend = x86_64JitBackend();
#endif
    astMemoryInit();
    lexemeMemoryInit();
    globalArenaInit(4096 * 10);
    irMemoryInit();
    aoStrTmpBufInit();

    module->source = malloc(length + 1);
    Lexer *lexer = calloc(1, sizeof(*lexer));
    if (!module->source || !lexer) {
        snprintf(error, error_size, "out of memory preparing HolyC source");
        free(lexer);
        goto failed;
    }
    memcpy(module->source, source, length + 1);
    module->lexer = lexer;
    lexInit(lexer, NULL, CCF_PRE_PROC);
    lexPushString(lexer, "chaplain-generated.HC", module->source, (s64)length);
    module->compiler = cctrlNew(target);
    if (!parse(module->compiler, lexer, error, error_size)) goto failed;

    module->jit = hccJitNewFor(module->compiler, backend, 0, 1);
    if (!module->jit) {
        snprintf(error, error_size, "HolyC JIT initialization failed");
        goto failed;
    }
    hccJitDefineSymbol(module->jit, "ChaplainCallback", callback);
    if (hccJitCompileChunk(module->jit, NULL) == 0) {
        *entry = hccJitLookup(module->jit, "ChaplainEntry");
    }
    if (*entry) return module;
    snprintf(error, error_size, "HolyC JIT failed or ChaplainEntry was not defined");

failed:
    chaplain_holyc_free(module);
    return NULL;
}
