/world
	name = "Matrix Ops Probe"
	tick_lag = 1

/proc/dump(var/matrix/M)
	if (isnull(M))
		return "null"
	return "[M.a]|[M.b]|[M.c]|[M.d]|[M.e]|[M.f]"

/proc/t1()
	var/matrix/M = matrix()
	return "new=[dump(M)]"

/proc/t2()
	var/matrix/M = matrix(1,2,3,4,5,6)
	return "args=[dump(M)]"

/proc/t3()
	var/matrix/M = matrix()
	var/matrix/S = M.Scale(2,3)
	return "scale=[dump(S)]|orig=[dump(M)]"

/proc/t4()
	var/matrix/M = matrix()
	var/matrix/S = M.Translate(10,-4)
	return "translate=[dump(S)]|orig=[dump(M)]"

/proc/t5()
	var/matrix/M = matrix(2,0,0,3,4,5)
	var/matrix/S = M.Multiply(matrix(10,20,30,40,50,60))
	return "multiply=[dump(S)]"

/proc/t6()
	var/matrix/M = matrix(2,0,0,3,4,5)
	var/matrix/S = M.Add(matrix(10,20,30,40,50,60))
	var/matrix/T = M.Subtract(matrix(10,20,30,40,50,60))
	return "add=[dump(S)]|sub=[dump(T)]"

/proc/t7()
	var/matrix/M = matrix(2,3,4,5,6,7)
	var/matrix/S = M.Invert()
	return "invert=[dump(S)]"

/proc/t8()
	var/matrix/M = matrix()
	var/matrix/S = M.Turn(90)
	return "turn=[dump(S)]"

/proc/t9()
	var/matrix/A = matrix(1,2,3,4,5,6)
	var/matrix/B = matrix(10,20,30,40,50,60)
	var/matrix/S = A.Interpolate(B, 0.5)
	return "interp=[dump(S)]"

/world/New()
	text2file("T1=[t1()]\nT2=[t2()]\nT3=[t3()]\nT4=[t4()]\nT5=[t5()]\nT6=[t6()]\nT7=[t7()]\nT8=[t8()]\nT9=[t9()]\n", "oracle_matrixops.txt")
	world.log << "MATRIXOPS_DONE"
