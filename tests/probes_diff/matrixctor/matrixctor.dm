// matrix() constructor forms and /matrix procs on non-identity matrices, against dd.exe.
/proc/dump(matrix/M)
	if (isnull(M))
		return "null"
	return "[round(M.a, 0.0001)]|[round(M.b, 0.0001)]|[round(M.c, 0.0001)]|[round(M.d, 0.0001)]|[round(M.e, 0.0001)]|[round(M.f, 0.0001)]"

/proc/t1()
	var/matrix/M = matrix(1, 2, 3, 4, 5, 6)
	var/matrix/C = matrix(M)
	C.a = 9
	return "[dump(C)]|[M.a]|[C == M]"

/proc/t2()
	return "[dump(matrix(2, MATRIX_SCALE))]/[dump(matrix(2, 3, MATRIX_SCALE))]"

/proc/t3()
	return "[dump(matrix(3, 4, MATRIX_TRANSLATE))]/[dump(matrix(90, MATRIX_ROTATE))]/[dump(matrix(45, MATRIX_ROTATE))]"

/proc/t4()
	var/matrix/M = matrix()
	M.Scale(2)
	M.Translate(10)
	return dump(M)

/proc/t5()
	var/matrix/M = matrix(1, 0, 10, 0, 1, 0)
	M.Turn(90)
	return dump(M)

/proc/t6()
	var/matrix/M = matrix(1, 2, 3, 4, 5, 6)
	M.Scale(2, 3)
	var/matrix/N = matrix(1, 2, 3, 4, 5, 6)
	N.Translate(5, -1)
	return "[dump(M)]/[dump(N)]"

/proc/t7()
	var/matrix/M = matrix(1, 2, 3, 4, 5, 6)
	M.Turn(30)
	return dump(M)

/proc/t8()
	var/matrix/M = matrix(1, 2, 3, 4, 5, 6)
	M.Multiply(matrix(0, 1, 2, -1, 0, 3))
	var/matrix/N = matrix(1, 2, 3, 4, 5, 6)
	N.Multiply(3)
	return "[dump(M)]/[dump(N)]"

/proc/t9()
	var/matrix/M = matrix(1, 2, 3, 4, 5, 6)
	M.Add(matrix(1, 1, 1, 1, 1, 1))
	var/matrix/N = matrix(1, 2, 3, 4, 5, 6)
	N.Subtract(matrix(1, 1, 1, 1, 1, 1))
	return "[dump(M)]/[dump(N)]"

/proc/t10()
	var/matrix/M = matrix(2, 1, 3, 1, 1, -4)
	M.Invert()
	var/matrix/S = matrix(0, 0, 0, 0, 0, 0)
	S.Invert()
	return "[dump(M)]/[dump(S)]"

/proc/t11()
	var/matrix/A = matrix(2, 0, 10, 0, 2, 20)
	var/matrix/B = matrix()
	return "[dump(A.Interpolate(B, 0.5))]/[dump(B.Interpolate(A, 0.25))]"

/proc/t12()
	var/matrix/A = matrix()
	var/matrix/B = matrix(90, MATRIX_ROTATE)
	return dump(A.Interpolate(B, 0.5))

// Not reproduced: dd.exe decomposes sheared, flipped matrices too, e.g.
// matrix(1,2,3,4,5,6).Interpolate(matrix(6,5,4,3,2,1), 0.5) is
// 2.988|2.5784|3.5|2.1687|2.5784|3.5; rustyond interpolates those per component.
/proc/t13()
	var/matrix/A = matrix(3, MATRIX_SCALE)
	A.Turn(170)
	A.Translate(4, -2)
	var/matrix/B = matrix(-1, 0, 8, 0, 2, 6)
	return dump(A.Interpolate(B, 0.3))

/proc/t14()
	var/matrix/M = matrix(1, 2, 3, 4, 5, 6)
	var/matrix/R = matrix(M, 2, MATRIX_SCALE)
	var/matrix/Q = matrix(M, 2, 3, MATRIX_SCALE | MATRIX_MODIFY)
	return "[dump(R)]/[dump(M)]/[Q == M]"

/proc/t15()
	var/matrix/M = matrix(1, 2, 3, 4, 5, 6)
	var/matrix/R = matrix(M, matrix(2, MATRIX_SCALE), MATRIX_MULTIPLY)
	var/matrix/T = matrix(M, 5, 6, MATRIX_TRANSLATE)
	var/matrix/I = matrix(M, MATRIX_INVERT)
	return "[dump(R)]/[dump(T)]/[dump(I)]/[dump(M)]"

/proc/t16()
	var/matrix/M = new /matrix(1, 2, 3, 4, 5, 6)
	var/matrix/N = new /matrix(M)
	var/matrix/E = new
	return "[dump(N)]|[N == M]|[dump(E)]"

/proc/t17()
	var/matrix/M = matrix(1, 2)
	var/matrix/N = matrix(1, 2, 3, 4)
	return "[dump(M)]/[dump(N)]"

/proc/t18()
	var/matrix/M = matrix(1, 2, 3, 4, 5, 6)
	var/matrix/S = M * 2
	var/matrix/P = M * matrix(2, MATRIX_SCALE)
	var/matrix/A = M + M
	var/matrix/D = M - matrix()
	var/matrix/V = ~M
	return "[dump(S)]/[dump(P)]/[dump(A)]/[dump(D)]/[dump(V)]"

/proc/t19()
	var/matrix/M = matrix(1, 2, 3, 4, 5, 6)
	var/matrix/T = turn(M, 90)
	return "[dump(T)]/[dump(M)]"

/proc/t20()
	var/matrix/M = matrix(1, 2, 3, 4, 5, 6)
	M.Scale(0.5)
	M.Translate(1, 2)
	M.Turn(-90)
	return "[dump(M)]|[M.type]"

/world/New()
	var/out = ""
	for (var/i in 1 to 24)
		out += "T[i]=[call("/proc/t[i]")()]\n"
	text2file(out, "oracle_matrixctor.txt")

/proc/t21()
	var/matrix/I = matrix()
	return "[dump(I.Interpolate(matrix(-1, 0, 0, 0, 1, 0), 0.5))]/[dump(I.Interpolate(matrix(1, 0, 0, 0, -1, 0), 0.5))]/[dump(I.Interpolate(matrix(-1, 0, 0, 0, -1, 0), 0.5))]"

/proc/t22()
	var/matrix/I = matrix()
	return "[dump(I.Interpolate(matrix(1, 1, 0, 0, 1, 0), 0.5))]/[dump(I.Interpolate(matrix(1, 0, 0, 1, 1, 0), 0.5))]"

/proc/t23()
	var/matrix/I = matrix()
	var/matrix/R = matrix(2, 3, MATRIX_SCALE)
	R.Turn(60)
	var/matrix/S = matrix(0.5, MATRIX_SCALE)
	S.Turn(-120)
	return "[dump(I.Interpolate(R, 0.5))]/[dump(R.Interpolate(S, 0.5))]/[dump(R.Interpolate(S, 2))]"

/proc/t24()
	var/matrix/I = matrix()
	var/matrix/A = matrix(2, MATRIX_SCALE)
	A.Turn(-100)
	var/matrix/B = matrix(2, MATRIX_SCALE)
	B.Turn(135)
	var/matrix/C = matrix(-90, MATRIX_ROTATE)
	return "[dump(I.Interpolate(A, 0.5))]/[dump(I.Interpolate(B, 0.5))]/[dump(I.Interpolate(C, 0.5))]"
