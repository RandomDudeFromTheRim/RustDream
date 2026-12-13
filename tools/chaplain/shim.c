#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "aarch64.h"
#include "aostr.h"
#include "ast.h"
#include "cctrl.h"
#include "ir-inliner.h"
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

typedef struct Compilation {
    Cctrl *compiler;
    Lexer *lexer;
    HccJit *jit;
    char *source;
} Compilation;

typedef struct ChaplainModule {
    List *chunks;
    List *globals;
    size_t bytes;
    size_t code_bytes;
} ChaplainModule;

/* Upstream compiler arenas are process-wide. Published modules own only their
 * code and relocated data and can outlive subsequent compilations. */
static atomic_flag compiler_active = ATOMIC_FLAG_INIT;
static atomic_uint live_modules;
static atomic_size_t live_bytes;
static const unsigned int module_limit = 64;
static const size_t byte_limit = 8u << 20;
int is_terminal = 0;

CHAPLAIN_API uint32_t chaplain_holyc_abi_version(void) {
    return 2;
}

CHAPLAIN_API size_t chaplain_holyc_code_bytes(const ChaplainModule *module) {
    return module->code_bytes;
}

CHAPLAIN_API void chaplain_holyc_free(ChaplainModule *module) {
    if (!module) return;
    List *chunks = module->chunks;
    List *globals = module->globals;
    listForEach(chunks) {
        AsmJitCode *code = it->value;
        asm_jit_free(code);
        free(code);
    }
    listForEach(globals) {
        HccJitArena *arena = it->value;
        free(arena->base);
        free(arena);
    }
    listRelease(chunks, NULL);
    listRelease(globals, NULL);
    atomic_fetch_sub(&live_bytes, module->bytes);
    atomic_fetch_sub(&live_modules, 1);
    free(module);
}

static void discard_compilation(Compilation *compilation) {
    irInlineRelease();
    hccJitFree(compilation->jit);
    cctrlRelease(compilation->compiler);
    lexerRelease(compilation->lexer);
    free(compilation->source);
    lexerForgetMacroProcessor();
    cctrlForgetTokenFiller();
    irMemoryRelease();
    astMemoryRelease();
    lexemeMemoryRelease();
    globalArenaRelease();
    atomic_flag_clear(&compiler_active);
}

static ChaplainModule *detach_module(HccJit *jit, char *error, size_t error_size) {
    size_t code_bytes = 0;
    listForEach(jit->chunks) {
        AsmJitCode *code = it->value;
        code_bytes += code->_mapping_size;
    }
    size_t bytes = code_bytes;
    listForEach(jit->globals_arenas) {
        HccJitArena *arena = it->value;
        bytes += arena->size;
    }
    if (bytes > byte_limit - atomic_load(&live_bytes)) {
        snprintf(error, error_size, "the Stage 0 module byte limit was reached");
        return NULL;
    }
    if (jit->n_ptr_fixups != 0) {
        snprintf(error, error_size, "HolyC left unresolved global relocations");
        return NULL;
    }
    ChaplainModule *module = malloc(sizeof(*module));
    if (!module) {
        snprintf(error, error_size, "out of memory allocating the compiled module");
        return NULL;
    }
    *module = (ChaplainModule){
        .chunks = jit->chunks, .globals = jit->globals_arenas,
        .bytes = bytes, .code_bytes = code_bytes
    };
    jit->chunks = NULL;
    jit->globals_arenas = NULL;
    atomic_fetch_add(&live_bytes, bytes);
    atomic_fetch_add(&live_modules, 1);
    return module;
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
        snprintf(error, error_size, "the Stage 0 compiler is busy");
        return NULL;
    }
    if (atomic_load(&live_modules) >= module_limit) {
        snprintf(error, error_size, "the Stage 0 module count limit was reached");
        atomic_flag_clear(&compiler_active);
        return NULL;
    }
    Compilation compilation = {0};
    ChaplainModule *module = NULL;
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

    compilation.source = malloc(length + 1);
    Lexer *lexer = calloc(1, sizeof(*lexer));
    if (!compilation.source || !lexer) {
        snprintf(error, error_size, "out of memory preparing HolyC source");
        free(lexer);
        goto done;
    }
    memcpy(compilation.source, source, length + 1);
    compilation.lexer = lexer;
    lexInit(lexer, NULL, CCF_PRE_PROC);
    lexPushString(lexer, "chaplain-generated.HC", compilation.source, (s64)length);
    compilation.compiler = cctrlNew(target);
    if (!parse(compilation.compiler, lexer, error, error_size)) goto done;

    HccJit *jit = hccJitNewFor(compilation.compiler, backend, 0, 1);
    compilation.jit = jit;
    if (!jit) {
        snprintf(error, error_size, "HolyC JIT initialization failed");
        goto done;
    }
    if (callback) hccJitDefineSymbol(jit, "ChaplainCallback", callback);
    void *result = NULL;
    if (hccJitCompileChunk(jit, NULL) == 0) {
        result = hccJitLookup(jit, "ChaplainEntry");
    }
    if (!result) {
        snprintf(error, error_size, "HolyC JIT failed or ChaplainEntry was not defined");
        goto done;
    }
    module = detach_module(jit, error, error_size);
    if (module) *entry = result;

done:
    discard_compilation(&compilation);
    return module;
}
