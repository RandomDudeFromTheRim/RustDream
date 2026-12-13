"""Build and run the standalone Chaplain HolyC embedding proof."""

import argparse
import os
import platform
import shlex
import shutil
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.dont_write_bytecode = True
sys.path.insert(0, str(ROOT / "tools" / "scripts"))
import winproc

UPSTREAM = "https://github.com/Jamesbarford/holyc-lang.git"
REVISION = "150c0e4d4059d6433c833c528728f84608ff3d03"
FRONTEND = """
    aarch64 arena aostr asm ast cctrl cli containers ir ir-debug ir-eval
    ir-inliner ir-optimise ir-regalloc ir-types jit-common lexer list memory
    parser prsasm prslib prsutil x86_64
""".split()
MACHINE = """
    asm asm_enc asm_jit dis_arm64 dis_x86_64 elf enc_arm64 enc_x86_64 macho
    memory mir mir_arm64 mir_x86_64 obj target tasm_util
""".split()


def run(command, *, env=None, log=None, cwd=None):
    print(shlex.join(map(str, command[:5])), flush=True)
    result = winproc.run(command, cwd=cwd, env=env, capture_output=True, text=True, errors="replace")
    if log is not None:
        log.write_text(result.stdout + result.stderr, encoding="utf-8")
        print(f"Compiler output: {log}", flush=True)
    for output, stream in ((result.stdout, sys.stdout), (result.stderr, sys.stderr)):
        if output:
            lines = output.splitlines()
            if log is not None and result.returncode:
                errors = [line for line in lines if "error:" in line or "undefined symbol" in line]
                lines = errors or lines[-30:]
            elif log is not None and stream is sys.stderr:
                continue
            print("\n".join(lines[-80:]), file=stream, flush=True)
    result.check_returncode()
    return result.stdout.strip()


def prep_source(source):
    if not source.exists():
        source.mkdir()
        run(["git", "-C", source, "init", "-q"])
        run(["git", "-C", source, "fetch", "--depth", "1", UPSTREAM, REVISION])
        run(["git", "-C", source, "checkout", "--quiet", "--detach", "FETCH_HEAD"])
    actual = run(["git", "-C", source, "rev-parse", "HEAD"])
    if actual != REVISION or run(["git", "-C", source, "status", "--porcelain"]):
        raise SystemExit(f"Expected a clean holyc-lang checkout at {REVISION} in {source}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--zig", default="zig", help="Zig executable (Windows)")
    parser.add_argument("--cc", default="cc", help="C compiler executable (Linux)")
    parser.add_argument("--work", type=Path, default=ROOT / "target" / "chaplain-stage0")
    args = parser.parse_args()
    work = args.work.resolve()
    work.mkdir(parents=True, exist_ok=True)
    upstream = work / "holyc-lang"
    if (platform.system(), platform.machine().lower()) not in {
        ("Windows", "amd64"), ("Linux", "x86_64"), ("Linux", "aarch64")
    }:
        parser.error("Stage 0 targets Windows x64, Linux x64 and Linux AArch64")
    prep_source(upstream)
    patched = work / "compiler-src"
    source = patched / "src"
    shutil.copytree(upstream / "src", source, dirs_exist_ok=True)
    shutil.copy2(upstream / "COPYING", patched / "COPYING")
    run(["git", f"--git-dir={upstream / '.git'}", f"--work-tree={patched}",
         "apply", "--unidiff-zero", HERE / "embed.patch"], cwd=patched)
    sources = [source / f"{name}.c" for name in FRONTEND]
    sources += [source / "machine" / f"{name}.c" for name in MACHINE]
    compiler_env = os.environ.copy()
    if os.name == "nt":
        compiler_env["ZIG_GLOBAL_CACHE_DIR"] = str(work / "zig-global-cache")
        compiler_env["ZIG_LOCAL_CACHE_DIR"] = str(work / "zig-local-cache")
        compiler = [
            args.zig, "cc", "-target", "x86_64-windows-gnu", "-I", HERE / "compat",
            "-include", HERE / "compat" / "posix_strings.h",
        ]
        library = work / "chaplain_holyc.dll"
        executable = work / "stage0.exe"
        libs = []
    else:
        compiler = [args.cc, "-fPIC"]
        library = work / "libchaplain_holyc.so"
        executable = work / "stage0"
        libs = ["-lm"]
    run(compiler + [
        "-std=gnu11", "-O1", "-shared", "-fvisibility=hidden", "-I", source,
        "-DCHAPLAIN_EMBED", '-DINSTALL_PREFIX=""', f'-DHCC_GIT_HASH="{REVISION}"',
        HERE / "shim.c", *sources, *libs, "-o", library,
    ], env=compiler_env, log=work / "compiler.log")
    run(["rustc", "--edition=2024", HERE / "stage0.rs", "-L", work, "-o", executable])
    executable_env = os.environ.copy()
    if os.name != "nt":
        executable_env["LD_LIBRARY_PATH"] = str(work)
    run([executable], env=executable_env)


if __name__ == "__main__":
    try:
        main()
    except subprocess.CalledProcessError as error:
        sys.exit(error.returncode if error.returncode > 0 else 1)
