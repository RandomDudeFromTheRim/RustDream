//! Host launch options shared by native and managed deployments.

pub(crate) fn dd_auth(args: &[String], environment: Option<&str>) -> Result<Option<std::net::SocketAddr>, &'static str> {
    let value = match args.iter().position(|arg| arg == "--dd-auth") {
        Some(index) => Some(args.get(index + 1).map_or("", String::as_str)),
        None => environment,
    };
    let Some(value) = value else { return Ok(None); };
    let address = value.parse::<std::net::SocketAddr>().ok()
        .filter(|address| address.is_ipv4() && address.ip().is_loopback() && address.port() != 0)
        .ok_or("--dd-auth/RUSTDREAM_DD_AUTH requires an IPv4 loopback address with a nonzero port")?;
    Ok(Some(address))
}

/// DD joins repeated -params options before applying params2list (0x10227c70).
pub(crate) fn world_params(args: &[String]) -> String {
    let mut result = String::new();
    let mut index = 1;
    while index < args.len() {
        if args[index].eq_ignore_ascii_case("--params") || args[index].eq_ignore_ascii_case("-params") {
            let value = args.get(index + 1).map_or("", String::as_str);
            if !result.is_empty() { result.push('&'); }
            result.push_str(value);
            index += 1;
        }
        index += 1;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn managed_auth_environment_is_private_and_cli_takes_precedence() {
        let empty = Vec::new();
        assert_eq!(dd_auth(&empty, None).unwrap(), None);
        assert_eq!(dd_auth(&empty, Some("127.0.0.1:27101")).unwrap().unwrap().port(), 27101);
        let args = ["runtime", "--dd-auth", "127.0.0.1:27102"].map(String::from);
        assert_eq!(dd_auth(&args, Some("invalid")).unwrap().unwrap().port(), 27102);
        for invalid in ["127.0.0.1:0", "0.0.0.0:27101", "192.0.2.1:27101", "[::1]:27101", ""] {
            assert!(dd_auth(&empty, Some(invalid)).is_err(), "{invalid}");
        }
        assert!(dd_auth(&["--dd-auth".into()], Some("127.0.0.1:27101")).is_err());
    }

    #[test]
    fn launch_params_preserve_encoded_values_and_accumulate_in_order() {
        let args = ["runtime", "world.dmb", "-PaRaMs", "access_identifier=a%2Bb", "--params", "", "--params", "x=1&x=2"]
            .map(String::from);
        assert_eq!(world_params(&args), "access_identifier=a%2Bb&&x=1&x=2");
        assert_eq!(world_params(&["runtime".into(), "-params".into()]), "");
        assert_eq!(world_params(&["runtime".into(), "--params".into(), "".into(), "--params".into(), "x=1".into()]), "x=1");
    }
}
