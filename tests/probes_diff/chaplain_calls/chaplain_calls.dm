var/global/call_count = 0
var/global/yield_state = ""

/proc/call_target(n, mode)
	call_count++
	if(mode == 1)
		return "text"
	if(mode == 2)
		sleep(1)
	if(mode == 3)
		CRASH("call target failed")
	return n

/proc/call_bridge(n, mode)
	var/adjusted = n + 2
	var/first = call_target(adjusted, 0)
	adjusted++
	adjusted += 2
	var/result = adjusted + (call_target(first, mode) == 8)
	return adjusted + result

/proc/warm_calls()
	for(var/i = 1, i < 32, i++)
		call_bridge(6, 0)
	call_count = 0

/proc/t1()
	warm_calls()
	var/result = call_bridge(6, 0)
	return "[result]:[call_count]"

/proc/t2()
	warm_calls()
	var/result = call_bridge(6, 1)
	return "[result]:[call_count]"

/proc/t3()
	warm_calls()
	try
		call_bridge(6, 3)
	catch(var/exception/e)
		return "[e.name]:[call_count]"
	return "missing error"

/proc/yield_begin()
	warm_calls()
	yield_state = "waiting"
	var/result = call_bridge(6, 2)
	yield_state = "done:[result]:[call_count]"

/proc/yield_status()
	return yield_state
