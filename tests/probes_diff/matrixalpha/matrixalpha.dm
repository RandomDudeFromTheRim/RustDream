/proc/matrix_alpha_color()
	return list(1,0.125,0,0, 0,1,0,0, 0,0,1,0, 0,0,0,1, 0,0,0,0)

/proc/matrix_alpha_read(alpha_byte, list/color)
	return "[alpha_byte]|[color.len]|[round(255 * color[16])]"

// A fade changes the matrix, not the previous scalar alpha or source list.
/proc/t1()
	var/obj/O = new
	var/list/source = matrix_alpha_color()
	O.alpha = 77
	O.color = source
	O.alpha = 128
	var/first = matrix_alpha_read(O.alpha, O.color)
	O.alpha = 0
	var/second = matrix_alpha_read(O.alpha, O.color)
	O.color = null
	return "[first]|[second]|[O.alpha]|[source[16]]"

// Compact forms become twenty coefficients when the alpha term changes.
/proc/t2()
	var/obj/O = new
	O.color = list(1,0.125,0, 0,1,0, 0,0,1, 0,0,0)
	O.vars["alpha"] = 96
	var/first = matrix_alpha_read(O.alpha, O.color)
	var/list/source = matrix_alpha_color()
	O.color = source.Copy(1, 17)
	O.alpha = 192
	return "[first]|[matrix_alpha_read(O.alpha, O.color)]"

/proc/t3()
	var/image/I = image(null)
	I.color = matrix_alpha_color()
	I.alpha = 128
	return matrix_alpha_read(I.alpha, I.color)

/proc/t4()
	var/obj/O = new
	O.color = matrix_alpha_color()
	animate(O, alpha = 64, time = 2)
	return matrix_alpha_read(O.alpha, O.color)

// Non-matrix alpha writes still target the scalar alpha field.
/proc/t5()
	var/obj/O = new
	O.color = "#ff2000"
	O.alpha = 128
	return "[O.alpha]|[O.color]"
