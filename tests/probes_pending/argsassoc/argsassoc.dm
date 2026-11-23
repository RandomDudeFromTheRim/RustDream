/proc/args_alias(datum/A)
	var/datum/B = new
	args[A] = 1
	A = B
	args[B] = 2
	return args.len

/proc/t1()
	var/datum/A = new
	return args_alias(A)
