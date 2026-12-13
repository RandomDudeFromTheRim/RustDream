/proc/end_alist(alist/A)
	del(A)
	return "after"

/proc/t1()
	var/alist/A = alist("key" = 3)
	var/result = end_alist(A)
	return "[result]|[isnull(A)]|[A ? A["key"] : 0]"
