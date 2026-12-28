use std::{
    env,
    io::{self, BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    time::Duration,
};

pub(crate) fn verify_local_socks5_handshake(mixed_port: u16) -> io::Result<()> {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, mixed_port));
    let timeout = Duration::from_secs(2);
    let mut stream = TcpStream::connect_timeout(&addr, timeout)?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;
    stream.write_all(&[0x05, 0x01, 0x00])?;
    let mut reply = [0u8; 2];
    stream.read_exact(&mut reply)?;
    if reply == [0x05, 0x00] {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "SOCKS5 握手响应异常。",
        ))
    }
}

pub(crate) fn allocate_free_controller_port(avoid_port: u16) -> io::Result<u16> {
    for _ in 0..8 {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let port = listener.local_addr()?.port();
        if port != avoid_port && port != 9090 {
            return Ok(port);
        }
    }
    Err(io::Error::other("无法分配空闲的本地控制端口。"))
}

pub(crate) fn fresh_secret() -> io::Result<String> {
    let mut secret = [0u8; 32];
    getrandom::fill(&mut secret).map_err(|err| io::Error::other(err.to_string()))?;
    Ok(secret.iter().map(|byte| format!("{byte:02x}")).collect())
}

pub(crate) fn resolve_mihomo() -> io::Result<PathBuf> {
    let installed = env::current_exe()?.with_file_name("mihomo.exe");
    if installed.is_file() {
        return Ok(installed);
    }
    #[cfg(debug_assertions)]
    {
        let development = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("binaries")
            .join(format!("mihomo-{}.exe", env!("APP_TARGET")));
        if development.is_file() {
            return Ok(development);
        }
        Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!(
                "找不到 mihomo，请将 sidecar 放到 {} 或 {}。",
                development.display(),
                installed.display()
            ),
        ))
    }
    #[cfg(not(debug_assertions))]
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        format!("找不到 mihomo，请将 sidecar 放到 {}。", installed.display()),
    ))
}

pub(crate) fn controller_ready(controller_port: u16, secret: &str) -> bool {
    let timeout = Duration::from_millis(200);
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, controller_port));
    let probe = || -> io::Result<bool> {
        let mut stream = TcpStream::connect_timeout(&address, timeout)?;
        stream.set_read_timeout(Some(timeout))?;
        stream.set_write_timeout(Some(timeout))?;
        write!(
            stream,
            "GET /version HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {secret}\r\nConnection: close\r\n\r\n"
        )?;
        let mut reader = BufReader::new(stream);
        Ok(reader.fill_buf()?.starts_with(b"HTTP/1.1 200 "))
    };
    probe().unwrap_or(false)
}
