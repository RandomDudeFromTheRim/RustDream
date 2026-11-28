/world
    tick_lag = 1

var/q_log = ""
var/q_start_time = 0
var/q_completed = 0

/datum/q_sleeper/proc/go()
    set waitfor = 0
    sleep(2)
    q_completed++

/proc/q_record(id)
    q_log += "[id]@[world.time - q_start_time],"
    if(id == 1)
        spawn(0)
            q_log += "nested@[world.time - q_start_time],"

/proc/q_start()
    q_log = ""
    q_completed = 0
    q_start_time = world.time
    // Parked tasks force indexed mode before the mixed due callbacks arrive.
    for(var/i in 1 to 640)
        spawn(1000)
            q_completed += 10000
    for(var/i in 1 to 128)
        var/id = i
        if(i % 2)
            spawn(1)
                q_record(id)
        else
            spawn(3)
                q_record(id)
    for(var/i in 1 to 96)
        var/datum/q_sleeper/D = new
        D.go()
        if(i % 3 == 0)
            del(D)

/proc/q_tick()
    return 0

/proc/t1()
    return q_log

/proc/t2()
    return "completed=[q_completed]"

/world/New()
    q_start()
    sleep(5)
    text2file("T1=[t1()]\nT2=[t2()]\n", "oracle_taskqueue.txt")
