var/global/parameter_at_global_init = world.params["token"]

/world/New()
    var/list/result = list("token" = world.params["token"], "dupe" = world.params["dupe"], "space" = world.params["space"], "flag" = world.params["flag"], "empty" = world.params["empty"], "global" = parameter_at_global_init, "port" = world.port)
    text2file(json_encode(result), "launch.json")
    shutdown()
