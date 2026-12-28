use std::{
    io,
    net::{Ipv4Addr, Ipv6Addr},
};
pub fn validate_mixed_port(port: u16) -> io::Result<u16> {
    if port < 1024 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "混合代理端口必须在 1024 到 65535 之间。",
        ));
    }
    Ok(port)
}

/// Validates user direct-bypass entries and returns `(cleaned_user_entries, compiled_mihomo_rules)`.
pub fn clean_and_validate_direct_rules(raw: &[String]) -> io::Result<(Vec<String>, Vec<String>)> {
    let mut cleaned = Vec::new();
    let mut compiled = Vec::new();
    for item in raw {
        let trimmed = item.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.chars().any(|ch| ch.is_control()) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "直连规则不能包含控制字符或换行。",
            ));
        }
        let mihomo_rule = compile_single_direct_rule(trimmed)?;
        if !cleaned
            .iter()
            .any(|existing: &String| existing.eq_ignore_ascii_case(trimmed))
        {
            cleaned.push(trimmed.to_owned());
            compiled.push(mihomo_rule);
        }
    }
    Ok((cleaned, compiled))
}

fn compile_single_direct_rule(entry: &str) -> io::Result<String> {
    if let Some((kind, rest)) = entry.split_once(',') {
        let kind_upper = kind.trim().to_ascii_uppercase();
        let target = rest.split(',').next().map(str::trim).unwrap_or_default();
        return match kind_upper.as_str() {
            "DOMAIN" | "DOMAIN-SUFFIX" => {
                validate_domain_token(target)?;
                Ok(format!("{kind_upper},{target},DIRECT"))
            }
            "DOMAIN-KEYWORD" => {
                validate_keyword_token(target)?;
                Ok(format!("DOMAIN-KEYWORD,{target},DIRECT"))
            }
            "IP-CIDR" => {
                let cidr = normalize_ipv4_cidr(target)?;
                Ok(format!("IP-CIDR,{cidr},DIRECT,no-resolve"))
            }
            "IP-CIDR6" => {
                let cidr = normalize_ipv6_cidr(target)?;
                Ok(format!("IP-CIDR6,{cidr},DIRECT,no-resolve"))
            }
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("不支持的直连规则类型「{kind}」，仅支持域名、IP 段或 DOMAIN/DOMAIN-SUFFIX/DOMAIN-KEYWORD/IP-CIDR。"),
            )),
        };
    }

    if let Ok(cidr) = normalize_ipv4_cidr(entry) {
        return Ok(format!("IP-CIDR,{cidr},DIRECT,no-resolve"));
    }
    if let Ok(cidr6) = normalize_ipv6_cidr(entry) {
        return Ok(format!("IP-CIDR6,{cidr6},DIRECT,no-resolve"));
    }

    if let Some(exact) = entry.strip_prefix("full:") {
        let domain = exact.trim();
        validate_domain_token(domain)?;
        return Ok(format!("DOMAIN,{domain},DIRECT"));
    }
    if let Some(kw) = entry.strip_prefix("keyword:") {
        let token = kw.trim();
        validate_keyword_token(token)?;
        return Ok(format!("DOMAIN-KEYWORD,{token},DIRECT"));
    }

    let suffix = entry
        .strip_prefix("*.")
        .or_else(|| entry.strip_prefix('.'))
        .unwrap_or(entry)
        .trim();
    validate_domain_token(suffix)?;
    Ok(format!("DOMAIN-SUFFIX,{suffix},DIRECT"))
}

fn validate_domain_token(domain: &str) -> io::Result<()> {
    let valid = !domain.is_empty()
        && domain.len() <= 253
        && !domain.starts_with('-')
        && !domain.ends_with('-')
        && domain.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        });
    if !valid {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("无效的直连域名或 IP 规则：「{domain}」。"),
        ));
    }
    Ok(())
}

fn validate_keyword_token(token: &str) -> io::Result<()> {
    let valid = !token.is_empty()
        && token.len() <= 128
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
    if !valid {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("无效的域名关键字规则：「{token}」。"),
        ));
    }
    Ok(())
}

fn normalize_ipv4_cidr(value: &str) -> io::Result<String> {
    if let Some((ip_part, prefix_part)) = value.split_once('/') {
        let ip: Ipv4Addr = ip_part.parse().map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("无效的 IPv4 地址：{value}"),
            )
        })?;
        let prefix: u8 = prefix_part.parse().map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("无效的网段掩码：{value}"),
            )
        })?;
        if prefix > 32 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("IPv4 掩码超出范围：{value}"),
            ));
        }
        Ok(format!("{ip}/{prefix}"))
    } else {
        let ip: Ipv4Addr = value
            .parse()
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "not ipv4"))?;
        Ok(format!("{ip}/32"))
    }
}

fn normalize_ipv6_cidr(value: &str) -> io::Result<String> {
    if let Some((ip_part, prefix_part)) = value.split_once('/') {
        let ip: Ipv6Addr = ip_part.parse().map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("无效的 IPv6 地址：{value}"),
            )
        })?;
        let prefix: u8 = prefix_part.parse().map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("无效的 IPv6 掩码：{value}"),
            )
        })?;
        if prefix > 128 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("IPv6 掩码超出范围：{value}"),
            ));
        }
        Ok(format!("{ip}/{prefix}"))
    } else {
        let ip: Ipv6Addr = value
            .parse()
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "not ipv6"))?;
        Ok(format!("{ip}/128"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn port_bounds() {
        assert!(validate_mixed_port(1023).is_err());
        assert!(validate_mixed_port(1024).is_ok());
    }
    #[test]
    fn compiles_shorthand_and_explicit_direct_rules_while_rejecting_injections() {
        let raw = vec![
            "  gitlab.corp.internal ".into(),
            "*.dev.company.cn".into(),
            "172.22.0.0/16".into(),
            "10.8.0.5".into(),
            "fd00::/8".into(),
            "DOMAIN,exact.internal.local,DIRECT".into(),
            "keyword:intranet".into(),
        ];
        let (cleaned, compiled) = clean_and_validate_direct_rules(&raw).unwrap();
        assert_eq!(cleaned.len(), 7);
        assert_eq!(
            compiled,
            vec![
                "DOMAIN-SUFFIX,gitlab.corp.internal,DIRECT",
                "DOMAIN-SUFFIX,dev.company.cn,DIRECT",
                "IP-CIDR,172.22.0.0/16,DIRECT,no-resolve",
                "IP-CIDR,10.8.0.5/32,DIRECT,no-resolve",
                "IP-CIDR6,fd00::/8,DIRECT,no-resolve",
                "DOMAIN,exact.internal.local,DIRECT",
                "DOMAIN-KEYWORD,intranet,DIRECT",
            ]
        );

        for invalid in [
            "bad domain with spaces",
            "evil.com\n- MATCH,DIRECT",
            "172.16.0.0/99",
            "SCRIPT,evil,DIRECT",
        ] {
            assert!(
                clean_and_validate_direct_rules(&[invalid.into()]).is_err(),
                "should reject {invalid}"
            );
        }
    }
}
