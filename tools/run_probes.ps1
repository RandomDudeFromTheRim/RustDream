# Regression probe suite for the headless BYOND runtime.
$ErrorActionPreference = "Continue"
Set-Location $PSScriptRoot
$repo = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$exe = Join-Path $repo "targeteleaseyond-dmb.exe"
if (-not (Test-Path $exe)) {
    Push-Location $repo
    & cargo build --release
    Pop-Location
}
$checks = @(
    @("fact(5)=120",        "probe\math\math.dmb",      @("--exec","1","--args","5"),   "result=120"),
    @("looptest=5050",      "probe\math\math.dmb",      @("--exec","2","--args","100"), "result=5050"),
    @("list index=109",     "probe\lists\l.dmb",        @("--exec","0"),                "result=109"),
    @("for-in=10",          "probe\lists\l2.dmb",       @("--exec","0"),                "result=10"),
    @("nested=90",          "probe\lists\l4.dmb",       @("--exec","0"),                "result=90"),
    @("obj method=9",       "probe\objf\o3.dmb",        @("--exec","1"),                "result=9"),
    @("scheduler=132",      "probe\sched\s.dmb",        @("--exec-seq","2,3"),          "proc\[3\] -> 132"),
    @("rand dist=103",      "probe\builtin\b2.dmb",     @("--exec","0"),                "result=103"),
    @("map+locate=7",       "probe\spatial\sp.dmb",     @("--exec","1"),                "result=7"),
    @("world init=105",     "probe\worldinit\w.dmb",    @("--exec-seq","0,1,2"),        "proc\[2\] -> 105"),
    @("loc self=1",         "probe\spatial\loc.dmb",    @("--exec","1"),                "result=1"),
    @("real map loc=1",     "probe\realmap\map2.dmb",   @("--exec","0"),                "result=1"),
    @("var default map=5",  "probe\spatial\sp2.dmb",    @("--exec","1"),                "result=5"),
    @("var default new=11", "probe\varinit\v.dmb",      @("--exec","0"),                "result=11"),
    @("range step=22",      "probe\range\r.dmb",        @("--exec","1"),                "result=22"),
    @("split join=a-b-c",   "probe\split\s.dmb",        @("--exec","2"),                "a-b-c")
)
$pass = 0; $fail = 0
foreach ($c in $checks) {
    $dmb = Join-Path $PSScriptRoot $c[1]
    $out = & $exe $dmb --auto @($c[2]) 2>$null | Out-String
    if ($out -match $c[3]) { $pass++; Write-Host ("  ok   " + $c[0]) }
    else {
        $fail++
        $line = ($out -split "`n" | Where-Object { $_ -match "^EXEC" } | Select-Object -First 1)
        Write-Host ("  FAIL " + $c[0] + "  [" + $line + "]")
    }
}
Write-Host ""
Write-Host ("[probes] PASS=$pass FAIL=$fail")
if ($fail -ne 0) { exit 1 }