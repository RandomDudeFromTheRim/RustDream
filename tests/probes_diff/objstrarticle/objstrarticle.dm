/world
	name = "object string article probe"
	tick_lag = 1

/atom/movable/probe
	name = "initial"

/proc/t1()
	var/atom/movable/probe/A = new
	A.name = "0"
	return "[A]"

/proc/t2()
	var/atom/movable/probe/A = new
	A.name = "[0]"
	return "[A]"

/proc/t3()
	var/atom/movable/probe/A = new
	A.name = num2text(0)
	return "[A]"

/proc/t4()
	var/atom/movable/probe/A = new
	A.name = "apple"
	return "[A]"

/proc/t5()
	var/atom/movable/probe/A = new
	var/a = "apple"
	A.name = "[a]"
	return "[A]"

/proc/t6()
	var/atom/movable/probe/A = new
	A.name = "\proper 0"
	return "[A]"

/proc/t7()
	var/atom/movable/probe/A = new
	A.name = "\improper 0"
	return "[A]"

/proc/t8()
	var/atom/movable/probe/A = new
	A.name = "[0]"
	return "\the [A]|\The [A]|\a [A]|\A [A]"

/proc/t9()
	var/atom/movable/probe/A = new
	A.name = "0"
	return "\the [A]|\The [A]|\a [A]|\A [A]"

/proc/t10()
	var/atom/movable/probe/A = new
	A.name = "Bob"
	return "[A]"

/proc/t11()
	var/atom/movable/probe/A = new
	var/b = "Bob"
	A.name = "[b]"
	return "[A]"

/proc/t12()
	var/atom/movable/probe/A = new
	A.name = "\improper apple"
	return "[A]"

/proc/t13()
	var/atom/movable/probe/A = new
	A.name = "\proper apple"
	return "[A]"

/proc/t14()
	var/atom/movable/probe/A = new
	A.name = "123abc"
	return "[A]"

/proc/t15()
	var/atom/movable/probe/A = new
	A.name = "(zero)"
	return "[A]"

/proc/t16()
	var/atom/movable/probe/A = new
	A.name = "-1"
	return "[A]"

/proc/t17()
	var/atom/movable/probe/A = new
	A.name = "a0"
	return "[A]"

/proc/t18()
	var/atom/movable/probe/A = new
	A.name = ""
	return "[A]"

/proc/t19()
	var/atom/movable/probe/A = new
	A.name = "éclair"
	return "[A]"

/proc/t20()
	var/atom/movable/probe/A = new
	A.name = "Éclair"
	return "[A]"

/world/New()
	text2file("T1=[t1()]\nT2=[t2()]\nT3=[t3()]\nT4=[t4()]\nT5=[t5()]\nT6=[t6()]\nT7=[t7()]\nT8=[t8()]\nT9=[t9()]\nT10=[t10()]\nT11=[t11()]\nT12=[t12()]\nT13=[t13()]\nT14=[t14()]\nT15=[t15()]\nT16=[t16()]\nT17=[t17()]\nT18=[t18()]\nT19=[t19()]\nT20=[t20()]\n", "oracle_objstrarticle.txt")
	world.log << "OBJSTRARTICLE_DONE"
