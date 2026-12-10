// Runtime throughput fixture; no server or client is started.
/world
    loop_checks = 0
    tick_lag = 0.1

/proc/seed_empty()
    return 0

/proc/seed_deletes()
    var/gone = 0
    for(var/i in 1 to 5000)
        var/datum/D = new
        del(D)
        gone += isnull(D)
    return gone

/proc/arithmetic()
    var/n = 0
    for(var/i in 1 to 2000000)
        n += 1
    return n == 2000000 ? 100 : 0

/proc/leaf(n)
    return n + 1

/proc/calls()
    var/n = 0
    for(var/i in 1 to 500000)
        n = leaf(n)
    return n == 500000 ? 100 : 0
