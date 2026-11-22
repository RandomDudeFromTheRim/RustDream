// Reading atom.transform returns a copy (dd.exe, TG storage animate_parent()).
// Each /proc/tN is one check; its return value is compared with dd.exe's.

/world
	name = "transformread probe"
	tick_lag = 1

/obj/holder
/obj/holder/tilted
	transform = matrix(2, 0, 0, 0, 3, 0)

/proc/tr(matrix/M)
	return "[M.a]|[M.e]"

// A plain read hands out a copy, so mutating it leaves the atom alone.
/proc/t1()
	var/obj/holder/H = new
	H.transform = matrix(2, 0, 0, 0, 3, 0)
	var/matrix/M = H.transform
	M.Scale(2, 3)
	return "[tr(H.transform)]|[tr(M)]"

// The TG pattern: Scale() mutates the temporary, animate() restores the copy.
/proc/t2()
	var/obj/holder/H = new
	H.transform = matrix(2, 0, 0, 0, 3, 0)
	var/matrix/old_matrix = H.transform
	animate(H, time = 1, transform = H.transform.Scale(2, 3))
	animate(time = 2, transform = old_matrix)
	return "[tr(H.transform)]|[tr(old_matrix)]"

// Repeated opens must not accumulate: scale then restore each time.
/proc/t3()
	var/obj/holder/H = new
	for (var/i in 1 to 3)
		var/matrix/old_matrix = H.transform
		animate(H, time = 1, transform = H.transform.Scale(2, 3))
		animate(time = 2, transform = old_matrix)
	return tr(H.transform)

// The shared default identity read is already copied; keep it covered.
/proc/t4()
	var/obj/holder/H = new
	var/matrix/M = H.transform
	M.Scale(2, 3)
	return "[tr(H.transform)]|[tr(M)]"

// A compiled class transform is shared and must also be copied on read.
/proc/t5()
	var/obj/holder/tilted/H = new
	var/matrix/M = H.transform
	M.Scale(2, 3)
	return "[tr(H.transform)]|[tr(M)]"

// A six-element list assignment reads back as a fresh matrix.
/proc/t6()
	var/obj/holder/H = new
	H.transform = list(2, 0, 0, 0, 3, 0)
	var/matrix/M = H.transform
	return "[tr(H.transform)]|[tr(M)]"

// The exact TG call mutates only the temporary returned by the read.
/proc/t7()
	var/obj/holder/H = new
	H.transform = matrix(2, 0, 0, 0, 3, 0)
	H.transform.Scale(2, 3)
	return tr(H.transform)

// Reading through vars[] is still a transform read.
/proc/t8()
	var/obj/holder/H = new
	H.transform = matrix(2, 0, 0, 0, 3, 0)
	var/matrix/M = H.vars["transform"]
	M.Scale(2, 3)
	return "[tr(H.transform)]|[tr(M)]"

// initial() of a transform is a matrix copy too.
/proc/t9()
	var/obj/holder/tilted/H = new
	var/matrix/M = initial(H.transform)
	M.Scale(2, 3)
	return "[tr(initial(H.transform))]|[tr(M)]"

// A mutable appearance's transform read is copied as well.
/proc/t10()
	var/mutable_appearance/A = new
	A.transform = matrix(2, 0, 0, 0, 3, 0)
	var/matrix/M = A.transform
	M.Scale(2, 3)
	return "[tr(A.transform)]|[tr(M)]"

// An image's transform read is copied as well.
/proc/t11()
	var/image/I = image(null, null, "s")
	I.transform = matrix(2, 0, 0, 0, 3, 0)
	var/matrix/M = I.transform
	M.Scale(2, 3)
	return "[tr(I.transform)]|[tr(M)]"
