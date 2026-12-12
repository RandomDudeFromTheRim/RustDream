/world
	maxx = 3
	maxy = 2
	maxz = 2

/proc/shape(alist/A)
	var/list/out = list()
	for(var/K in A)
		if(isnull(K))
			out += "null"
		else if(isturf(K))
			out += "turf"
		else
			out += "[K]"
	return "[A.len]:[jointext(out, ",")]:[A[null]]"

/proc/t1()
	world.maxz = 2
	var/turf/dropped = locate(1, 1, 2)
	var/alist/A = alist()
	A[dropped] = "payload"
	world.maxz = 1
	var/before = shape(A)
	world.maxz = 2
	return "[before]|gone=[isnull(dropped)]|regrown=[A[locate(1, 1, 2)]]"

/proc/t2()
	world.maxz = 2
	var/turf/dropped = locate(1, 1, 2)
	var/alist/first_null = alist()
	var/alist/first_turf = alist()
	first_null[null] = "old null"
	first_null[dropped] = "old turf"
	first_turf[dropped] = "old turf"
	first_turf[null] = "old null"
	world.maxz = 1
	var/alist/copy = first_turf.Copy()
	first_turf[null] = "changed"
	var/before = shape(first_turf)
	first_turf.Remove(null)
	return "[shape(first_null)]|[shape(copy)]|[before]|[shape(first_turf)]"

/proc/t3()
	world.maxz = 2
	var/turf/keep = locate(1, 1, 1)
	var/turf/drop = locate(1, 1, 2)
	var/alist/first_keep = alist()
	var/alist/first_drop = alist()
	first_keep[keep] = "survivor"
	first_keep[drop] = "expired"
	first_drop[drop] = "expired"
	first_drop[keep] = "survivor"
	world.maxz = 1
	var/before = "[shape(first_keep)]:[first_keep[keep]]|[shape(first_drop)]:[first_drop[keep]]"
	first_drop[keep] = "new survivor"
	return "[before]|[shape(first_drop)]:[first_drop[keep]]"

/proc/t4()
	world.maxz = 2
	var/turf/keep = locate(1, 1, 1)
	var/turf/low = locate(1, 1, 2)
	var/turf/high = locate(2, 1, 2)
	var/alist/A = alist()
	A[low] = "removed explicitly"
	A[keep] = "survivor"
	A[high] = "expired"
	A[null] = "old null"
	A["text"] = high
	A[23] = "number"
	A.Remove(low)
	world.maxz = 1
	return "[shape(A)]|[A[keep]]|[isnull(A["text"])]|[A[23]]"

/proc/t5()
	world.maxx = 3
	var/turf/drop = locate(3, 1, 1)
	var/alist/A = alist()
	A[drop] = drop
	A["kept"] = drop
	world.maxx = 2
	var/before = shape(A)
	world.maxx = 3
	return "[before]|[isnull(A["kept"])]|[isnull(drop)]|[A[locate(3, 1, 1)]]"

/proc/t6()
	world.maxx = 2
	var/turf/keep = locate(1, 2, 1)
	var/alist/A = alist()
	A[keep] = "survivor"
	world.maxx = 3
	var/turf/drop = locate(3, 1, 1)
	A[drop] = "expired"
	world.maxx = 2
	return "[shape(A)]|[A[keep]]"
