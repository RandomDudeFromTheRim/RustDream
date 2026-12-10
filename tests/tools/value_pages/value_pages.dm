var/global/list/value_page_holds

/datum/page_payload
    var/text

/proc/prepare_value_pages_case()
    value_page_holds = list()
    for(var/index = 1 to 4096)
        var/datum/page_payload/payload = new
        payload.text = "page payload [index]"
        value_page_holds += list(list("page key [index]" = payload))
    return 4096

/proc/check_value_pages_case()
    if(value_page_holds.len != 4096)
        CRASH("lost outer list")
    for(var/index in list(1, 2000, 4096))
        var/list/entry = value_page_holds[index]
        var/key = "page key [index]"
        var/datum/page_payload/payload = entry[key]
        if(!payload || payload.text != "page payload [index]")
            CRASH("lost held value [index]")
    return 1
