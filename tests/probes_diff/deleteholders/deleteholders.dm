var/global/datum/dh_value/dh_global
var/global/dh_log = ""
var/global/dh_slept = ""

/datum/dh_value
    var/value = 1

/datum/dh_box
    var/datum/dh_value/held

/datum/dh_retained
    var/cleanup = FALSE
    var/value = 5
    Del()
        dh_log += "del;"
        if(cleanup)
            ..()

/datum/dh_value/proc/remove_self()
    del(src)
    dh_log += "after;"

/proc/dh_zap(datum/dh_value/value)
    del(value)
    return null

/proc/t1()
    var/datum/dh_value/d = new
    var/datum/dh_box/b = new
    dh_global = d
    b.held = d
    del(d)
    return "local=[isnull(d)]|global=[isnull(dh_global)]|field=[isnull(b.held)]|equal=[b.held == null]"

/proc/t2()
    var/datum/dh_value/d = new
    var/list/L = list(d, "middle", d)
    del(d)
    return "len=[L.len]|first=[isnull(L[1])]|last=[isnull(L[3])]|middle=[L[2]]|equal=[L[1] == null]"

/proc/t3()
    var/datum/dh_value/d = new
    var/list/L = list()
    L[d] = "associated"
    L["value"] = d
    del(d)
    var/value_is_null = isnull(L["value"])
    return "len=[L.len]|key=[isnull(L[1])]|value=[value_is_null]|association=[isnull(L[null])]"

/proc/t4()
    dh_log = ""
    var/datum/dh_retained/d = new
    var/list/L = list(d)
    del(d)
    var/before = "alive=[!isnull(L[1])]|value=[L[1]:value]"
    var/datum/dh_retained/again = L[1]
    again.cleanup = TRUE
    del(again)
    return "[before]|after=[isnull(L[1])]|log=[dh_log]"

/proc/t5()
    var/datum/dh_value/d = new
    var/equal = (d == dh_zap(d))
    return "stack=[equal]|local=[isnull(d)]"

/proc/t6()
    dh_log = ""
    var/datum/dh_value/d = new
    d.remove_self()
    return "log=[dh_log]|local=[isnull(d)]"

/proc/t7()
    var/datum/dh_value/d = new
    var/list/boxes = list()
    for(var/i in 1 to 150)
        var/datum/dh_box/b = new
        b.held = d
        boxes += b
    del(d)
    var/cleared = 0
    for(var/datum/dh_box/b in boxes)
        cleared += isnull(b.held)
    return "cleared=[cleared]|boxes=[boxes.len]"

/proc/t8()
    var/datum/dh_value/d = new
    var/datum/dh_box/b = new
    b.held = d
    var/list/L = list(d)
    del(d)
    d = new
    b.vars["held"] = d
    L[1] = d
    L["second"] = d
    del(d)
    var/assoc = (L["second"] == null)
    return "field=[isnull(b.held)]|item=[isnull(L[1])]|assoc=[assoc]|len=[L.len]"

/proc/dh_sleep(datum/dh_value/arg)
    var/datum/dh_value/local = arg
    sleep(1)
    dh_slept = "arg=[arg == null]|local=[local == null]|global=[dh_global == null]"

/proc/dh_start()
    dh_slept = "not resumed"
    dh_global = new
    spawn(0)
        del(dh_global)
    dh_sleep(dh_global)

/proc/dh_tick()
    return ""

/proc/t9()
    return dh_slept

/proc/t10()
    var/datum/dh_value/d = new
    var/alist/A = alist()
    A[d] = "associated"
    A["value"] = d
    del(d)
    var/cleared = (A["value"] == null)
    return "len=[A.len]|value=[cleared]|key=[isnull(A[null])]"

/proc/dh_args(datum/dh_value/d)
    args[1] = new /datum/dh_value
    var/datum/dh_value/other = args[1]
    del(other)
    return "args=[args[1] == null]"

/proc/t11()
    return dh_args(new /datum/dh_value)

/proc/t12()
    var/datum/dh_value/d = new
    var/list/L = list(d)
    L["value"] = d
    var/list/C = L.Copy()
    var/alist/A = alist()
    A["value"] = d
    var/alist/B = A.Copy()
    del(d)
    var/values = (C["value"] == null) && (B["value"] == null)
    return "item=[C[1] == null]|values=[values]"

/datum/dh_value/proc/inspect_reference()
    dh_inspect_reference(src, callee)

/proc/dh_inspect_reference(datum/dh_value/d, callee/C)
    del(d)
    try
        dh_log = "null=[isnull(C.src)]|equal=[C.src == null]"
    catch(var/exception/E)
        dh_log = "error=[E.name]"

/proc/t13()
    dh_log = "not inspected"
    var/datum/dh_value/d = new
    d.inspect_reference()
    return dh_log

/proc/dh_ranked_key(type, padding)
    var/atom/movable/o = new type
    var/datum/dh_value/d = new
    var/alist/A = alist()
    A[o] = d
    if(padding)
        for(var/i in 1 to padding)
            A["padding[i]"] = i
    del(o)
    var/after_key = A.len
    var/refs = refcount(d)
    del(d)
    return "key=[after_key]|refs=[refs]|value=[A.len]"

/proc/t14()
    return "[dh_ranked_key(/obj, 0)]/[dh_ranked_key(/obj, 1)]/[dh_ranked_key(/obj, 3)]"

/proc/t15()
    return "[dh_ranked_key(/mob, 0)]/[dh_ranked_key(/mob, 1)]/[dh_ranked_key(/mob, 3)]"

/world/New()
    ..()
    var/out = "T1=[t1()]\nT2=[t2()]\nT3=[t3()]\nT4=[t4()]\nT5=[t5()]\nT6=[t6()]\nT7=[t7()]\nT8=[t8()]\n"
    dh_start()
    text2file("[out]T9=[t9()]\nT10=[t10()]\nT11=[t11()]\nT12=[t12()]\nT13=[t13()]\nT14=[t14()]\nT15=[t15()]\n", "oracle_deleteholders.txt")
    shutdown()
