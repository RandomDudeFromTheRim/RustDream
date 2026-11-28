var/core_global = 3
var/core_prototype = /datum/core_value{scalar = 11}

/datum/core_value
    var/scalar = 5
    var/list/values
    var/tmp/transient = 0

/datum/core_value/parent
    values = list(1, 2)

/datum/core_value/parent/child
    values = null

/datum/core_value/parent/inherited

/datum/core_unrelated
    var/absent

/datum/core_op
    var/value = 12
    proc/operator/(n)
        return value / n
    proc/operator/=(n)
        value /= n
        return src
    proc/operator[](n)
        return value + n
    proc/operator[]=(n, v)
        value = n + v
    proc/operator""()
        return "converted [value]"

/proc/t1()
    var/local = 1
    var/list/L = list(1)
    return "[issaved(local)]|[issaved(L[1])]|[issaved(core_global)]"

/proc/t2()
    var/datum/core_value/D = new
    var/obj/O = new
    return "[issaved(D.scalar)]|[issaved(D.transient)]|[issaved(O.name)]|[issaved(O.loc)]|[issaved(O.contents)]"

/proc/t3()
    var/datum/core_value/A = new
    var/datum/core_value/B = new /datum/core_value{scalar = 7}
    var/datum/core_value/C = new core_prototype
    return "[A.scalar]|[B.scalar]|[C.scalar]"

/proc/t4()
    var/datum/core_value/parent/P = new
    var/datum/core_value/parent/child/C = new
    return "[P.values.len]|[isnull(C.values)]"

/proc/t5()
    var/n = json_decode(json_encode(1.#IND))
    var/p = json_decode(json_encode(1.#INF))
    var/m = json_decode(json_encode(-1.#INF))
    return "[isnan(n)]|[p == 1.#INF]|[m == -1.#INF]"

/proc/t6()
    var/list/A = json_decode("{\"outer\":\[{\"__number__\":\"2.5\"}]}")
    var/list/B = json_decode("{\"__number__\" :\"NaN\"}")
    var/list/C = json_decode("{\"__number__\":\"NaN\",\"other\":1}")
    return "[A["outer"][1]]|[islist(B)]|[islist(C)]|[C["other"]]"

/proc/core_replace(match)
    . = "early"
    sleep(1)
    . = "late"

/proc/t7()
    var/regex/R = regex("first")
    var/result = R.Replace("first second", /proc/core_replace)
    return "[result]|[R.next]"

/proc/core_mutate_caller()
    caller.args[1] = 17
    return caller.name

/proc/t8(value = 3)
    var/parent_name = core_mutate_caller()
    return "[value]|[parent_name]|[callee.name]"

/proc/core_return_callee()
    return callee

/proc/t9()
    var/callee/C = core_return_callee()
    try
        return C.name
    catch(var/exception/E)
        return E.name

/proc/t10()
    var/vector/A = vector(1, 1)
    var/vector/B = vector(3, 5, 7)
    var/vector/C = A.Interpolate(B, 0.5)
    var/dot = A.Dot(B)
    var/same = A.Normalize() == A
    return "[dot]|[C.x]|[C.y]|[C.z]|[C.len]|[same]|[A.size]"

/proc/t11()
    var/datum/core_op/O = new
    var/divided = O / 3
    O /= 2
    var/indexed = O[2]
    var/assigned = (O[3] = 8)
    return "[divided]|[indexed]|[assigned]|[O]"

/proc/t12()
    var/dm_filter/F = filter(type="outline", color="#FF0000")
    var/color = F.color
    F.color = "#1234"
    var/alpha = F.color
    F = filter(type="color", color="#ff0000")
    var/list/M = F.color
    M[1] = 3
    var/list/N = F.color
    return "[color]|[alpha]|[N.len]|[N[1]]|[N[6]]|[N[16]]"

/proc/t13()
    var/dm_filter/F = filter(type="blur", name="before")
    var/errors = 0
    try
        F:x = 3
    catch
        errors++
    try
        var/x = F:x
    catch
        errors++
    try
        F:name = "after"
    catch
        errors++
    return "[errors]|[F:name]"

/proc/t14()
    var/list/G = global.vars
    G["core_global"] = 8
    var/changed = core_global
    core_global = 3
    var/missing
    try
        missing = G["not_a_global_here"]
    catch(var/exception/E)
        missing = E.name
    return "[changed]|[G["core_global"]]|[G[1]]|[missing]"

/proc/core_read_missing(type)
    return (new type()).absent

/proc/t15()
    var/D = new /datum/core_value
    var/missing
    try
        missing = core_read_missing(/datum/core_value)
    catch(var/exception/E)
        missing = E.name
    var/null_read
    D = null
    try
        null_read = D:scalar
    catch(var/exception/E2)
        null_read = E2.name
    return "[missing]|[null_read]"

/proc/t16()
    var/list/G = global.vars
    var/const_error
    var/index_error
    try
        G["TRUE"] = 0
    catch(var/exception/E)
        const_error = E.name
    try
        G[1] = "other"
    catch(var/exception/E2)
        index_error = E2.name
    return "[const_error]|[index_error]|[G["TRUE"]]"

/proc/t17()
    var/list/L = json_decode("{\"__number__\":\"NaN\",\"__number__\":\"Infinity\"}")
    return "[islist(L)]|[L.len]|[L["__number__"]]"

/proc/t18()
    var/dm_filter/F = filter(type="outline", color="#FF0000")
    var/error
    try
        F.color = "not a color"
    catch(var/exception/E)
        error = E.name
    var/unchanged = F.color
    F = filter(type="color", color="not a color")
    var/list/C = F.color
    F = filter(type="layer")
    var/matrix/M = F:transform
    M.a = 9
    var/matrix/N = F:transform
    return "[error]|[unchanged]|[C[1]]|[C[6]]|[C[11]]|[C[16]]|[N.a]"

/proc/t19()
    var/datum/core_value/parent/inherited/C = new
    return "[C.values.len]|[C.values[1]]|[C.values[2]]"

var/core_constructor_caller
/datum/core_ctor/New()
    core_constructor_caller = caller.name
/datum/core_ctor/inherited

/proc/t20()
    var/datum/core_ctor/C = new /datum/core_ctor/inherited
    return "[core_constructor_caller]|[!isnull(C)]"

/datum/core_chain/proc/change(value = 32)
    var/callee/C = callee
    var/count = 0
    while(C && C.name == "change")
        C.args[1] = 50
        count++
        C = C.caller
    return "[value]|[count]|[C.name]"
/datum/core_chain/parent/change(value = 32)
    var/result = ..()
    return "[value]|[result]"
/datum/core_chain/parent/child/change(value = 32)
    var/result = ..()
    return "[value]|[result]"
/proc/t21(value = 32)
    var/datum/core_chain/C = new /datum/core_chain/parent/child
    return "[C.change()]|[value]"

var/core_resumed_caller = "pending"
/proc/core_caller_child()
    sleep(0)
    core_resumed_caller = "[caller.name]|[callee.name]|[caller.args[1]]"
/proc/core_caller_parent(value = 41)
    core_caller_child()
/proc/core_caller_start()
    set waitfor = 0
    core_resumed_caller = "pending"
    core_caller_parent()
/proc/core_caller_tick()
    return 0
/proc/t22()
    return core_resumed_caller

/world/New()
    var/out = ""
    core_caller_start()
    sleep(1)
    for(var/i in 1 to 22)
        out += "T[i]=[call("/proc/t[i]")()]\n"
    text2file(out, "oracle_corevalues.txt")
