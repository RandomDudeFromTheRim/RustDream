// Live client.screen identity probe. Connect one stock DreamSeeker per server;
// Login() logs the measured membership to that server's stderr log.

/world
	name = "screenuniq live"
	mob = /mob/probe

/mob/probe/Login()
	..()
	var/obj/a = new
	client.screen += a
	var/s1 = client.screen.len
	client.screen += a
	var/s2 = client.screen.len
	client.screen.Add(a)
	var/s3 = client.screen.len
	client.screen = list(a, a)
	var/assign = client.screen.len
	client.screen -= a
	var/s4 = client.screen.len
	client.screen += list(a, a)
	var/listadd = client.screen.len
	client.screen -= a
	var/s5 = client.screen.len
	world.log << "SCREENUNIQ: S1=[s1];S2=[s2];S3=[s3];ASSIGN=[assign];S4=[s4];LISTADD=[listadd];S5=[s5]"
